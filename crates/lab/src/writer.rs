//! Le fil qui écrit sur le disque ce que le jeu confie au labo, dans l'ordre, sans jamais le faire attendre.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aimlabs_core::behavior::RecordingChunk;
use aimlabs_core::run::Run;
use tokio::runtime::Handle;

use crate::lab::{Lab, Shared};
use crate::sessions::Ongoing;

/// Un curseur qu'on tire change les réglages à chaque image : ils ne sont écrits qu'une fois ce temps passé.
const SETTINGS_PAUSE: Duration = Duration::from_millis(300);

pub enum Job {
    /// Les réglages ont changé : les derniers sont dans [`Shared::settings`].
    Settings,
    Run(Box<Run>),
    Recording(RecordingChunk),
    /// Le jeu est parti : il ne finira pas les parties commencées.
    GameLeft,
}

/// L'abandonner attend que tout soit écrit.
pub struct Writer {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(lab: Arc<Shared>, runtime: Handle) -> io::Result<Self> {
        let (jobs, inbox) = channel();
        let thread = Builder::new().name("labo-disque".into()).spawn(move || work(&lab, &runtime, &inbox))?;
        Ok(Self { jobs: Some(jobs), thread: Some(thread) })
    }

    pub fn give(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Le fil ne s'arrête qu'avec nous.
            let _ = jobs.send(job);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(lab: &Arc<Shared>, runtime: &Handle, inbox: &Receiver<Job>) {
    let mut recordings = Recordings { lab, runtime, ongoing: BTreeMap::new() };
    let mut settings_due: Option<Instant> = None;
    loop {
        let job = match settings_due {
            Some(due) => inbox.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match job {
            Ok(Job::Settings) => _ = settings_due.get_or_insert_with(|| Instant::now() + SETTINGS_PAUSE),
            Ok(Job::Run(run)) => {
                if let Err(error) = lab.runs.save(&run) {
                    lab.journal.notice(&format!("Le résultat {} est perdu : {error}", run.id));
                }
            }
            Ok(Job::Recording(chunk)) => recordings.write(&chunk),
            Ok(Job::GameLeft) => recordings.finish_all(),
            Err(end) => {
                if settings_due.take().is_some() {
                    let settings = lab.settings.borrow().clone();
                    if let Err(error) = lab.disk.write_json(&lab.disk.path(Lab::SETTINGS), &settings) {
                        lab.journal.notice(&format!("Les réglages n'ont pas pu être enregistrés : {error}"));
                    }
                }
                if end == RecvTimeoutError::Disconnected {
                    return recordings.finish_all();
                }
            }
        }
    }
}

/// Les parties en cours d'enregistrement.
struct Recordings<'a> {
    lab: &'a Arc<Shared>,
    runtime: &'a Handle,
    /// Par numéro. `None` : le disque l'a refusée, la suite est ignorée.
    ongoing: BTreeMap<u32, Option<Ongoing>>,
}

impl Recordings<'_> {
    fn write(&mut self, chunk: &RecordingChunk) {
        let RecordingChunk { session, ref bytes, last } = *chunk;
        let place = self.ongoing.entry(session).or_insert_with(|| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            self.lab.sessions.begin(now).map_err(|error| lost(self.lab, &error)).ok()
        });
        if let Some(Err(error)) = place.as_mut().map(|ongoing| ongoing.append(bytes)) {
            lost(self.lab, &error);
            // Ce qui est déjà écrit reste lisible.
            self.finish(session);
            self.ongoing.insert(session, None);
        }
        if last {
            self.finish(session);
        }
    }

    fn finish(&mut self, session: u32) {
        let Some(ongoing) = self.ongoing.remove(&session).flatten() else { return };
        let id = ongoing.id.clone();
        match ongoing.finish() {
            // Personne à prévenir : elle sera jugée quand on lira la liste.
            Ok(()) if self.lab.audience.is_empty() => {}
            Ok(()) => {
                // Pas dans ce fil : il attendrait que toutes les autres soient jugées, et retiendrait ce qui la suit.
                let lab = self.lab.clone();
                self.runtime.spawn_blocking(move || lab.sessions.announce(&id));
            }
            Err(error) => lost(self.lab, &error),
        }
    }

    fn finish_all(&mut self) {
        while let Some(session) = self.ongoing.keys().next().copied() {
            self.finish(session);
        }
    }
}

fn lost(lab: &Shared, error: &io::Error) {
    lab.journal.notice(&format!("La partie en cours ne peut plus être enregistrée : {error}"));
}
