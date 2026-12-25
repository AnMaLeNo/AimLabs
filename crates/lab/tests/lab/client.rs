//! Un navigateur réduit à ce qu'il envoie : chaque en-tête se choisit, y compris ceux qu'une page ne peut pas falsifier.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use aimlabs_core::behavior::SessionSummary;
use aimlabs_core::control::GameSnapshot;
use aimlabs_core::run::RunSummary;
use aimlabs_lab::Lab;
use aimlabs_lab::api::{BotProgram, BotProgramState, DetectorOverview, LabInfo, LiveMessage, LogLine, LogSource};
use serde::Serialize;
use serde::de::DeserializeOwned;
use socket2::{Domain, Type};
use tungstenite::error::ProtocolError;
use tungstenite::handshake::client::generate_key;
use tungstenite::http::Request;
use tungstenite::{Message, WebSocket};

/// Assez long pour une machine chargée, assez court pour qu'un essai raté le dise.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Client {
    pub address: SocketAddr,
    /// `Host`, `Origin`, `Cookie`…
    pub headers: Vec<(&'static str, String)>,
    receive_buffer: Option<usize>,
}

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Client {
    /// Comme une page ouverte sur `http://127.0.0.1:port`.
    pub fn local(port: u16) -> Self {
        Self::at(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
    }

    pub fn at(address: SocketAddr) -> Self {
        let headers = vec![("Host", address.to_string()), ("Origin", format!("http://{address}"))];
        Self { address, headers, receive_buffer: None }
    }

    /// Le même, avec cet en-tête-là à la place du sien. `None` : sans lui.
    pub fn having(&self, name: &'static str, value: Option<&str>) -> Self {
        let mut client = self.clone();
        client.headers.retain(|(known, _)| *known != name);
        client.headers.extend(value.map(|value| (name, value.to_owned())));
        client
    }

    pub fn get(&self, path: &str) -> Answer {
        self.call("GET", path, None)
    }

    pub fn delete(&self, path: &str) -> Answer {
        self.call("DELETE", path, None)
    }

    pub fn post(&self, path: &str) -> Answer {
        self.call("POST", path, None)
    }

    pub fn send(&self, method: &str, path: &str, body: &impl Serialize) -> Answer {
        self.call(method, path, Some(("application/json", &serde_json::to_string(body).unwrap())))
    }

    /// `body` : son type et son contenu.
    pub fn call(&self, method: &str, path: &str, body: Option<(&str, &str)>) -> Answer {
        let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for (name, value) in &self.headers {
            request += &format!("{name}: {value}\r\n");
        }
        if let Some((kind, body)) = body {
            request += &format!("Content-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        } else {
            request += "\r\n";
        }
        let mut stream = self.connect();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        Answer::read(&answer)
    }

    /// Ouvre un WebSocket, ou rend la réponse HTTP qui le refuse.
    pub fn socket(&self, path: &str) -> Result<Socket, Answer> {
        let mut request = Request::builder()
            .uri(format!("ws://{}{path}", self.address))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", generate_key());
        for (name, value) in &self.headers {
            request = request.header(*name, value);
        }
        match tungstenite::client(request.body(()).unwrap(), self.connect()) {
            Ok((socket, _)) => Ok(Socket(socket)),
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))) => Err(Answer {
                status: response.status().as_u16(),
                headers: Vec::new(),
                body: response.into_body().unwrap_or_default(),
            }),
            Err(error) => panic!("{error}"),
        }
    }

    /// Ouvre le direct, et y lit tout ce qu'une page apprend en s'ouvrant.
    pub fn page(&self) -> Page {
        let mut socket = self.socket("/api/live").unwrap();
        let Some(LiveMessage::Lab { info: lab }) = socket.next() else { panic!("le labo se présente d'abord") };
        let (game, programs, journal, detector, training, saved, sessions, notices) = Default::default();
        let mut page = Page { socket, lab, game, programs, journal, detector, training, saved, sessions, notices };
        for _ in 0..5 {
            assert!(page.listen());
        }
        page
    }

    fn connect(&self) -> TcpStream {
        let socket = socket2::Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        if let Some(bytes) = self.receive_buffer {
            // Avant de se connecter : ensuite, la place promise au labo ne se reprend plus.
            socket.set_recv_buffer_size(bytes).unwrap();
        }
        socket.set_read_timeout(Some(PATIENCE)).unwrap();
        socket.connect(&self.address.into()).unwrap();
        socket.into()
    }

    /// Le même, avec si peu de place pour recevoir que ce qu'il ne lit pas attend chez le labo.
    pub fn cramped(&self) -> Self {
        Self { receive_buffer: Some(4 << 10), ..self.clone() }
    }
}

impl Answer {
    fn read(bytes: &[u8]) -> Self {
        let end = bytes.windows(4).position(|window| window == b"\r\n\r\n").expect("une réponse HTTP");
        let head = std::str::from_utf8(&bytes[..end]).unwrap();
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines.map(|line| line.split_once(": ").unwrap());
        let headers = headers.map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned())).collect();
        Self { status, headers, body: bytes[end + 4..].to_vec() }
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str()).unwrap_or_default()
    }

    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).unwrap()
    }

    pub fn json<T: DeserializeOwned>(&self) -> T {
        assert_eq!(self.status, 200, "{}", self.text());
        serde_json::from_slice(&self.body).unwrap()
    }

    /// Un refus tel que l'interface l'attend : ce code-là, et une phrase à montrer.
    #[track_caller]
    pub fn refusal(&self, status: u16) -> String {
        assert_eq!(self.status, status, "{}", self.text());
        let refusal: aimlabs_lab::api::Refusal = serde_json::from_slice(&self.body).expect("un refus en JSON");
        assert!(!refusal.message.is_empty());
        refusal.message
    }

    /// Fait, sans rien à répondre.
    #[track_caller]
    pub fn done(&self) {
        assert_eq!((self.status, self.text().as_str()), (204, ""));
    }
}

pub struct Socket(WebSocket<TcpStream>);

impl Socket {
    /// Le message suivant de `/api/live`. `None` : le labo a fermé.
    pub fn next(&mut self) -> Option<LiveMessage> {
        match self.read(Instant::now() + PATIENCE).expect("le labo n'a rien dit") {
            Message::Text(text) => Some(serde_json::from_str(&text).unwrap()),
            Message::Close(_) => None,
            other => panic!("{other:?}"),
        }
    }

    /// Le message suivant de `/api/vision`.
    pub fn image(&mut self) -> Vec<u8> {
        match self.read(Instant::now() + PATIENCE).expect("le labo n'a rien montré") {
            Message::Binary(image) => image.into(),
            other => panic!("{other:?}"),
        }
    }

    /// Un message du labo, ou sa fermeture. `None` : il n'a rien dit avant l'échéance. Ses « ping » ne comptent pas,
    /// alors qu'ils font patienter le socket.
    fn read(&mut self, deadline: Instant) -> Option<Message> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            // macOS refuse de régler une connexion que les deux côtés ont fermée. Il n'y a alors plus rien à attendre : lire
            // rend tout de suite ce qu'il en reste, puis sa fin.
            match self.0.get_ref().set_read_timeout(Some(left)) {
                Err(error) if error.kind() != ErrorKind::InvalidInput => panic!("{error}"),
                _ => {}
            }
            match self.0.read() {
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Ok(message) => return Some(message),
                Err(tungstenite::Error::Io(error)) => match error.kind() {
                    ErrorKind::WouldBlock | ErrorKind::TimedOut => return None,
                    // Linux interrompt une lecture minutée quand le processus est mis en pause puis relancé.
                    ErrorKind::Interrupted => {}
                    // Fermée avec une réponse à un « ping » encore en route : l'au revoir a pu se perdre.
                    ErrorKind::ConnectionReset | ErrorKind::BrokenPipe => return Some(Message::Close(None)),
                    _ => panic!("{error}"),
                },
                Err(tungstenite::Error::Protocol(ProtocolError::ResetWithoutClosingHandshake)) => {
                    return Some(Message::Close(None));
                }
                Err(error) => panic!("{error}"),
            }
        }
    }
}

/// Une page ouverte sur le direct : elle retient ce qu'elle apprend, message après message.
pub struct Page {
    socket: Socket,
    pub lab: LabInfo,
    pub game: Option<GameSnapshot>,
    pub programs: Vec<BotProgram>,
    pub journal: Vec<LogLine>,
    pub detector: DetectorOverview,
    /// Le journal de l'entraînement.
    pub training: Vec<LogLine>,
    pub saved: Vec<RunSummary>,
    /// Chaque annonce d'une partie, dans l'ordre.
    pub sessions: Vec<SessionSummary>,
    pub notices: Vec<String>,
}

impl Page {
    /// Reçoit un message. `false` : le labo a fermé.
    pub fn listen(&mut self) -> bool {
        self.socket.next().map(|message| self.learn(message)).is_some()
    }

    fn learn(&mut self, message: LiveMessage) {
        match message {
            LiveMessage::Lab { info } => self.lab = info,
            LiveMessage::Game { snapshot } => self.game = snapshot,
            LiveMessage::Bots { programs } => self.programs = programs,
            LiveMessage::BotLog { reset, lines } => follow(&mut self.journal, reset, lines),
            LiveMessage::Detector { overview } => self.detector = overview,
            LiveMessage::TrainingLog { reset, lines } => follow(&mut self.training, reset, lines),
            LiveMessage::RunSaved { run } => self.saved.push(run),
            LiveMessage::SessionSaved { session } => self.sessions.push(session),
            LiveMessage::Notice { text } => self.notices.push(text),
        }
    }

    /// Écoute jusqu'à ce que la page montre ce qu'on attend. Un état qui ne fait que passer se voit aussi.
    #[track_caller]
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !ready(self) {
            match self.socket.read(deadline) {
                Some(Message::Text(text)) => self.learn(serde_json::from_str(&text).unwrap()),
                Some(_) => panic!("le labo a fermé avant : {what}"),
                None => panic!("toujours pas : {what}\n{}", self.shown()),
            }
            assert!(Instant::now() < deadline, "toujours pas : {what}\n{}", self.shown());
        }
    }

    /// De quoi comprendre un essai raté.
    fn shown(&self) -> String {
        let Self { programs, training, notices, detector, .. } = self;
        format!("{}\n{programs:?}\n{training:?}\n{:?}\n{notices:?}", self.text(), detector.training)
    }

    /// Attend l'avis qui contient ces mots, et le rend.
    #[track_caller]
    pub fn told(&mut self, words: &str) -> String {
        self.until(words, |page| page.notices.iter().any(|notice| notice.contains(words)));
        self.notices.iter().find(|notice| notice.contains(words)).unwrap().clone()
    }

    /// Laisse arriver tout ce que le labo avait déjà à dire : deux lignes de journal, qui ne partent jamais ensemble.
    #[track_caller]
    pub fn settle(&mut self, lab: &Lab) {
        for _ in 0..2 {
            let line = format!("(ligne {})", generate_key());
            lab.log(&*line);
            self.until(&line, |page| page.has_line(LogSource::Output, &line));
        }
    }

    /// Écoute jusqu'à ce que le labo ferme.
    #[track_caller]
    pub fn sent_out(&mut self) {
        let deadline = Instant::now() + PATIENCE;
        while self.listen() {
            assert!(Instant::now() < deadline, "le labo n'a toujours pas fermé");
        }
    }

    pub fn state(&self, id: &str) -> Option<&BotProgramState> {
        self.programs.iter().find(|program| program.id == id).map(|program| &program.state)
    }

    pub fn has_line(&self, from: LogSource, text: &str) -> bool {
        self.journal.iter().any(|line| line.from == from && line.text == text)
    }

    /// Le journal, tel qu'il se lit.
    pub fn text(&self) -> String {
        read(&self.journal)
    }
}

pub fn read(journal: &[LogLine]) -> String {
    journal.iter().map(|line| format!("{}\n", line.text)).collect()
}

fn follow(journal: &mut Vec<LogLine>, reset: bool, lines: Vec<LogLine>) {
    if reset {
        journal.clear();
    }
    journal.extend(lines);
}
