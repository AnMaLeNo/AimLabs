//! La connexion d'un programme au jeu, et le fil qui en reçoit tout.

use std::collections::BTreeMap;
use std::io::{self, BufReader, Read};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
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
use crate::wire::{self, FrameHeader, Goodbye, Hello, Kind, PixelFormat, SILENCE, Welcome};

/// Entre deux essais, quand le jeu n'est pas là.
const RETRY_PERIOD: Duration = Duration::from_millis(250);
const CONNECT_TIME: Duration = Duration::from_secs(1);

pub(crate) struct Link {
    output: Arc<Mutex<TcpStream>>,
    news: Arc<(Mutex<News>, Condvar)>,
    reader: Option<JoinHandle<()>>,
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
        match wire::read_message(&mut stream, &mut body)? {
            Kind::Welcome => Ok(Ok((Self::new(stream)?, wire::from_json(&body)?))),
            Kind::Goodbye => Ok(Err(wire::from_json(&body)?)),
            kind => Err(wire::invalid(format!("message {kind:?} au lieu d'une réponse"))),
        }
    }

    fn new(stream: TcpStream) -> io::Result<Self> {
        let output = Arc::new(Mutex::new(stream.try_clone()?));
        let news = Arc::<(Mutex<News>, Condvar)>::default();
        let (replies, inbox) = (Arc::clone(&output), Arc::clone(&news));
        let reader = thread::Builder::new().name("pont-lecture".into()).spawn(move || {
            let end = receive(&stream, &replies, &inbox).unwrap_or(Goodbye::Closing);
            lock(&inbox.0).end = Some(end);
            inbox.1.notify_all();
        })?;
        Ok(Self { output, news, reader: Some(reader) })
    }

    /// Attend une image, ou la fin.
    pub fn wait(&self) -> News {
        let (news, arrived) = &*self.news;
        let mut news = arrived
            .wait_while(lock(news), |news| news.frame.is_none() && news.end.is_none())
            .unwrap_or_else(PoisonError::into_inner);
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
    let mut failure = io::ErrorKind::NotFound.into();
    for address in address.to_socket_addrs()? {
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
            "rien n'écoute à cette adresse. Est-il lancé ? D'une autre machine, ses réglages le permettent-ils ?".into()
        }
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "cette machine ne répond pas".into(),
        // macOS répond ainsi à un programme qui n'a pas le droit au réseau local, même si la machine est là.
        io::ErrorKind::HostUnreachable if cfg!(target_os = "macos") => {
            "cette machine est injoignable. Si elle est allumée, macOS interdit sans doute le réseau local à ce programme : \
             Réglages Système, Confidentialité et sécurité, Réseau local, puis autorise l'app qui le lance (le Terminal)"
                .into()
        }
        _ => error.to_string(),
    }
}

/// Reçoit tout ce que dit le jeu, jusqu'à ce qu'il coupe.
fn receive(
    stream: &TcpStream,
    replies: &Mutex<TcpStream>,
    (news, arrived): &(Mutex<News>, Condvar),
) -> io::Result<Goodbye> {
    let mut input = BufReader::with_capacity(16 << 10, stream);
    let buffers = Buffers::default();
    let mut body = Vec::new();
    loop {
        let (kind, length) = wire::read_header(&mut input)?;
        if kind == Kind::Frame {
            let frame = read_frame(&mut input, length, &buffers, &mut body)?;
            let id = frame.id();
            let skipped = lock(news).frame.replace((frame, Instant::now()));
            arrived.notify_all();
            drop(skipped);
            wire::write_message(&mut *lock(replies), Kind::Received, &id.to_le_bytes())?;
            continue;
        }
        body.resize(length, 0);
        input.read_exact(&mut body)?;
        match kind {
            Kind::Params => lock(news).params = Some(wire::from_json(&body)?),
            Kind::Rules => lock(news).rules = Some(wire::from_json(&body)?),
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
