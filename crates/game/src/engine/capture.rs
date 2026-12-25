//! La fin d'une image : le bot reçoit la sienne dès que la carte graphique a terminé, sans attendre
//! l'image suivante.
//!
//! La boucle du jeu envoie elle-même le travail de l'image à la carte graphique, ce qui lui en donne le numéro. Un fil à
//! part attend la fin exacte de ce numéro-là, lit les octets et les remet au pont. C'est aussi lui qui dit combien
//! d'images sont encore en route : sans fenêtre, rien d'autre ne les limiterait.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aimlabs_bridge::Server;
use wgpu::{
    Buffer, BufferDescriptor, BufferUsages, BufferView, CommandBuffer, CommandEncoderDescriptor, Device, MapMode,
    PollType, Queue, SubmissionIndex,
};

use super::cutter::{Cutter, packed_len};
use super::screen::ScreenTexture;
use crate::GameError;
use crate::clock::Clock;
use crate::play::Cut;

/// Au-delà, la carte graphique ne répondra plus.
const PATIENCE: Duration = Duration::from_secs(5);
/// Au-delà, on va voir soi-même si un tampon est lisible, au lieu d'attendre qu'on nous le dise.
const HEARSAY: Duration = Duration::from_millis(1);

pub struct Capture {
    cutter: Cutter,
    /// Présents jusqu'à la fermeture.
    jobs: Option<Sender<Job>>,
    reader: Option<JoinHandle<()>>,
    /// Les tampons que le fil de lecture a rendus.
    returned: Receiver<Tray>,
    idle: Vec<Tray>,
    progress: Arc<Progress>,
    begun: u64,
}

/// Un tampon que le processeur sait lire, et de quoi apprendre qu'il est lisible, ou qu'il ne le sera pas.
struct Tray {
    buffer: Buffer,
    mapped_tx: Sender<bool>,
    mapped_rx: Receiver<bool>,
}

/// Une image partie vers la carte graphique.
struct Job {
    index: SubmissionIndex,
    times: FrameTimes,
    cut: Option<(Tray, Cut)>,
}

/// Les instants d'une image, à l'horloge du jeu.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameTimes {
    /// Celui de ce qu'elle montre.
    pub started_at: f64,
    /// Le processeur a tout confié à la carte graphique.
    pub submitted_at: f64,
    /// Celle-ci a fini, et les octets du programme sont lisibles s'il en voulait.
    pub done_at: f64,
    /// L'écran l'a prise : le joueur la verra.
    pub shown: bool,
}

#[derive(Default)]
struct Progress {
    state: Mutex<State>,
    moved: Condvar,
}

#[derive(Default)]
struct State {
    done: u64,
    lost: bool,
    finished: Vec<FrameTimes>,
}

/// La découpe d'une image, pas encore envoyée à la carte graphique.
pub struct Prepared(Option<(Tray, Cut)>);

/// Une image partie vers la carte graphique, que personne n'attend encore.
#[must_use = "sans `Capture::await_image`, le programme de visée ne la recevra jamais"]
pub struct Sent(Job);

impl Capture {
    pub fn new(device: &Device, server: Arc<Server>, clock: Clock) -> Result<Self, GameError> {
        let (jobs, inbox) = channel();
        let (trays, returned) = channel();
        let progress = Arc::new(Progress::default());
        let reader = Reader { device: device.clone(), server, clock, trays, progress: progress.clone() };
        let reader = thread::Builder::new().name("jeu-lecture".into()).spawn(move || reader.run(&inbox));
        Ok(Self {
            cutter: Cutter::new(device),
            jobs: Some(jobs),
            reader: Some(reader.map_err(GameError::Thread)?),
            returned,
            idle: Vec::new(),
            progress,
            begun: 0,
        })
    }

    /// Attend qu'il reste moins de `limit` images en route.
    pub fn wait_for_room(&self, limit: u64) -> Result<(), GameError> {
        let state = self.progress.state.lock().unwrap_or_else(PoisonError::into_inner);
        let busy = |state: &mut State| !state.lost && self.begun - state.done >= limit;
        let (mut state, timeout) =
            self.progress.moved.wait_timeout_while(state, PATIENCE, busy).unwrap_or_else(PoisonError::into_inner);
        state.lost |= timeout.timed_out();
        if state.lost { Err(GameError::GraphicsLost) } else { Ok(()) }
    }

    /// Les images finies depuis le dernier appel.
    pub fn take_finished(&self) -> Vec<FrameTimes> {
        std::mem::take(&mut self.progress.state.lock().unwrap_or_else(PoisonError::into_inner).finished)
    }

    /// La découpe que veut le programme, et le travail qu'elle demande à la carte graphique, à envoyer avec l'image.
    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        screen: &ScreenTexture,
        cut: Option<Cut>,
    ) -> (Prepared, Option<CommandBuffer>) {
        let Some(cut) = cut else { return (Prepared(None), None) };
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: Some("découpe") });
        let packed = self.cutter.cut(device, queue, &mut encoder, screen, &cut.cutting);
        self.idle.extend(self.returned.try_iter());
        // Une image d'une autre taille laisse des tampons qui ne serviront plus.
        let size = packed_len(&cut.cutting);
        self.idle.retain(|tray| tray.buffer.size() == size);
        let tray = self.idle.pop().unwrap_or_else(|| Tray::new(device, size));
        encoder.copy_buffer_to_buffer(packed, 0, &tray.buffer, 0, size);
        (Prepared(Some((tray, cut))), Some(encoder.finish()))
    }

    /// L'image vient de partir sous ce numéro.
    pub fn sent(
        &mut self,
        Prepared(cut): Prepared,
        index: SubmissionIndex,
        started_at: f64,
        submitted_at: f64,
    ) -> Sent {
        if let Some((tray, _)) = &cut {
            let mapped = tray.mapped_tx.clone();
            tray.buffer.slice(..).map_async(MapMode::Read, move |result| _ = mapped.send(result.is_ok()));
        }
        self.begun += 1;
        Sent(Job { index, times: FrameTimes { started_at, submitted_at, done_at: 0.0, shown: false }, cut })
    }

    /// Fait attendre cette image par le fil de lecture.
    ///
    /// wgpu ne présente rien à l'écran tant qu'un fil attend la carte graphique : une image à montrer se présente avant cet
    /// appel. La carte graphique, elle, travaille déjà : le programme n'y perd rien.
    pub fn await_image(&self, Sent(mut job): Sent, shown: bool) {
        job.times.shown = shown;
        if let Some(jobs) = &self.jobs {
            // Le fil de lecture ne s'arrête avant nous que si la carte graphique est perdue : `wait_for_room` le dira.
            let _ = jobs.send(job);
        }
    }

    fn is_lost(&self) -> bool {
        self.progress.state.lock().unwrap_or_else(PoisonError::into_inner).lost
    }
}

impl Drop for Capture {
    /// Les images en route finissent d'abord : fermer la carte graphique pendant qu'un fil l'attend fait planter le pilote.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(reader) = self.reader.take().filter(|_| !self.is_lost()) {
            let _ = reader.join();
        }
    }
}

impl Tray {
    /// Les octets, une fois que la carte graphique a fini de les écrire. Rien si elle n'en donnera pas.
    ///
    /// Ce qu'on nous dit ne suffit pas : quand `Surface::configure` renonce, parce qu'un modèle se charge, wgpu oublie de
    /// prévenir ceux dont le tampon vient de devenir lisible (30.0.2). Le tampon, lui, le sait toujours.
    fn read(&self) -> Option<BufferView> {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            let told = self.mapped_rx.recv_timeout(HEARSAY);
            if let Ok(bytes) = self.buffer.slice(..).get_mapped_range() {
                return Some(bytes);
            }
            if told == Ok(false) {
                break;
            }
        }
        None
    }

    fn new(device: &Device, size: u64) -> Self {
        let (mapped_tx, mapped_rx) = channel();
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("lecture"),
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { buffer, mapped_tx, mapped_rx }
    }
}

struct Reader {
    device: Device,
    server: Arc<Server>,
    clock: Clock,
    trays: Sender<Tray>,
    progress: Arc<Progress>,
}

impl Reader {
    fn run(self, jobs: &Receiver<Job>) {
        while let Ok(Job { index, mut times, cut }) = jobs.recv() {
            let read = self.wait(index) && cut.is_none_or(|(tray, cut)| self.deliver(tray, cut));
            times.done_at = self.clock.now();
            let mut state = self.progress.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.done += 1;
            state.lost = !read;
            state.finished.push(times);
            drop(state);
            self.progress.moved.notify_all();
            if !read {
                return;
            }
        }
    }

    /// Faux si la carte graphique ne répond plus.
    fn wait(&self, index: SubmissionIndex) -> bool {
        self.device.poll(PollType::Wait { submission_index: Some(index), timeout: Some(PATIENCE) }).is_ok()
    }

    fn deliver(&self, tray: Tray, mut cut: Cut) -> bool {
        let Some(bytes) = tray.read() else { return false };
        cut.label.captured_at = self.clock.now();
        self.server.show(cut.label, |pixels| pixels.copy_from_slice(&bytes[..pixels.len()]));
        drop(bytes);
        tray.buffer.unmap();
        // Le jeu a pu se fermer entre-temps.
        let _ = self.trays.send(tray);
        true
    }
}
