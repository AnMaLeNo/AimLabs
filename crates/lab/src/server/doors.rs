//! Par où l'on entre : une porte locale, toujours ouverte, et une par adresse de cette machine sur le réseau quand le
//! réglage le permet. Une porte qui se ferme fait sortir tous ceux qui sont entrés par elle.

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::{JoinHandle, JoinSet, spawn_blocking};
use tokio::time::{sleep, timeout};

use super::REQUEST_TIME;
use super::code::Code;
use super::guard::Reach;
use super::routes;
use crate::error::reason;
use crate::lab::Shared;
use crate::live::publish;
use crate::viewer::Leash;

/// Connexions ouvertes à la fois, au plus : par la porte de cette machine, et par toutes celles du réseau ensemble. Au-delà
/// on attend dehors. Chacune prend un descripteur au jeu, à qui macOS n'en donne que 256.
const SEATS: usize = 64;
/// Ce qui peut attendre dans le système avant de partir. Sans borne, un navigateur lent recevrait des états vieux de
/// plusieurs secondes : ils feraient la queue ici au lieu d'être sautés.
const SEND_BUFFER: u32 = 64 << 10;
/// Une adresse peut apparaître ou disparaître : un câble, un Wi-Fi, un VPN.
const ADDRESSES_PACE: Duration = Duration::from_secs(5);

/// Une adresse où le labo répond, tant que cette valeur existe.
pub struct Door {
    pub port: u16,
    holder: watch::Sender<()>,
    server: JoinHandle<()>,
}

/// La porte de cette machine. Si le port demandé est pris, elle en a un autre.
pub fn open_local(lab: &Arc<Shared>, port: u16) -> io::Result<Door> {
    let place = Ipv4Addr::LOCALHOST.into();
    let listener = listen(place, port).or_else(|error| elsewhere(place, error))?;
    Door::open(lab, Reach::Local, listener, Arc::new(Semaphore::new(SEATS)))
}

impl Door {
    fn open(lab: &Arc<Shared>, reach: Reach, listener: TcpListener, seats: Arc<Semaphore>) -> io::Result<Self> {
        let port = listener.local_addr()?.port();
        let (holder, leash) = Leash::new();
        let server = tokio::spawn(serve(listener, routes::router(lab.clone(), reach), leash, seats));
        Ok(Self { port, holder, server })
    }

    /// Ferme, et laisse partir les réponses déjà commencées.
    pub async fn close(self) {
        drop(self.holder);
        let _ = timeout(Duration::from_secs(1), self.server).await;
    }
}

fn listen(address: IpAddr, port: u16) -> io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    // Sous Unix, pour reprendre un port que des connexions finies occupent encore. Sous Windows, cette option laisserait
    // deux programmes écouter au même endroit.
    #[cfg(unix)]
    socket.set_reuseaddr(true)?;
    // Les connexions acceptées en héritent.
    socket.set_send_buffer_size(SEND_BUFFER)?;
    socket.bind(SocketAddr::new(address, port))?;
    socket.listen(128)
}

/// Un autre port, si celui qu'on voulait est pris par un autre programme, ou réservé par Windows.
fn elsewhere(address: IpAddr, error: io::Error) -> io::Result<TcpListener> {
    match error.kind() {
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied => listen(address, 0),
        _ => Err(error),
    }
}

/// Reprend un port qu'on vient peut-être de quitter. La porte d'avant met un instant à se fermer, et un bot en train d'être
/// lancé peut garder une copie de ce port jusqu'à ce qu'il démarre.
async fn listen_again(address: IpAddr, port: u16) -> io::Result<TcpListener> {
    for _ in 0..10 {
        match listen(address, port) {
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => sleep(Duration::from_millis(50)).await,
            listener => return listener.or_else(|error| elsewhere(address, error)),
        }
    }
    listen(address, 0)
}

/// Reçoit ceux qui se présentent à une porte, jusqu'à ce qu'on lâche sa laisse.
async fn serve(listener: TcpListener, router: Router, mut leash: Leash, seats: Arc<Semaphore>) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            () = leash.released() => break,
            // Rien ne sert de les garder une fois finies.
            Some(_) = connections.join_next() => {}
            // La place d'abord : ceux qui n'en ont pas attendent dans le système, sans rien prendre au jeu.
            Ok(seat) = seats.clone().acquire_owned() => {
                let stream = tokio::select! {
                    () = leash.released() => break,
                    stream = accept(&listener) => stream,
                };
                connections.spawn(attend(stream, router.clone(), leash.seated(seat)));
            }
        }
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

async fn accept(listener: &TcpListener) -> TcpStream {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                // Un petit message part tout de suite, sans attendre d'en avoir d'autres à joindre.
                let _ = stream.set_nodelay(true);
                return stream;
            }
            // Celui-là a renoncé, ou le jeu n'a plus de descripteurs : dans ce cas, réessayer aussitôt ne ferait que
            // tourner à vide.
            Err(error) => {
                tracing::debug!("connexion manquée : {error}");
                sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Répond à la demande d'une connexion, puis la ferme. Celle qui ne demande rien, ou traîne à le dire, est fermée aussi.
async fn attend(stream: TcpStream, router: Router, mut leash: Leash) {
    let service = TowerToHyperService::new(router.layer(Extension(leash.clone())));
    let mut http = http1::Builder::new();
    // Une connexion gardée pour la demande suivante finirait par se fermer au moment où celle-ci part : macOS la perd alors,
    // et dit à la page que le labo ne répond pas.
    http.keep_alive(false).timer(TokioTimer::new()).header_read_timeout(REQUEST_TIME);
    let mut connection = pin!(http.serve_connection(TokioIo::new(stream), service).with_upgrades());
    tokio::select! {
        _ = connection.as_mut() => {}
        () = leash.released() => {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }
}

/// Ouvre les portes du réseau quand le réglage le permet, les ferme quand il ne le permet plus.
pub async fn follow_network(lab: Arc<Shared>, port: u16) {
    let mut settings = lab.settings.subscribe();
    let mut wait_until = async |allowed| {
        let changed = settings.wait_for(|settings| settings.network.remote_lab == allowed).await;
        changed.expect("le labo garde ses réglages tant que cette tâche existe");
    };
    let mut allowed = false;
    loop {
        if !allowed {
            publish(&lab.remote_urls, Vec::new());
            wait_until(true).await;
        }
        allowed = match read_code(&lab).await {
            Ok(code) => tokio::select! {
                () = keep_open(&lab, port, &code) => true,
                () = wait_until(false) => false,
            },
            Err(error) => {
                lab.journal.notice(&format!(
                    "L'interface reste fermée au réseau : son code n'a pas pu être enregistré, {}.",
                    reason(&error)
                ));
                wait_until(false).await;
                false
            }
        }
    }
}

async fn read_code(lab: &Arc<Shared>) -> io::Result<Code> {
    let disk = lab.disk.clone();
    spawn_blocking(move || Code::open(&disk)).await.unwrap_or_else(|error| Err(error.into()))
}

/// Tient une porte ouverte sur chaque adresse du moment, jusqu'à ce que le code change. Abandonner cette tâche les ferme
/// toutes.
async fn keep_open(lab: &Arc<Shared>, port: u16, code: &Code) {
    let seats = Arc::new(Semaphore::new(SEATS));
    let mut doors: BTreeMap<IpAddr, Door> = BTreeMap::new();
    loop {
        let addresses = spawn_blocking(network_addresses).await.unwrap_or_default();
        doors.retain(|address, _| addresses.contains(address));
        for address in &addresses {
            if !doors.contains_key(address) {
                let listener = listen_again(*address, port).await;
                let reach = Reach::Network(code.clone());
                match listener.and_then(|listener| Door::open(lab, reach, listener, seats.clone())) {
                    Ok(door) => _ = doors.insert(*address, door),
                    // Une adresse à peine disparue, sans doute : on réessaiera.
                    Err(error) => tracing::debug!("pas d'écoute sur {address} : {error}"),
                }
            }
        }
        let url = |address| {
            let port = doors.get(address)?.port;
            Some(format!("http://{address}:{port}/?code={}", code.as_str()))
        };
        publish(&lab.remote_urls, addresses.iter().filter_map(url).collect());
        // Changé d'ici, ou par un autre labo ouvert sur le même dossier.
        let _ = timeout(ADDRESSES_PACE, lab.code_changed.notified()).await;
        if read_code(lab).await.is_ok_and(|current| current != *code) {
            return;
        }
    }
}

/// Les adresses où les autres machines du réseau trouvent celle-ci, la plus utile d'abord : celle par où elle sort. En
/// IPv4 seulement : tous les réseaux domestiques en ont, et une adresse IPv6 est souvent joignable d'internet entier.
pub fn network_addresses() -> Vec<IpAddr> {
    // « Connecter » un socket UDP n'envoie rien : le système dit seulement quelle adresse il prendrait.
    let way_out = UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    let way_out = way_out.ok().map(|address| address.ip());
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| interface.ip().is_ipv4() && !interface.is_loopback() && !interface.is_link_local())
        .filter(|interface| Some(interface.ip()) == way_out || !is_private(&interface.name))
        .map(|interface| interface.ip())
        .collect();
    found.sort_by_key(|address| Some(*address) != way_out);
    found
}

/// Un réseau que cette machine se fabrique, pour ses conteneurs, ses machines virtuelles ou les appareils à qui elle partage
/// sa connexion : le reste du monde n'y est pas.
fn is_private(interface: &str) -> bool {
    if cfg!(target_os = "macos") {
        // Les siens commencent à `bridge100` ; `bridge0` relie deux Mac par un câble Thunderbolt.
        interface.starts_with("bridge") && interface != "bridge0"
    } else if cfg!(windows) {
        // Hyper-V, donc aussi WSL.
        interface.starts_with("vEthernet")
    } else {
        Path::new("/sys/class/net").join(interface).join("bridge").exists()
    }
}
