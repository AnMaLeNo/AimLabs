//! Le guichet : le labo y dépose les demandes de l'interface et y lit l'état du jeu, de ses propres fils. La boucle du jeu
//! y passe entre deux images et n'y attend jamais.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aimlabs_bridge::{BotStatus, Seen, Server};
use aimlabs_core::control::{BotSnapshot, GameCommand, GameSnapshot};
use aimlabs_lab::{Bytes, Game, Reply, VisionFrame, network_addresses};

pub struct Desk {
    server: Arc<Server>,
    requests: Mutex<Vec<(GameCommand, Reply)>>,
    /// L'état du jeu, sans le programme de visée : on le demande au pont au moment de répondre.
    state: Mutex<Arc<Published>>,
}

/// Ce que la boucle du jeu montre d'elle-même.
#[derive(Debug, Clone)]
pub struct Published {
    pub snapshot: GameSnapshot,
    pub armed: bool,
    /// Commandes du programme que les règles ont refusées.
    pub refused: u32,
}

impl Desk {
    pub fn new(server: Arc<Server>, state: Published) -> Self {
        Self { server, requests: Mutex::default(), state: Mutex::new(Arc::new(state)) }
    }

    pub fn publish(&self, state: Published) {
        let state = Arc::new(state);
        // L'ancien état est rendu hors du verrou.
        let _previous = std::mem::replace(&mut *lock(&self.state), state);
    }

    pub fn take_requests(&self) -> Vec<(GameCommand, Reply)> {
        std::mem::take(&mut *lock(&self.requests))
    }
}

impl Game for Desk {
    fn request(&self, command: GameCommand, reply: Reply) {
        lock(&self.requests).push((command, reply));
    }

    fn snapshot(&self) -> Arc<GameSnapshot> {
        let state = lock(&self.state).clone();
        let bot = self.server.status().map(|status| describe(status, &state));
        let mut snapshot = GameSnapshot { bot, ..state.snapshot.clone() };
        if snapshot.settings.network.remote_bots {
            let port = self.server.address().port();
            snapshot.bot_addresses = network_addresses().iter().map(|address| format!("{address}:{port}")).collect();
        }
        Arc::new(snapshot)
    }

    fn vision(&self) -> Option<VisionFrame> {
        let seen = self.server.seen()?;
        let picture = seen.picture();
        Some(VisionFrame {
            id: picture.id,
            width: picture.image.width,
            height: picture.image.height,
            armed: picture.armed,
            shapes: seen.shapes.clone(),
            pixels: Bytes::from_owner(Pixels(seen)),
        })
    }

    fn bot_address(&self) -> String {
        format!("127.0.0.1:{}", self.server.address().port())
    }
}

/// Les pixels d'une image du pont, prêtés au labo sans les copier.
struct Pixels(Seen);

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        self.0.pixels()
    }
}

fn describe(status: BotStatus, state: &Published) -> BotSnapshot {
    let [region, image] = status.view.map_or([[0; 2]; 2], |view| [view.region, [view.image.width, view.image.height]]);
    BotSnapshot {
        name: status.name,
        version: status.version,
        host: status.host,
        remote: status.remote,
        armed: state.armed,
        region,
        image,
        params: status.params,
        values: status.values,
        frames_per_second: status.frames_per_second,
        latency: status.latency,
        commands: status.commands,
        refused: state.refused,
    }
}

/// Un verrou dont le porteur a paniqué garde des données lisibles.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
