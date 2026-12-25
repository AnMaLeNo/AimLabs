//! Le côté jeu du pont.
//!
//! Rien ici ne fait attendre le jeu : il dépose et il prend. Des fils à part parlent au programme : un qui reçoit les
//! visiteurs, puis, pour celui qui est accepté, un qui lit et un qui écrit.

mod client;
mod door;
mod latency;

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::net::{Shutdown, SocketAddr};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_core::bot::{Drawing, DrawnShape, ImageGeometry, TimedCommand, Truth};
use aimlabs_core::params::{ParamSpec, ParamValue};
use aimlabs_core::run::Latency;
use aimlabs_core::settings::Rules;

use crate::buffers::{Buffer, Buffers, lock};
use crate::view::View;
use crate::wire::Goodbye;
use client::Client;
use door::Door;

/// Le temps laissé au programme pour entendre que le jeu se ferme.
const FAREWELL_TIME: Duration = Duration::from_millis(300);
/// L'interface qui a demandé une image en redemandera une avant ce délai.
const WATCH_TIME: Duration = Duration::from_secs(1);

/// Le pont, côté jeu : il écoute, tient un programme à la fois et mesure ses latences.
///
/// À chaque image, le jeu prend les commandes ([`take_commands`](Self::take_commands)), demande quoi découper
/// ([`view`](Self::view)) et, quand le GPU a fini, dépose les pixels ([`show`](Self::show)). Il peut le faire de plusieurs
/// fils. Quand ses réglages changent, il les redonne en entier : le pont voit lui-même ce que le programme doit apprendre.
///
/// ```no_run
/// # use aimlabs_bridge::{Picture, Server, wire::DEFAULT_PORT};
/// # let (start, screen, focal, rgba) = (std::time::Instant::now(), [1920, 1080], 703.7, vec![0u8; 0]);
/// let clock = move || start.elapsed().as_secs_f64();
/// let server = Server::open(DEFAULT_PORT, false, clock)?;
/// // À chaque image, dans la boucle du jeu :
/// let (time, commands) = (clock(), server.take_commands());
/// let view = server.view(screen, focal);
/// // Plus tard, quand le GPU a rendu ce rectangle :
/// if let Some(view) = view {
///     let picture = Picture {
///         id: 1,
///         time,
///         captured_at: clock(),
///         image: view.image,
///         yaw: 0.0,
///         pitch: 0.0,
///         armed: true,
///         truth: None,
///     };
///     server.show(picture, |pixels| {
///         for (rgb, rgba) in pixels.chunks_exact_mut(3).zip(rgba.chunks_exact(4)) {
///             rgb.copy_from_slice(&rgba[..3]);
///         }
///     });
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Server {
    shared: Arc<Shared>,
}

/// Une image que le jeu dépose pour le programme. Les instants sont à l'horloge du jeu, en secondes.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Son numéro, plus grand que celui de la précédente.
    pub id: u64,
    /// L'instant de ce qu'elle montre.
    pub time: f64,
    /// L'instant où ses pixels sont devenus lisibles par le processeur.
    pub captured_at: f64,
    /// Celle que [`Server::view`] a donnée pour cette image.
    pub image: ImageGeometry,
    /// Orientation de la vue, en degrés (gauche et haut positifs).
    pub yaw: f32,
    pub pitch: f32,
    pub armed: bool,
    /// Où sont les cibles, en pixels de cette image. Le programme ne l'apprend que si les règles le permettent.
    pub truth: Option<Truth>,
}

/// Le programme connecté, tel que l'interface le montre.
#[derive(Debug, Clone, PartialEq)]
pub struct BotStatus {
    pub name: String,
    pub version: String,
    /// Le nom de la machine où il tourne.
    pub host: String,
    pub remote: bool,
    pub params: Vec<ParamSpec>,
    /// La valeur en vigueur de chaque paramètre déclaré.
    pub values: BTreeMap<String, ParamValue>,
    /// Ce qu'il regarde. `None` tant que le jeu ne lui a pas préparé d'image.
    pub view: Option<View>,
    /// Images par seconde qu'il veut au plus, s'il l'a dit.
    pub max_rate: Option<f32>,
    /// Images qu'il a fini de regarder pendant la dernière seconde : un programme lent en reçoit bien davantage.
    pub frames_per_second: f32,
    pub latency: Option<Latency>,
    /// Commandes reçues depuis sa connexion.
    pub commands: u32,
}

/// Une image envoyée au programme, et ce qu'il en a dit.
pub struct Seen {
    sent: Arc<Deposit>,
    pub shapes: Vec<DrawnShape>,
}

impl Seen {
    pub fn picture(&self) -> &Picture {
        &self.sent.picture
    }

    /// Trois octets par pixel, lignes sans remplissage.
    pub fn pixels(&self) -> &[u8] {
        &self.sent.pixels
    }
}

struct Deposit {
    picture: Picture,
    pixels: Buffer,
}

struct Shared {
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
    door: Mutex<Door>,
    /// Visiteurs en train de se présenter.
    visitors: AtomicUsize,
    state: Mutex<State>,
    /// Il y a peut-être quelque chose à envoyer.
    to_send: Condvar,
    /// Un programme est parti.
    gone: Condvar,
    buffers: Buffers,
}

#[derive(Default)]
struct State {
    closing: bool,
    remote_allowed: bool,
    rules: Rules,
    /// Les valeurs choisies pour chaque programme, connecté ou non, par nom.
    params: BTreeMap<String, BTreeMap<String, ParamValue>>,
    commands: VecDeque<TimedCommand>,
    log: VecDeque<String>,
    client: Option<Client>,
    /// Nombre de programmes accueillis jusqu'ici.
    served: u64,
}

impl Server {
    /// Ouvre le pont sur ce port (zéro : un port libre), pour cette machine seule ou pour tout le réseau. `clock` donne
    /// les secondes à l'horloge du jeu.
    pub fn open(port: u16, remote: bool, clock: impl Fn() -> f64 + Send + Sync + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            clock: Box::new(clock),
            door: Mutex::new(Door::open(port, remote)?),
            visitors: AtomicUsize::new(0),
            state: Mutex::new(State { remote_allowed: remote, ..State::default() }),
            to_send: Condvar::new(),
            gone: Condvar::new(),
            buffers: Buffers::default(),
        });
        let host = Arc::clone(&shared);
        thread::Builder::new().name("pont-accueil".into()).spawn(move || door::welcome_visitors(&host))?;
        Ok(Self { shared })
    }

    /// Où il écoute.
    pub fn address(&self) -> SocketAddr {
        lock(&self.shared.door).address()
    }

    /// Permet ou interdit les programmes d'une autre machine. Celui qui n'y a plus droit est coupé.
    pub fn set_remote(&self, allowed: bool) -> io::Result<()> {
        let mut state = lock(&self.shared.state);
        state.remote_allowed = allowed;
        if !allowed && let Some(client) = state.client.as_mut().filter(|client| client.remote) {
            client.goodbye = Some(door::remote_refused());
            self.shared.to_send.notify_all();
        }
        drop(state);
        lock(&self.shared.door).set_remote(allowed)
    }

    pub fn set_rules(&self, rules: Rules) {
        let mut state = lock(&self.shared.state);
        if state.rules != rules {
            state.rules = rules;
            if let Some(client) = &mut state.client {
                client.rules_changed = true;
                self.shared.to_send.notify_all();
            }
        }
    }

    /// Les valeurs choisies pour chaque programme, par nom de programme puis par paramètre. Celui qui est connecté
    /// apprend ce qui change pour lui, un autre recevra les siennes en arrivant.
    pub fn set_params(&self, params: &BTreeMap<String, BTreeMap<String, ParamValue>>) {
        let mut state = lock(&self.shared.state);
        if state.params != *params {
            state.params.clone_from(params);
            if let Some(client) = &mut state.client {
                let values = client.hello.values(params.get(&client.hello.name));
                if client.values != values {
                    client.values = values;
                    client.params_changed = true;
                    self.shared.to_send.notify_all();
                }
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        lock(&self.shared.state).client.is_some()
    }

    /// Le nom du programme connecté. À demander à chaque image plutôt que [`status`](Self::status), qui fait des calculs.
    pub fn bot_name(&self) -> Option<Arc<str>> {
        lock(&self.shared.state).client.as_ref().map(|client| Arc::clone(&client.name))
    }

    /// Les commandes reçues depuis le dernier appel, avec leur instant d'arrivée, dans l'ordre.
    pub fn take_commands(&self) -> Vec<TimedCommand> {
        std::mem::take(&mut lock(&self.shared.state).commands).into()
    }

    /// Ce qu'il faut découper dans l'image qui vient, pour un écran de cette taille et de cette focale (en pixels).
    /// `None` : le programme n'en veut pas, ou il n'y en a pas. À n'appeler qu'une fois par image : c'est ce qui compte
    /// les images d'un programme qui en a limité la cadence.
    pub fn view(&self, screen: [u32; 2], focal: f32) -> Option<View> {
        let now = (self.shared.clock)();
        let mut state = lock(&self.shared.state);
        let limit = state.rules.vision;
        let client = state.client.as_mut()?;
        let view = View::new(&client.hello.vision, limit, screen, focal)?;
        client.wants_image(now).then(|| {
            client.view = Some(view);
            view
        })
    }

    /// Dépose une image. `fill` en écrit les pixels, trois octets chacun, lignes sans remplissage, dans un tampon déjà à
    /// la bonne taille. Elle part dès que le programme a de la place ; si une plus récente arrive avant, elle est oubliée.
    /// Une image préparée pour un programme parti, ou à une taille qui n'est plus celle qu'on veut voir, l'est aussi.
    pub fn show(&self, picture: Picture, fill: impl FnOnce(&mut [u8])) {
        if !self.is_connected() {
            return;
        }
        let ImageGeometry { width, height, .. } = picture.image;
        let mut pixels = self.shared.buffers.take(3 * width as usize * height as usize);
        fill(&mut pixels);
        let deposit = Arc::new(Deposit { picture, pixels });
        let mut state = lock(&self.shared.state);
        let expected = |client: &&mut Client| {
            client.view.is_some_and(|view| view.image.width == width && view.image.height == height)
        };
        let forgotten = match state.client.as_mut().filter(expected) {
            Some(client) => client.waiting.replace(deposit),
            None => Some(deposit),
        };
        drop(state);
        self.shared.to_send.notify_all();
        drop(forgotten);
    }

    /// Le programme connecté et ses mesures, pour l'interface : quelques fois par seconde suffisent.
    pub fn status(&self) -> Option<BotStatus> {
        let now = (self.shared.clock)();
        let (mut status, decisions) = {
            let state = lock(&self.shared.state);
            let client = state.client.as_ref()?;
            let status = BotStatus {
                name: client.hello.name.clone(),
                version: client.hello.version.clone(),
                host: client.hello.host.clone(),
                remote: client.remote,
                params: client.hello.params.clone(),
                values: client.values.clone(),
                view: client.view,
                max_rate: Some(client.hello.vision.max_rate).filter(|rate| *rate > 0.0),
                frames_per_second: client.timings.frames_per_second(now),
                latency: None,
                commands: client.commands,
            };
            (status, client.timings.recent(now))
        };
        status.latency = latency::summarize(&decisions);
        Some(status)
    }

    /// Ce que le programme a dessiné sur la dernière image qu'il a fini de regarder, s'il y a dessiné quelque chose.
    pub fn drawing(&self) -> Option<Arc<Drawing>> {
        lock(&self.shared.state).client.as_ref()?.drawing.clone()
    }

    /// La dernière image où le programme a dessiné, avec ses dessins ; s'il ne dessine pas, la dernière envoyée.
    pub fn seen(&self) -> Option<Seen> {
        let mut state = lock(&self.shared.state);
        let client = state.client.as_mut()?;
        client.watched_until = Some(Instant::now() + WATCH_TIME);
        if let (Some(drawing), Some(sent)) = (&client.drawing, &client.drawn_on) {
            return Some(Seen { sent: Arc::clone(sent), shapes: drawing.shapes.clone() });
        }
        Some(Seen { sent: Arc::clone(client.sent.back()?), shapes: Vec::new() })
    }

    /// Ce que le programme a écrit dans le journal depuis le dernier appel, et pourquoi le pont l'a coupé s'il l'a fait.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.shared.state).log).into()
    }

    /// Demande au programme de s'arrêter.
    pub fn dismiss(&self) {
        if let Some(client) = &mut lock(&self.shared.state).client {
            client.goodbye = Some(Goodbye::Stop);
            self.shared.to_send.notify_all();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        lock(&self.shared.door).close();
        let mut state = lock(&self.shared.state);
        state.closing = true;
        self.shared.to_send.notify_all();
        let (state, _) = self
            .shared
            .gone
            .wait_timeout_while(state, FAREWELL_TIME, |state| state.client.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(client) = &state.client {
            // Il ne lit plus : rien ne sert d'attendre. S'il est déjà parti, il n'y a rien à fermer.
            let _ = client.stream.shutdown(Shutdown::Both);
        }
    }
}
