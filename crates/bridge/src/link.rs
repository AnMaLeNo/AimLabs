//! La connexion d'un programme au jeu, et le fil qui en reçoit tout.

use std::collections::BTreeMap;
use std::io::{self, BufReader, Read};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Rules;
use serde::Serialize;

use crate::buffers::{Buffers, lock};
use crate::frame::Frame;
use crate::game::{Error, Result};
use crate::strips;
use crate::wire::{self, FrameHeader, Goodbye, Hello, Kind, PixelFormat, SILENCE, Side, Welcome, is_remote};

/// Entre deux essais, quand le jeu n'est pas là.
const RETRY_PERIOD: Duration = Duration::from_millis(250);
const CONNECT_TIME: Duration = Duration::from_secs(1);
/// Au plus longtemps que le programme attend une image sans dormir.
const AWAKE: Duration = Duration::from_millis(10);

pub(crate) struct Link {
    output: Arc<Mutex<TcpStream>>,
    inbox: Arc<Inbox>,
    reader: Option<JoinHandle<()>>,
    remote: bool,
    /// La dernière attente a été courte : la prochaine le sera sans doute.
    brisk: bool,
}

#[derive(Default)]
struct Inbox {
    news: Mutex<News>,
    arrived: Condvar,
    /// Une image ou la fin est là : se lit sans prendre le verrou.
    ready: AtomicBool,
}

/// Ce qui est arrivé et que le programme n'a pas encore pris.
#[derive(Default)]
pub(crate) struct News {
    /// La dernière image, et l'instant où elle a été complète.
    pub frame: Option<(Frame, Instant)>,
    pub params: Option<BTreeMap<String, ParamValue>>,
    pub rules: Option<Rules>,
    /// La connexion est finie, et rien d'autre ne viendra.
    pub end: Option<Goodbye>,
}

impl Link {
    /// Se connecte, en essayant jusqu'à ce que le jeu soit là.
    pub fn open(hello: &Hello, address: &str) -> Result<(Self, Welcome)> {
        let mut told = None;
        loop {
            let reason = match Self::try_open(hello, address) {
                Ok(Ok((link, welcome))) => {
                    eprintln!("Connecté au jeu ({address}, version {}).", welcome.game_version);
                    return Ok((link, welcome));
                }
                Ok(Err(Goodbye::Refused { reason })) => return Err(Error::Refused(reason)),
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    return Err(Error::NotTheGame(address.into()));
                }
                Ok(Err(Goodbye::Closing | Goodbye::Stop)) => "il est en train de se fermer".into(),
                Err(error) => explain(&error),
            };
            if told.as_ref() != Some(&reason) {
                eprintln!("J'attends le jeu ({address}) : {reason}.");
                told = Some(reason);
            }
            thread::sleep(RETRY_PERIOD);
        }
    }

    fn try_open(hello: &Hello, address: &str) -> io::Result<std::result::Result<(Self, Welcome), Goodbye>> {
        let mut stream = connect(address)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(SILENCE))?;
        stream.set_write_timeout(Some(SILENCE))?;
        wire::write_json(&mut stream, Kind::Hello, hello)?;
        let mut body = Vec::new();
        match wire::read_message(&mut stream, Side::Game, &mut body)? {
            Kind::Welcome => Ok(Ok((Self::new(stream)?, wire::from_json(&body)?))),
            Kind::Goodbye => Ok(Err(wire::from_json(&body)?)),
            kind => Err(wire::invalid(format!("message {kind:?} au lieu d'une réponse"))),
        }
    }

    fn new(stream: TcpStream) -> io::Result<Self> {
        let remote = is_remote(&stream)?;
        let output = Arc::new(Mutex::new(stream.try_clone()?));
        let inbox = Arc::<Inbox>::default();
        let (replies, mail) = (Arc::clone(&output), Arc::clone(&inbox));
        let reader = thread::Builder::new().name("pont-lecture".into()).spawn(move || {
            let end = receive(&stream, &replies, &mail).unwrap_or(Goodbye::Closing);
            mail.deliver(|news| news.end = Some(end));
        })?;
        Ok(Self { output, inbox, reader: Some(reader), remote, brisk: false })
    }

    pub fn is_remote(&self) -> bool {
        self.remote
    }

    /// Attend une image, ou la fin.
    ///
    /// D'une autre machine, et tant que les images se suivent de près, l'attente se fait sans dormir : là-bas rien d'autre
    /// ne travaille, et un cœur qui s'endort entre deux images se réveille au ralenti. Avec `debutant` sur un MacBook M5,
    /// la commande arrive ainsi en 1,26 ms au lieu de 1,61, et le programme réfléchit quatre fois plus vite. Sur la machine
    /// du jeu, on n'y gagnerait que 0,05 ms, en lui prenant un cœur.
    pub fn wait(&mut self) -> News {
        let start = Instant::now();
        while self.brisk && !self.inbox.ready.load(Ordering::Acquire) && start.elapsed() < AWAKE {
            std::hint::spin_loop();
        }
        let mut news = self
            .inbox
            .arrived
            .wait_while(lock(&self.inbox.news), |news| news.frame.is_none() && news.end.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        self.brisk = self.remote && start.elapsed() < AWAKE;
        self.inbox.ready.store(news.end.is_some(), Ordering::Release);
        // La fin reste : une dernière image peut encore passer avant elle.
        News { frame: news.frame.take(), params: news.params.take(), rules: news.rules.take(), end: news.end.clone() }
    }

    /// Une écriture qui échoue veut dire que le jeu n'est plus là : la lecture le dira.
    pub fn send(&self, kind: Kind, body: &[u8]) {
        let _ = wire::write_message(&mut *lock(&self.output), kind, body);
    }

    pub fn send_json(&self, kind: Kind, body: &impl Serialize) {
        let _ = wire::write_json(&mut *lock(&self.output), kind, body);
    }
}

impl Inbox {
    /// Dépose une image ou la fin, et réveille le programme.
    fn deliver(&self, put: impl FnOnce(&mut News)) {
        let mut news = lock(&self.news);
        put(&mut news);
        self.ready.store(true, Ordering::Release);
        drop(news);
        self.arrived.notify_all();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Réveille le fil de lecture ; si le jeu est déjà parti, il n'y a rien à fermer.
        let _ = lock(&self.output).shutdown(Shutdown::Both);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn connect(address: &str) -> io::Result<TcpStream> {
    let unknown = || io::Error::new(io::ErrorKind::NotFound, "aucune machine ne porte ce nom");
    let mut failure = unknown();
    for address in address.to_socket_addrs().map_err(|_| unknown())? {
        match TcpStream::connect_timeout(&address, CONNECT_TIME) {
            Ok(stream) => return Ok(stream),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// Pourquoi le jeu n'est pas joignable, et quoi vérifier.
fn explain(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::ConnectionRefused => {
            "rien n'écoute à cette adresse. Lance-le ; s'il est sur une autre machine, ses réglages doivent aussi le permettre"
                .into()
        }
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "cette machine ne répond pas".into(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset => "il a coupé avant de répondre".into(),
        io::ErrorKind::NotFound => error.to_string(),
        // macOS répond ainsi à un programme qui n'a pas le droit au réseau local, même si la machine est là.
        io::ErrorKind::HostUnreachable if cfg!(target_os = "macos") => {
            "cette machine est injoignable. Si elle est allumée, macOS interdit sans doute le réseau local à ce bot : \
             Réglages Système, Confidentialité et sécurité, Réseau local, puis autorise l'app qui le lance (le Terminal)"
                .into()
        }
        _ => format!("connexion impossible ({error})"),
    }
}

/// Reçoit tout ce que dit le jeu, jusqu'à ce qu'il coupe.
fn receive(stream: &TcpStream, replies: &Mutex<TcpStream>, inbox: &Inbox) -> io::Result<Goodbye> {
    let mut input = BufReader::with_capacity(16 << 10, stream);
    let buffers = Buffers::default();
    let mut body = Vec::new();
    loop {
        let (kind, length) = wire::read_header(&mut input, Side::Game)?;
        if kind == Kind::Frame {
            let frame = read_frame(&mut input, length, &buffers, &mut body)?;
            let id = frame.id();
            let arrival = (frame, Instant::now());
            let mut skipped = None;
            inbox.deliver(|news| skipped = news.frame.replace(arrival));
            drop(skipped);
            wire::write_message(&mut *lock(replies), Kind::Received, &id.to_le_bytes())?;
            continue;
        }
        wire::read_body(&mut input, length, &mut body)?;
        match kind {
            Kind::Params => lock(&inbox.news).params = Some(wire::from_json(&body)?),
            Kind::Rules => lock(&inbox.news).rules = Some(wire::from_json(&body)?),
            Kind::Alive => wire::write_message(&mut *lock(replies), Kind::Alive, &[])?,
            Kind::Goodbye => return wire::from_json(&body),
            _ => return Err(wire::invalid(format!("le jeu n'envoie pas de message {kind:?}"))),
        }
    }
}

fn read_frame(input: &mut impl Read, length: usize, buffers: &Buffers, scratch: &mut Vec<u8>) -> io::Result<Frame> {
    let mut header = [0; FrameHeader::SIZE];
    input.read_exact(&mut header)?;
    let header = FrameHeader::from_bytes(&header)?;
    let size = 3 * usize::from(header.width) * usize::from(header.height);
    let inside = match header.pixels {
        PixelFormat::Rgb8 => size,
        PixelFormat::QoiStrips => 0,
    };
    if header.pixels_len as usize != inside || FrameHeader::SIZE + header.truth_len as usize + inside != length {
        return Err(wire::invalid("une image n'a pas la longueur qu'elle annonce".into()));
    }
    scratch.resize(header.truth_len as usize, 0);
    input.read_exact(scratch)?;
    let truth = if scratch.is_empty() { None } else { Some(wire::from_json(scratch)?) };
    let mut pixels = buffers.take(size);
    match header.pixels {
        PixelFormat::Rgb8 => input.read_exact(&mut pixels)?,
        PixelFormat::QoiStrips => strips::read(input, header.width, &mut pixels, scratch)?,
    }
    Ok(Frame { header, truth, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_for_the_game_says_why() {
        let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        assert!(explain(&connect(&nobody).unwrap_err()).contains("rien n'écoute"));
        assert!(explain(&connect("cette-machine.invalid:7777").unwrap_err()).contains("ne porte ce nom"));
    }

    #[test]
    fn an_image_that_lies_about_its_length_is_refused() {
        let header = FrameHeader { width: 10, height: 10, pixels_len: 300, ..FrameHeader::default() };
        let read = |header: FrameHeader, length| {
            let bytes = [&header.to_bytes()[..], &[0; 300]].concat();
            read_frame(&mut &*bytes, length, &Buffers::default(), &mut Vec::new())
        };
        assert!(read(header, 364).is_ok());
        for (lie, length) in [
            (header, 365),
            (FrameHeader { height: 11, ..header }, 364),
            (FrameHeader { truth_len: 10, ..header }, 364),
            (FrameHeader { pixels: PixelFormat::QoiStrips, ..header }, 364),
        ] {
            assert_eq!(read(lie, length).err().map(|error| error.kind()), Some(io::ErrorKind::InvalidData), "{lie:?}");
        }
    }
}
