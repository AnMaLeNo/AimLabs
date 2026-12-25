//! Un navigateur réduit à ce qu'il envoie : chaque en-tête se choisit, y compris ceux qu'une page ne peut pas falsifier.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use aimlabs_core::control::GameSnapshot;
use aimlabs_core::run::RunSummary;
use aimlabs_lab::api::{BotProgram, BotProgramState, DetectorOverview, LiveMessage, LogLine, LogSource};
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
        let socket = self.socket("/api/live").unwrap();
        let (programs, journal, saved) = Default::default();
        let mut page = Page { socket, game: None, programs, journal, detector: DetectorOverview::default(), saved };
        for _ in 0..4 {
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
        loop {
            match self.0.read() {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Message::Close(_)) => return None,
                Ok(_) => {}
                // Fermée avec une réponse à un « ping » encore en route : l'au revoir a pu se perdre.
                Err(tungstenite::Error::Io(error)) if error.kind() == ErrorKind::ConnectionReset => return None,
                Err(tungstenite::Error::Protocol(ProtocolError::ResetWithoutClosingHandshake)) => return None,
                Err(error) => panic!("{error}"),
            }
        }
    }

    /// Le message suivant de `/api/vision`.
    pub fn image(&mut self) -> Vec<u8> {
        loop {
            if let Message::Binary(image) = self.0.read().unwrap() {
                return image.into();
            }
        }
    }
}

/// Une page ouverte sur le direct : elle retient ce qu'elle apprend, message après message.
pub struct Page {
    socket: Socket,
    pub game: Option<GameSnapshot>,
    pub programs: Vec<BotProgram>,
    pub journal: Vec<LogLine>,
    pub detector: DetectorOverview,
    pub saved: Vec<RunSummary>,
}

impl Page {
    /// Reçoit un message. `false` : le labo a fermé.
    pub fn listen(&mut self) -> bool {
        match self.socket.next() {
            Some(LiveMessage::Game { snapshot }) => self.game = snapshot,
            Some(LiveMessage::Bots { programs }) => self.programs = programs,
            Some(LiveMessage::BotLog { reset, lines }) => {
                if reset {
                    self.journal.clear();
                }
                self.journal.extend(lines);
            }
            Some(LiveMessage::RunSaved { run }) => self.saved.push(run),
            Some(LiveMessage::Detector { overview }) => self.detector = overview,
            None => return false,
        }
        true
    }

    /// Écoute jusqu'à ce que la page montre ce qu'on attend. Un état qui ne fait que passer se voit aussi.
    #[track_caller]
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !ready(self) {
            assert!(self.listen(), "le labo a fermé avant : {what}");
            assert!(Instant::now() < deadline, "toujours pas : {what}\n{}\n{:?}", self.text(), self.programs);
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
        self.journal.iter().map(|line| format!("{}\n", line.text)).collect()
    }
}
