//! L'accueil : qui frappe, qui entre.

use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::client::{self, Client};
use super::{Shared, State};
use crate::buffers::lock;
use crate::wire::{self, ALIVE_PERIOD, Goodbye, Hello, Kind, PROTOCOL, SILENCE, Welcome};

/// Le temps qu'a un visiteur pour se présenter.
const HELLO_TIME: Duration = Duration::from_secs(2);
/// Visiteurs reçus à la fois, au plus : le suivant trouve porte close.
const VISITORS: usize = 8;
/// Le rythme auquel l'accueil regarde si quelqu'un est là.
const LOOK_PERIOD: Duration = Duration::from_millis(20);
/// Un programme connecté se manifeste au moins toutes les [`ALIVE_PERIOD`]. S'il se tait plus longtemps alors qu'un autre
/// attend, sa machine a sans doute disparu : il perd sa place.
const PLACE_KEPT: Duration = Duration::from_millis(ALIVE_PERIOD.as_millis() as u64 * 2);

pub(super) struct Door {
    listener: Option<TcpListener>,
    address: SocketAddr,
}

impl Door {
    pub fn open(port: u16, remote: bool) -> io::Result<Self> {
        let listener = listen(port, remote)?;
        Ok(Self { address: listener.local_addr()?, listener: Some(listener) })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn close(&mut self) {
        self.listener = None;
    }

    pub fn set_remote(&mut self, allowed: bool) -> io::Result<()> {
        if self.listener.is_none() || allowed != self.allows_remote() {
            // Le port doit être rendu avant d'être repris sur d'autres adresses.
            self.close();
            *self = Self::open(self.address.port(), allowed)?;
        }
        Ok(())
    }

    fn allows_remote(&self) -> bool {
        self.address.ip().is_unspecified()
    }

    fn visitor(&self) -> Option<TcpStream> {
        self.listener.as_ref()?.accept().ok().map(|(stream, _)| stream)
    }
}

fn listen(port: u16, remote: bool) -> io::Result<TcpListener> {
    let address = IpAddr::V4(if remote { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST });
    let listener = TcpListener::bind((address, port)).map_err(|error| {
        let reason = match error.kind() {
            io::ErrorKind::AddrInUse => "il est déjà pris, sans doute par un autre jeu ouvert : ferme-le".into(),
            _ => error.to_string(),
        };
        io::Error::new(
            error.kind(),
            format!("les programmes de visée ne peuvent pas se connecter au port {port} : {reason}"),
        )
    })?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub(super) fn remote_refused() -> Goodbye {
    Goodbye::Refused {
        reason: "il n'accepte pas les programmes d'une autre machine : c'est à permettre dans ses réglages".into(),
    }
}

/// Reçoit les visiteurs jusqu'à la fermeture du pont, chacun dans son fil : un qui se tait ne retient pas les autres.
pub(super) fn welcome_visitors(shared: &Arc<Shared>) {
    while !lock(&shared.state).closing {
        let Some(stream) = lock(&shared.door).visitor() else {
            thread::sleep(LOOK_PERIOD);
            continue;
        };
        if shared.visitors.fetch_add(1, Ordering::Relaxed) >= VISITORS {
            shared.visitors.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let host = Arc::clone(shared);
        let visit = thread::Builder::new().name("pont-lecture".into()).spawn(move || {
            let accepted = receive(&host, &stream);
            host.visitors.fetch_sub(1, Ordering::Relaxed);
            if let Ok(Some((serial, welcome))) = accepted {
                client::serve(&host, stream, serial, welcome);
            }
        });
        if visit.is_err() {
            shared.visitors.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Écoute un visiteur se présenter. S'il est accepté, la place est à lui : le numéro de sa connexion, et la réponse à lui
/// faire.
fn receive(shared: &Shared, stream: &TcpStream) -> io::Result<Option<(u64, Welcome)>> {
    // Sur macOS, une connexion hérite de la porte ce réglage-là.
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(SILENCE))?;
    let refusal = match hello(stream)? {
        Ok(hello) => match take_place(shared, stream, hello)? {
            Ok(place) => return Ok(Some(place)),
            Err(goodbye) => goodbye,
        },
        Err(reason) => Goodbye::Refused { reason },
    };
    wire::write_json(&mut &*stream, Kind::Goodbye, &refusal)?;
    stream.shutdown(Shutdown::Write)?;
    client::linger(stream);
    Ok(None)
}

/// Le bonjour du visiteur, ou ce qui le rend irrecevable. `Err` : ce n'est pas un programme de visée, on ne répond pas.
fn hello(stream: &TcpStream) -> io::Result<Result<Hello, String>> {
    #[derive(Deserialize)]
    struct Spoken {
        protocol: u32,
    }

    let mut input = Hurried { stream, until: Instant::now() + HELLO_TIME };
    let mut body = Vec::new();
    if wire::read_message(&mut input, &mut body)? != Kind::Hello {
        return Ok(Err("il doit commencer par dire bonjour (message `Hello`)".into()));
    }
    // La version d'abord : le reste du bonjour a pu changer de forme avec elle.
    let hello = wire::from_json::<Spoken>(&body).and_then(|Spoken { protocol }| {
        if protocol == PROTOCOL {
            return wire::from_json::<Hello>(&body);
        }
        let version = env!("CARGO_PKG_VERSION");
        Err(wire::invalid(format!(
            "il parle la version {protocol} du pont et le jeu la version {PROTOCOL} : recompile-le avec AimLabs {version}"
        )))
    });
    Ok(hello.map_err(|error| error.to_string()).and_then(|hello| hello.check().map(|()| hello)))
}

/// Donne au visiteur la place du programme connecté, si elle est libre ou si celui qui l'occupe ne répond plus.
fn take_place(shared: &Shared, stream: &TcpStream, hello: Hello) -> io::Result<Result<(u64, Welcome), Goodbye>> {
    let remote = is_remote(stream)?;
    let arrived = Instant::now();
    loop {
        let mut state = lock(&shared.state);
        if state.closing {
            return Ok(Err(Goodbye::Closing));
        }
        if remote && !state.remote_allowed {
            return Ok(Err(remote_refused()));
        }
        match &state.client {
            Some(current) if current.heard_at > arrived => {
                let Hello { name, host, .. } = &current.hello;
                let reason =
                    format!("« {name} » (sur {host}) est déjà connecté, et il n'y a qu'une place : arrête-le d'abord");
                return Ok(Err(Goodbye::Refused { reason }));
            }
            Some(_) if arrived.elapsed() < PLACE_KEPT => {}
            _ => return enter(&mut state, stream, hello, remote).map(Ok),
        }
        drop(state);
        thread::sleep(LOOK_PERIOD);
    }
}

fn enter(state: &mut State, stream: &TcpStream, hello: Hello, remote: bool) -> io::Result<(u64, Welcome)> {
    let values = hello.values(state.params.get(&hello.name));
    let welcome = Welcome {
        protocol: PROTOCOL,
        game_version: env!("CARGO_PKG_VERSION").into(),
        rules: state.rules,
        params: values.clone(),
    };
    state.served += 1;
    let serial = state.served;
    if let Some(previous) = &state.client {
        // Celui qui se taisait : ses fils s'arrêtent en trouvant sa place prise.
        let _ = previous.stream.shutdown(Shutdown::Both);
    }
    state.commands.clear();
    state.client = Some(Client::new(serial, hello, values, remote, stream.try_clone()?));
    Ok((serial, welcome))
}

/// Le programme est sur une autre machine : ni par la boucle locale, ni par une adresse de celle-ci.
fn is_remote(stream: &TcpStream) -> io::Result<bool> {
    let (peer, here) = (stream.peer_addr()?.ip().to_canonical(), stream.local_addr()?.ip().to_canonical());
    Ok(!peer.is_loopback() && peer != here)
}

/// Lit jusqu'à un instant donné, même si les octets arrivent un par un.
struct Hurried<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Hurried<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        (&mut &*self.stream).read(buffer)
    }
}
