//! La partie, vue d'un programme de visée : les images arrivent, ses décisions repartent.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, BufReader, Read};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aimlabs_core::bot::{BotCommand, Drawing, DrawnShape, Truth};
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Rules;

use crate::buffers::{Buffer, Buffers, lock};
use crate::frame::Frame;
use crate::jpeg;
use crate::wire::{self, FrameHeader, Goodbye, Hello, Kind, PixelFormat, SILENCE, Thought, Vision, Welcome};

pub type Result<T> = std::result::Result<T, Error>;

/// Pourquoi le programme ne peut pas continuer. Une coupure n'en est pas une : il attend que le jeu revienne.
#[derive(thiserror::Error)]
pub enum Error {
    #[error("adresse du jeu incomprise : « {0} ». Il faut un hôte, ou un hôte et un port : 192.168.1.181:7777")]
    Address(String),
    #[error("ce qui répond en {0} n'est pas AimLabs")]
    NotTheGame(String),
    #[error("programme mal déclaré : {0}")]
    Declaration(String),
    #[error("le jeu a refusé ce programme : {0}")]
    Refused(String),
    #[error("{0} : une valeur n'est pas un nombre (une division par zéro, sans doute)")]
    NotANumber(&'static str),
    #[error("image illisible : {0}")]
    Image(io::Error),
}

/// Un `main` qui rend une erreur la montre par `Debug` : autant que ce soit la phrase.
impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// Entre deux essais, quand le jeu n'est pas là.
const RETRY_PERIOD: Duration = Duration::from_millis(250);
const CONNECT_TIME: Duration = Duration::from_secs(1);

/// Le jeu, une fois connecté.
///
/// Un fil reçoit les images en continu et ne garde que la plus récente. Si le jeu s'arrête, [`Game::next_frame`] attend
/// qu'il revienne et reprend ; ce qui est envoyé entre-temps est perdu, et n'aurait plus de sens.
pub struct Game {
    hello: Hello,
    address: String,
    link: Link,
    rules: Rules,
    values: BTreeMap<String, ParamValue>,
    thinking: Option<Thinking>,
    jpeg: Option<jpeg::Decoder>,
}

/// L'image en main.
struct Thinking {
    frame: u64,
    since: Instant,
    /// Temps écoulé à la première commande.
    decided: Option<Duration>,
}

impl Game {
    pub(crate) fn join(hello: Hello, address: String) -> Result<Self> {
        let (link, welcome) = Link::open(&hello, &address)?;
        let values = hello.values(Some(&welcome.params));
        Ok(Self { hello, address, link, rules: welcome.rules, values, thinking: None, jpeg: None })
    }

    /// Attend l'image suivante : la plus récente, celles que le programme n'a pas eu le temps de voir sont sautées. Si le
    /// jeu n'est plus là, attend qu'il revienne. `None` : la personne qui joue a demandé au programme de s'arrêter.
    pub fn next_frame(&mut self) -> Result<Option<Frame>> {
        if let Some(Thinking { frame, since, decided }) = self.thinking.take() {
            let think_us = decided.unwrap_or_else(|| since.elapsed()).as_micros() as u32;
            self.link.send(Kind::Thought, &Thought { frame, think_us }.to_bytes());
        }
        loop {
            let news = self.link.wait();
            if let Some(rules) = news.rules {
                self.rules = rules;
            }
            if let Some(values) = news.params {
                self.values = self.hello.values(Some(&values));
            }
            if let Some(arrival) = news.image {
                return self.open(arrival).map(Some);
            }
            match news.end {
                None => {}
                Some(Goodbye::Stop) => return Ok(None),
                Some(Goodbye::Refused { reason }) => return Err(Error::Refused(reason)),
                Some(Goodbye::Closing) => {
                    eprintln!("Le jeu n'est plus là.");
                    let (link, welcome) = Link::open(&self.hello, &self.address)?;
                    self.link = link;
                    self.rules = welcome.rules;
                    self.values = self.hello.values(Some(&welcome.params));
                }
            }
        }
    }

    fn open(&mut self, arrival: Arrival) -> Result<Frame> {
        let Arrival { header, truth, body, at } = arrival;
        let pixels = match header.pixels {
            PixelFormat::Rgb8 => body,
            PixelFormat::JpegStrips => {
                let decoder = match &mut self.jpeg {
                    Some(decoder) => decoder,
                    None => self.jpeg.insert(jpeg::Decoder::new().map_err(Error::Image)?),
                };
                let mut pixels = self.link.buffers.take(size(&header));
                decoder.decode(&body, header.width, &mut pixels).map_err(Error::Image)?;
                pixels
            }
        };
        self.thinking = Some(Thinking { frame: header.id, since: at, decided: None });
        Ok(Frame { header, truth, pixels })
    }

    /// Tourne la vue de tant de degrés vers la droite et vers le haut.
    pub fn turn(&mut self, right: f32, up: f32) -> Result<()> {
        finite("turn", [right, up])?;
        self.command(BotCommand::Turn { right, up })
    }

    /// Amène le réticule sur ce que l'image montrait en ce point, même si la vue a tourné depuis.
    pub fn aim_at(&mut self, frame: &Frame, x: f32, y: f32) -> Result<()> {
        finite("aim_at", [x, y])?;
        self.command(BotCommand::AimAt { frame: frame.id(), x, y })
    }

    /// Tire tout de suite.
    pub fn fire(&mut self) -> Result<()> {
        self.command(BotCommand::Fire)
    }

    /// Tire `after` secondes après l'instant que montrait l'image ([`Frame::time`]) : le jeu exécute à cet instant-là, le
    /// temps que la commande met à arriver ne compte pas. Un instant déjà passé vaut « tout de suite ». Remplace un tir
    /// déjà prévu.
    pub fn fire_at(&mut self, frame: &Frame, after: f64) -> Result<()> {
        finite("fire_at", [after as f32])?;
        self.command(BotCommand::FireAt { frame: frame.id(), after_us: (after * 1e6).round() as u32 })
    }

    /// Annule le tir prévu.
    pub fn hold_fire(&mut self) -> Result<()> {
        self.command(BotCommand::HoldFire)
    }

    /// Dit au jeu : « sur cette image, la cible est sous le réticule ». Ne tire pas ; certaines épreuves le jugent.
    pub fn mark(&mut self, frame: &Frame) -> Result<()> {
        self.command(BotCommand::Mark { frame: frame.id() })
    }

    /// Montre, par-dessus le jeu et dans l'interface, ce que le programme a vu sur cette image. Le dessin vaut pour elle
    /// seule : une image traitée sans dessin l'efface.
    pub fn draw(&mut self, frame: &Frame, shapes: impl IntoIterator<Item = DrawnShape>) -> Result<()> {
        let drawing = Drawing { frame: frame.id(), shapes: shapes.into_iter().collect() };
        for shape in &drawing.shapes {
            finite("draw", extent(shape))?;
        }
        self.link.send_json(Kind::Drawing, &drawing);
        Ok(())
    }

    /// Écrit dans le journal de l'interface.
    pub fn log(&mut self, text: impl fmt::Display) -> Result<()> {
        let mut text = text.to_string();
        text.truncate(text.floor_char_boundary(Kind::Log.max_len()));
        self.link.send(Kind::Log, text.as_bytes());
        Ok(())
    }

    /// Change ce que le programme regarde.
    pub fn sees(&mut self, vision: Vision) -> Result<()> {
        self.hello.vision = vision;
        self.link.send_json(Kind::Vision, &vision);
        Ok(())
    }

    /// Ce que le programme a le droit de faire et de savoir.
    pub fn rules(&self) -> Rules {
        self.rules
    }

    /// La valeur en vigueur d'un interrupteur.
    ///
    /// # Panics
    /// Comme [`slider`](Self::slider) et [`choice`](Self::choice), si le programme n'a pas déclaré ce paramètre.
    pub fn toggle(&self, id: &str) -> bool {
        match self.values.get(id) {
            Some(ParamValue::Toggle(on)) => *on,
            _ => undeclared("interrupteur", id),
        }
    }

    /// La valeur en vigueur d'un curseur.
    pub fn slider(&self, id: &str) -> f64 {
        match self.values.get(id) {
            Some(ParamValue::Number(number)) => *number,
            _ => undeclared("curseur", id),
        }
    }

    /// L'option en vigueur d'un choix.
    pub fn choice(&self, id: &str) -> &str {
        match self.values.get(id) {
            Some(ParamValue::Choice(value)) => value,
            _ => undeclared("choix", id),
        }
    }

    fn command(&mut self, command: BotCommand) -> Result<()> {
        let mut message = [0; 8 + wire::COMMAND_SIZE];
        if let Some(thinking) = &mut self.thinking {
            thinking.decided.get_or_insert_with(|| thinking.since.elapsed());
            message[..8].copy_from_slice(&thinking.frame.to_le_bytes());
        }
        message[8..].copy_from_slice(&wire::command_to_bytes(command));
        self.link.send(Kind::Commands, &message);
        Ok(())
    }
}

fn undeclared(kind: &str, id: &str) -> ! {
    panic!("ce programme n'a pas déclaré de {kind} « {id} »")
}

fn finite<const N: usize>(what: &'static str, values: [f32; N]) -> Result<()> {
    values.iter().all(|value| value.is_finite()).then_some(()).ok_or(Error::NotANumber(what))
}

/// Les nombres d'une forme.
fn extent(shape: &DrawnShape) -> [f32; 4] {
    match *shape {
        DrawnShape::Box { x, y, width, height, .. } => [x, y, width, height],
        DrawnShape::Point { x, y, .. } => [x, y, 0.0, 0.0],
        DrawnShape::Line { from: [x0, y0], to: [x1, y1], .. } => [x0, y0, x1, y1],
    }
}

fn size(header: &FrameHeader) -> usize {
    3 * usize::from(header.width) * usize::from(header.height)
}

/// La connexion au jeu, et le fil qui en reçoit tout.
struct Link {
    output: Arc<Mutex<TcpStream>>,
    news: Arc<(Mutex<News>, Condvar)>,
    buffers: Buffers,
    reader: Option<JoinHandle<()>>,
}

/// Ce qui est arrivé et que le programme n'a pas encore pris.
#[derive(Default)]
struct News {
    image: Option<Arrival>,
    params: Option<BTreeMap<String, ParamValue>>,
    rules: Option<Rules>,
    /// La connexion est finie, et c'est tout ce qu'il y aura.
    end: Option<Goodbye>,
}

/// Une image telle qu'elle est arrivée, peut-être encore compressée.
struct Arrival {
    header: FrameHeader,
    truth: Option<Truth>,
    body: Buffer,
    at: Instant,
}

impl Link {
    /// Se connecte, en essayant jusqu'à ce que le jeu soit là.
    fn open(hello: &Hello, address: &str) -> Result<(Self, Welcome)> {
        let mut told = false;
        loop {
            match Self::try_open(hello, address) {
                Ok(Ok((link, welcome))) => {
                    eprintln!("Connecté au jeu ({address}, version {}).", welcome.game_version);
                    return Ok((link, welcome));
                }
                Ok(Err(Goodbye::Refused { reason })) => return Err(Error::Refused(reason)),
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    return Err(Error::NotTheGame(address.into()));
                }
                Ok(Err(Goodbye::Closing | Goodbye::Stop)) | Err(_) => {}
            }
            if !told {
                eprintln!("J'attends le jeu ({address})…");
                told = true;
            }
            thread::sleep(RETRY_PERIOD);
        }
    }

    fn try_open(hello: &Hello, address: &str) -> io::Result<std::result::Result<(Self, Welcome), Goodbye>> {
        let (stream, answer) = greet(hello, address)?;
        match answer {
            Ok(welcome) => Ok(Ok((Self::new(stream)?, welcome))),
            Err(goodbye) => Ok(Err(goodbye)),
        }
    }

    fn new(stream: TcpStream) -> io::Result<Self> {
        let output = Arc::new(Mutex::new(stream.try_clone()?));
        let news = Arc::<(Mutex<News>, Condvar)>::default();
        let buffers = Buffers::default();
        let reader = {
            let (output, news, buffers) = (Arc::clone(&output), Arc::clone(&news), buffers.clone());
            thread::Builder::new().name("pont-lecture".into()).spawn(move || {
                let end = receive(&stream, &output, &news, &buffers).unwrap_or(Goodbye::Closing);
                lock(&news.0).end = Some(end);
                news.1.notify_all();
            })?
        };
        Ok(Self { output, news, buffers, reader: Some(reader) })
    }

    /// Attend du nouveau. Une image prime : si la connexion est finie, elle le sera encore au prochain appel.
    fn wait(&self) -> News {
        let (news, arrived) = &*self.news;
        let mut news = arrived
            .wait_while(lock(news), |news| news.image.is_none() && news.end.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        News { image: news.image.take(), params: news.params.take(), rules: news.rules.take(), end: news.end.clone() }
    }

    /// Une écriture qui échoue veut dire que le jeu n'est plus là : la lecture le dira.
    fn send(&self, kind: Kind, body: &[u8]) {
        let _ = wire::write_message(&mut *lock(&self.output), kind, body);
    }

    fn send_json(&self, kind: Kind, body: &impl serde::Serialize) {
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

/// Dit bonjour au jeu et attend sa réponse.
fn greet(hello: &Hello, address: &str) -> io::Result<(TcpStream, std::result::Result<Welcome, Goodbye>)> {
    let mut found = Err(io::ErrorKind::NotFound.into());
    for address in address.to_socket_addrs()? {
        found = TcpStream::connect_timeout(&address, CONNECT_TIME);
        if found.is_ok() {
            break;
        }
    }
    let mut stream = found?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(SILENCE))?;
    wire::write_json(&mut stream, Kind::Hello, hello)?;
    let mut body = Vec::new();
    let answer = match wire::read_message(&mut stream, &mut body)? {
        Kind::Welcome => Ok(wire::from_json(&body)?),
        Kind::Goodbye => Err(wire::from_json(&body)?),
        kind => return Err(wire::invalid(format!("message {kind:?} au lieu d'une réponse"))),
    };
    Ok((stream, answer))
}

/// Reçoit tout ce que dit le jeu, jusqu'à ce qu'il coupe.
fn receive(
    stream: &TcpStream,
    output: &Mutex<TcpStream>,
    (news, arrived): &(Mutex<News>, Condvar),
    buffers: &Buffers,
) -> io::Result<Goodbye> {
    let mut input = BufReader::with_capacity(16 << 10, stream);
    let mut body = Vec::new();
    loop {
        let (kind, length) = wire::read_header(&mut input)?;
        if kind == Kind::Frame {
            let arrival = read_frame(&mut input, length, buffers)?;
            let id = arrival.header.id;
            let skipped = lock(news).image.replace(arrival);
            arrived.notify_all();
            drop(skipped);
            wire::write_message(&mut *lock(output), Kind::Received, &id.to_le_bytes())?;
            continue;
        }
        body.resize(length, 0);
        input.read_exact(&mut body)?;
        match kind {
            Kind::Params => lock(news).params = Some(wire::from_json(&body)?),
            Kind::Rules => lock(news).rules = Some(wire::from_json(&body)?),
            Kind::Alive => wire::write_message(&mut *lock(output), Kind::Alive, &[])?,
            Kind::Goodbye => return wire::from_json(&body),
            _ => return Err(wire::invalid(format!("le jeu n'envoie pas de message {kind:?}"))),
        }
    }
}

fn read_frame(input: &mut impl Read, length: usize, buffers: &Buffers) -> io::Result<Arrival> {
    let mut header = [0; FrameHeader::SIZE];
    input.read_exact(&mut header)?;
    let header = FrameHeader::from_bytes(&header)?;
    let (truth_len, pixels_len) = (header.truth_len as usize, header.pixels_len as usize);
    let raw_size_is_right = header.pixels != PixelFormat::Rgb8 || pixels_len == size(&header);
    if FrameHeader::SIZE + truth_len + pixels_len != length || !raw_size_is_right {
        return Err(wire::invalid("une image n'a pas la longueur qu'elle annonce".into()));
    }
    let mut truth = vec![0; truth_len];
    input.read_exact(&mut truth)?;
    let truth = if truth.is_empty() { None } else { Some(wire::from_json(&truth)?) };
    let mut body = buffers.take(pixels_len);
    input.read_exact(&mut body)?;
    Ok(Arrival { header, truth, body, at: Instant::now() })
}
