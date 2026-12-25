//! Le programme connecté : ce qu'on sait de lui, ce qu'il dit, ce qu'on lui envoie.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufReader, Read};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_core::bot::{BotCommand, Drawing, TimedCommand};
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Rules;

use super::latency::Timings;
use super::{Deposit, Shared};
use crate::buffers::lock;
use crate::strips;
use crate::view::View;
use crate::wire::{
    self, ALIVE_PERIOD, COMMAND_SIZE, Encoding, FrameHeader, Goodbye, Hello, Kind, PixelFormat, SILENCE, Side, Thought,
    Vision, Welcome,
};

/// Images envoyées que le programme n'a pas encore reçues en entier, au plus : une qui voyage, une derrière elle.
///
/// Mesuré du jeu à un bot sur un Mac, à 1 Gb/s : avec une seule, le câble reste vide le temps que la réponse revienne ; le bot
/// voit un tiers d'images en moins, et ce qu'il sait quand il agit est plus vieux de 0,3 ms. Cela tient à des images de 20 à
/// 50 Ko : trois fois plus lourdes, la seconde ferait la queue derrière la première, et une seule vaudrait mieux.
const IN_FLIGHT: usize = 2;
/// Commandes gardées si le jeu ne les prend pas ; les plus anciennes partent d'abord.
const COMMANDS_KEPT: usize = 4096;
/// Lignes de journal gardées si l'interface ne les prend pas.
const LOG_KEPT: usize = 500;
/// Images gardées pour l'interface pendant qu'elle les regarde, le temps que le programme annonce celle qu'il prend.
const SEEN_KEPT: usize = 32;
/// Le temps laissé au programme pour lire pourquoi on le coupe.
const LINGER_TIME: Duration = Duration::from_millis(500);

pub(super) struct Client {
    /// Distingue cette connexion des autres : les fils d'un programme parti ne touchent pas à celui qui l'a remplacé.
    pub serial: u64,
    pub name: Arc<str>,
    pub hello: Hello,
    pub remote: bool,
    pub stream: TcpStream,
    pub heard_at: Instant,
    pub values: BTreeMap<String, ParamValue>,

    // Ce qui attend d'être envoyé.
    pub params_changed: bool,
    pub rules_changed: bool,
    pub goodbye: Option<Goodbye>,
    /// La plus récente des images déposées, si elle n'est pas partie.
    pub waiting: Option<Arc<Deposit>>,
    in_flight: VecDeque<u64>,

    // Ce que l'interface montre.
    pub view: Option<View>,
    pub drawing: Option<Arc<Drawing>>,
    /// L'image où il a fait ce dessin, si on l'a encore.
    pub drawn_on: Option<Arc<Deposit>>,
    /// L'image qu'il regarde, s'il l'a annoncée.
    looking: Option<Arc<Deposit>>,
    /// Les dernières images envoyées : une seule, sauf quand l'interface les regarde.
    pub sent: VecDeque<Arc<Deposit>>,
    pub watched_until: Option<Instant>,
    pub commands: u32,
    pub timings: Timings,

    /// L'instant de la prochaine image, pour un programme qui en a limité la cadence.
    next_image: f64,
}

impl Client {
    pub fn new(
        serial: u64,
        hello: Hello,
        values: BTreeMap<String, ParamValue>,
        remote: bool,
        stream: TcpStream,
    ) -> Self {
        Self {
            serial,
            name: hello.name.as_str().into(),
            hello,
            remote,
            stream,
            heard_at: Instant::now(),
            values,
            params_changed: false,
            rules_changed: false,
            goodbye: None,
            waiting: None,
            in_flight: VecDeque::new(),
            view: None,
            drawing: None,
            drawn_on: None,
            looking: None,
            sent: VecDeque::new(),
            watched_until: None,
            commands: 0,
            timings: Timings::default(),
            next_image: 0.0,
        }
    }

    /// Le programme veut l'image de cet instant. La cadence moyenne est celle qu'il a demandée, même si elle ne tombe pas
    /// juste avec celle du jeu.
    pub fn wants_image(&mut self, now: f64) -> bool {
        let rate = f64::from(self.hello.vision.max_rate);
        if rate > 0.0 {
            let period = 1.0 / rate;
            // Un jeu qui suit cette cadence n'est jamais à l'heure pile : un peu en avance, son image compte.
            if now < self.next_image - period / 4.0 {
                return false;
            }
            self.next_image = if now - self.next_image > period { now } else { self.next_image } + period;
        }
        true
    }

    fn find_sent(&self, id: u64) -> Option<Arc<Deposit>> {
        self.sent.iter().rev().find(|sent| sent.picture.id == id).cloned()
    }

    /// La prochaine chose à lui envoyer, la plus pressée d'abord.
    fn next_errand(&mut self, rules: Rules, closing: bool) -> Option<Errand> {
        // Un programme à qui on a demandé de s'arrêter ne doit pas attendre que le jeu revienne.
        if let Some(goodbye) = self.goodbye.take().or(closing.then_some(Goodbye::Closing)) {
            return Some(Errand::Goodbye(goodbye));
        }
        if std::mem::take(&mut self.rules_changed) {
            return Some(Errand::Rules(rules));
        }
        if std::mem::take(&mut self.params_changed) {
            return Some(Errand::Params(self.values.clone()));
        }
        if self.in_flight.len() == IN_FLIGHT {
            return None;
        }
        let deposit = self.waiting.take()?;
        self.in_flight.push_back(deposit.picture.id);
        self.timings.sent(&deposit.picture);
        let kept = if self.watched_until.is_some_and(|until| Instant::now() < until) { SEEN_KEPT } else { 1 };
        self.sent.push_back(Arc::clone(&deposit));
        self.sent.drain(..self.sent.len().saturating_sub(kept));
        Some(Errand::Image { deposit, truth: rules.truth, encoding: self.hello.vision.encoding })
    }
}

/// Une chose à envoyer.
enum Errand {
    Image { deposit: Arc<Deposit>, truth: bool, encoding: Encoding },
    Params(BTreeMap<String, ParamValue>),
    Rules(Rules),
    Alive,
    Goodbye(Goodbye),
}

/// Une chose dite par le programme.
enum Said {
    Alive,
    Received(u64),
    Looking(u64),
    Commands { seen: u64, commands: Vec<BotCommand> },
    Thought(Thought),
    Drawing(Drawing),
    Vision(Vision),
    Log(String),
}

impl Said {
    fn parse(kind: Kind, body: &[u8]) -> io::Result<Self> {
        let malformed = || wire::invalid(format!("message {kind:?} de {} octets, mal formé", body.len()));
        let number = || body.try_into().map(u64::from_le_bytes).map_err(|_| malformed());
        Ok(match kind {
            Kind::Alive => Self::Alive,
            Kind::Received => Self::Received(number()?),
            Kind::Looking => Self::Looking(number()?),
            Kind::Commands => {
                let (seen, commands) = body.split_first_chunk::<8>().ok_or_else(malformed)?;
                let (commands, []) = commands.as_chunks::<COMMAND_SIZE>() else {
                    return Err(malformed());
                };
                let commands = commands.iter().map(wire::command_from_bytes).collect::<io::Result<_>>()?;
                Self::Commands { seen: u64::from_le_bytes(*seen), commands }
            }
            Kind::Thought => Self::Thought(Thought::from_bytes(body.try_into().map_err(|_| malformed())?)),
            Kind::Drawing => {
                let drawing: Drawing = wire::from_json(body)?;
                if !drawing.shapes.iter().all(wire::is_drawable) {
                    return Err(malformed());
                }
                Self::Drawing(drawing)
            }
            Kind::Vision => Self::Vision(wire::from_json(body)?),
            Kind::Log => Self::Log(wire::printable(&String::from_utf8_lossy(body))),
            _ => return Err(wire::invalid(format!("message {kind:?} hors de propos"))),
        })
    }
}

/// Reste avec le programme jusqu'à son départ. Ce fil lit, un autre écrit.
pub(super) fn serve(shared: &Arc<Shared>, stream: TcpStream, serial: u64, welcome: Welcome) {
    let writer = stream.try_clone().and_then(|stream| {
        let shared = Arc::clone(shared);
        thread::Builder::new().name("pont-envoi".into()).spawn(move || {
            // Une écriture impossible veut dire qu'il est parti : la lecture s'arrête aussi.
            let _ = write_to(&shared, serial, &stream, &welcome);
            shared.leave(serial);
        })
    });
    if writer.is_ok() {
        match read_from(shared, serial, &stream) {
            // Il parle, mais pas comme il faut : autant que son auteur le sache.
            Err(error) if error.kind() == io::ErrorKind::InvalidData => shared.expel(serial, &error.to_string()),
            _ => shared.leave(serial),
        }
    }
    linger(&stream);
    shared.leave(serial);
}

fn read_from(shared: &Shared, serial: u64, stream: &TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(SILENCE))?;
    let mut input = BufReader::with_capacity(16 << 10, stream);
    let mut body = Vec::new();
    loop {
        let kind = wire::read_message(&mut input, Side::Bot, &mut body)?;
        let at = (shared.clock)();
        if !shared.hear(serial, Said::parse(kind, &body)?, at) {
            return Ok(());
        }
    }
}

fn write_to(shared: &Shared, serial: u64, mut stream: &TcpStream, welcome: &Welcome) -> io::Result<()> {
    wire::write_json(&mut stream, Kind::Welcome, welcome)?;
    let mut spoke_at = Instant::now();
    let mut scratch = Vec::new();
    while let Some((errand, remote)) = shared.next_errand(serial, spoke_at) {
        match errand {
            Errand::Image { deposit, truth, encoding } => {
                let picture = &deposit.picture;
                let truth = match &picture.truth {
                    Some(told) if truth => serde_json::to_vec(told)?,
                    _ => Vec::new(),
                };
                let pixels = &*deposit.pixels;
                let packed = encoding == Encoding::Qoi || encoding == Encoding::Auto && remote;
                let header = FrameHeader {
                    id: picture.id,
                    time_us: (picture.time * 1e6).round() as u64,
                    width: picture.image.width as u16,
                    height: picture.image.height as u16,
                    pixels: if packed { PixelFormat::QoiStrips } else { PixelFormat::Rgb8 },
                    armed: picture.armed,
                    focal: picture.image.focal,
                    yaw: picture.yaw,
                    pitch: picture.pitch,
                    truth_len: truth.len() as u32,
                    pixels_len: if packed { 0 } else { pixels.len() as u32 },
                };
                if packed {
                    strips::write(&mut stream, &header, &truth, pixels, &mut scratch)?;
                } else {
                    wire::write_frame(&mut stream, &header, &truth, pixels)?;
                }
            }
            Errand::Params(values) => wire::write_json(&mut stream, Kind::Params, &values)?,
            Errand::Rules(rules) => wire::write_json(&mut stream, Kind::Rules, &rules)?,
            Errand::Alive => wire::write_message(&mut stream, Kind::Alive, &[])?,
            Errand::Goodbye(goodbye) => {
                wire::write_json(&mut stream, Kind::Goodbye, &goodbye)?;
                return stream.shutdown(Shutdown::Write);
            }
        }
        spoke_at = Instant::now();
    }
    Ok(())
}

impl Shared {
    /// Attend quelque chose à envoyer à ce programme, et dit s'il est sur une autre machine. `None` : il n'est plus là.
    fn next_errand(&self, serial: u64, spoke_at: Instant) -> Option<(Errand, bool)> {
        let mut state = lock(&self.state);
        loop {
            let (closing, rules) = (state.closing, state.rules);
            let client = state.client.as_mut().filter(|client| client.serial == serial)?;
            let remote = client.remote;
            if let Some(errand) = client.next_errand(rules, closing) {
                return Some((errand, remote));
            }
            let Some(patience) = ALIVE_PERIOD.checked_sub(spoke_at.elapsed()) else {
                return Some((Errand::Alive, remote));
            };
            (state, _) = self.to_send.wait_timeout(state, patience).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Retient ce que le programme vient de dire. `false` : ce n'est plus lui qui est connecté.
    fn hear(&self, serial: u64, said: Said, at: f64) -> bool {
        let mut state = lock(&self.state);
        let state = &mut *state;
        let Some(client) = state.client.as_mut().filter(|client| client.serial == serial) else {
            return false;
        };
        client.heard_at = Instant::now();
        match said {
            Said::Alive => {}
            Said::Received(id) => {
                client.in_flight.retain(|sent| *sent > id);
                self.to_send.notify_all();
            }
            Said::Looking(id) => client.looking = client.find_sent(id),
            Said::Commands { seen, commands } => {
                client.commands = client.commands.saturating_add(commands.len() as u32);
                client.timings.decided(seen, at);
                state.commands.extend(commands.into_iter().map(|command| TimedCommand { at, command }));
                state.commands.drain(..state.commands.len().saturating_sub(COMMANDS_KEPT));
            }
            Said::Thought(thought) => {
                client.timings.thought(thought, at);
                // Un dessin vaut pour son image : si le programme n'a rien dessiné sur celle-ci, il n'y a plus rien.
                client.drawing.take_if(|drawing| drawing.frame != thought.frame);
            }
            Said::Drawing(drawing) => {
                let looking = client.looking.take().filter(|looking| looking.picture.id == drawing.frame);
                client.drawn_on = looking.or_else(|| client.find_sent(drawing.frame));
                client.drawing = Some(Arc::new(drawing));
            }
            Said::Vision(vision) => client.hello.vision = vision,
            Said::Log(text) => state.log(text.lines()),
        }
        true
    }

    /// Coupe un programme qui ne parle pas comme il faut, en lui disant pourquoi.
    fn expel(&self, serial: u64, fault: &str) {
        let mut state = lock(&self.state);
        let state = &mut *state;
        if let Some(client) = state.client.as_mut().filter(|client| client.serial == serial) {
            client.goodbye = Some(Goodbye::Refused { reason: fault.to_owned() });
            let line = format!("« {} » a été coupé : {fault}", client.hello.name);
            state.log([line.as_str()]);
            self.to_send.notify_all();
        }
    }

    /// Libère la place de ce programme, si elle est encore à lui.
    fn leave(&self, serial: u64) {
        let left = lock(&self.state).client.take_if(|client| client.serial == serial);
        if left.is_some() {
            self.to_send.notify_all();
            self.gone.notify_all();
        }
    }
}

impl super::State {
    fn log<'a>(&mut self, lines: impl IntoIterator<Item = &'a str>) {
        self.log.extend(lines.into_iter().map(str::to_owned));
        self.log.drain(..self.log.len().saturating_sub(LOG_KEPT));
    }
}

/// Lit dans le vide jusqu'à ce que l'autre ferme. Fermer avec des octets non lus lui ferait perdre notre dernier message.
pub(super) fn linger(mut stream: &TcpStream) {
    let until = Instant::now() + LINGER_TIME;
    let mut scrap = [0; 4096];
    while let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
        if stream.set_read_timeout(Some(left)).is_err() || !matches!(stream.read(&mut scrap), Ok(1..)) {
            return;
        }
    }
}
