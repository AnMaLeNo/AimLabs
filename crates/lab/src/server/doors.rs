//! Par où l'on entre : une porte locale, toujours ouverte, et une par adresse de cette machine sur le réseau quand le
//! réglage le permet. Une porte qui se ferme fait sortir tous ceux qui sont entrés par elle.

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use axum::serve::ListenerExt;
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::watch;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::timeout;

use super::code::Code;
use super::guard::Reach;
use super::routes;
use crate::lab::Shared;
use crate::viewer::Leash;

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

/// L'accès par le réseau, tel qu'il est en ce moment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Network {
    /// Le réglage que cet état applique.
    pub allowed: bool,
    /// Ce qu'il faut ouvrir depuis une autre machine, code compris.
    pub urls: Vec<String>,
}

/// La porte de cette machine. Si le port demandé est pris, elle en a un autre.
pub fn open_local(lab: &Arc<Shared>, port: u16) -> io::Result<Door> {
    Door::open(lab, Reach::Local, Ipv4Addr::LOCALHOST.into(), port)
}

impl Door {
    fn open(lab: &Arc<Shared>, reach: Reach, address: IpAddr, port: u16) -> io::Result<Self> {
        let listener = match listen(SocketAddr::new(address, port)) {
            // Pris par un autre programme, ou réservé par Windows.
            Err(error) if matches!(error.kind(), io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied) => {
                listen(SocketAddr::new(address, 0))
            }
            listener => listener,
        }?;
        let port = listener.local_addr()?.port();
        let (holder, mut leash) = Leash::new();
        let router = routes::router(lab.clone(), reach, leash.clone());
        // Un petit message part tout de suite, sans attendre d'en avoir d'autres à joindre.
        let listener = listener.tap_io(|stream| _ = stream.set_nodelay(true));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).with_graceful_shutdown(async move { leash.released().await }).await;
        });
        Ok(Self { port, holder, server })
    }

    /// Ferme, et laisse partir les réponses déjà commencées.
    pub async fn close(self) {
        drop(self.holder);
        let _ = timeout(Duration::from_secs(1), self.server).await;
    }
}

fn listen(address: SocketAddr) -> io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    // Sous Unix, pour reprendre un port que des connexions finies occupent encore. Sous Windows, cette option laisserait
    // deux programmes écouter au même endroit.
    #[cfg(unix)]
    socket.set_reuseaddr(true)?;
    // Les connexions acceptées en héritent.
    socket.set_send_buffer_size(SEND_BUFFER)?;
    socket.bind(address)?;
    socket.listen(128)
}

/// Ouvre les portes du réseau quand le réglage le permet, les ferme quand il ne le permet plus.
pub async fn follow_network(lab: Arc<Shared>, port: u16) {
    let mut settings = lab.settings.subscribe();
    let mut wait_until = async |allowed| {
        let changed = settings.wait_for(|settings| settings.network.remote_lab == allowed).await;
        changed.expect("le labo garde ses réglages tant que cette tâche existe");
    };
    loop {
        lab.network.send_replace(Network::default());
        wait_until(true).await;
        let disk = lab.disk.clone();
        match spawn_blocking(move || Code::open(&disk)).await.unwrap_or_else(|error| Err(error.into())) {
            Ok(code) => tokio::select! {
                () = keep_open(&lab, port, &code) => {}
                () = wait_until(false) => {}
            },
            Err(error) => {
                let why =
                    format!("L'interface reste fermée au réseau : son code n'a pas pu être enregistré ({error}).");
                lab.journal.notice(&why);
                lab.network.send_replace(Network { allowed: true, urls: Vec::new() });
                wait_until(false).await;
            }
        }
    }
}

/// Tient une porte ouverte sur chaque adresse du moment. Abandonner cette tâche les ferme toutes.
async fn keep_open(lab: &Arc<Shared>, port: u16, code: &Code) {
    let mut doors: BTreeMap<IpAddr, Door> = BTreeMap::new();
    loop {
        let addresses = spawn_blocking(network_addresses).await.unwrap_or_default();
        doors.retain(|address, _| addresses.contains(address));
        for address in &addresses {
            if !doors.contains_key(address) {
                match Door::open(lab, Reach::Network(code.clone()), *address, port) {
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
        lab.network.send_replace(Network { allowed: true, urls: addresses.iter().filter_map(url).collect() });
        tokio::time::sleep(ADDRESSES_PACE).await;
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
        .filter(|interface| Some(interface.ip()) == way_out || !is_bridge(&interface.name))
        .map(|interface| interface.ip())
        .collect();
    found.sort_by_key(|address| Some(*address) != way_out);
    found
}

/// Un pont interne à la machine, comme ceux de Docker ou d'Incus : seuls ses conteneurs y sont.
fn is_bridge(interface: &str) -> bool {
    cfg!(target_os = "linux") && std::path::Path::new("/sys/class/net").join(interface).join("bridge").exists()
}
