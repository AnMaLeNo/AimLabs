//! Le lien avec le jeu. Rien de ce que fait le labo ne doit pouvoir ralentir la boucle du jeu.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use aimlabs_core::bot::DrawnShape;
use aimlabs_core::control::{GameCommand, GameSnapshot};
use axum::body::Bytes;
use axum::extract::ws::Utf8Bytes;
use axum::http::StatusCode;
use tokio::sync::{oneshot, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use crate::api::LiveMessage;
use crate::error::ApiError;
use crate::lock;

/// Le jeu, tel que le labo le voit.
///
/// Le labo appelle ces fonctions depuis ses propres fils, jamais depuis la boucle du jeu, et seulement quand quelqu'un
/// regarde l'interface. Elles rendent la main tout de suite : elles déposent une demande dans une file, ou rendent un
/// état que la boucle du jeu a préparé. Si un verrou protège cet état, il n'est tenu que le temps d'échanger un `Arc`.
pub trait Game: Send + Sync + 'static {
    /// Transmet une demande au jeu. Sa réponse viendra par `reply`, souvent à l'image suivante.
    fn request(&self, command: GameCommand, reply: Reply);

    /// L'état du jeu. Appelée dix fois par seconde au plus.
    fn snapshot(&self) -> Arc<GameSnapshot>;

    /// La dernière image qu'a vue le programme de visée, avec ce qu'il a dessiné dessus. Appelée quinze fois par
    /// seconde au plus, et seulement pendant que quelqu'un la regarde : c'est le signe qu'il faut la garder.
    fn vision(&self) -> Option<VisionFrame>;

    /// Où un programme lancé sur cette machine doit se connecter (`127.0.0.1:7777`).
    fn bot_address(&self) -> String;
}

/// Une image vue par le programme de visée.
#[derive(Debug, Clone, PartialEq)]
pub struct VisionFrame {
    /// Son numéro. La même image avec les mêmes dessins n'est pas envoyée deux fois.
    pub id: u64,
    pub width: u32,
    pub height: u32,
    /// Rouge, vert, bleu : trois octets par pixel, lignes sans remplissage. `Bytes::from_owner` prête un tampon sans le
    /// copier.
    pub pixels: Bytes,
    /// L'assistance était armée.
    pub armed: bool,
    pub shapes: Vec<DrawnShape>,
}

/// La réponse à une demande. L'abandonner sans répondre dit que le jeu s'est fermé.
#[derive(Debug)]
pub struct Reply(oneshot::Sender<Result<(), String>>);

impl Reply {
    /// C'est fait.
    pub fn accept(self) {
        // Le navigateur a pu partir sans attendre.
        let _ = self.0.send(Ok(()));
    }

    /// Le jeu ne peut pas : pourquoi, en une phrase à montrer telle quelle.
    pub fn refuse(self, why: impl Into<String>) {
        let _ = self.0.send(Err(why.into()));
    }
}

/// Au-delà, le jeu est considéré comme bloqué.
const PATIENCE: Duration = Duration::from_secs(10);

/// La place du jeu dans le labo : vide tant qu'aucun n'est ouvert.
pub struct Seat {
    game: Mutex<Option<Arc<dyn Game>>>,
    /// Le dernier état montré, en JSON.
    shown: watch::Sender<Utf8Bytes>,
    /// Une lecture à la fois : de deux qui se croisent, la plus ancienne pourrait être montrée la dernière.
    reading: tokio::sync::Mutex<()>,
}

impl Seat {
    pub fn empty() -> Self {
        let shown = watch::Sender::new(LiveMessage::Game { snapshot: None }.to_text());
        Self { game: Mutex::default(), shown, reading: tokio::sync::Mutex::default() }
    }

    pub fn fill(&self, game: Option<Arc<dyn Game>>) {
        *lock(&self.game) = game;
    }

    pub fn get(&self) -> Option<Arc<dyn Game>> {
        lock(&self.game).clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Utf8Bytes> {
        self.shown.subscribe()
    }

    /// Relit l'état du jeu et le montre à ceux qui regardent.
    pub async fn refresh(&self) {
        let _turn = self.reading.lock().await;
        let snapshot = match self.get() {
            Some(game) => spawn_blocking(move || Arc::unwrap_or_clone(game.snapshot())).await.ok(),
            None => None,
        };
        let playing = snapshot.is_some();
        let text = LiveMessage::Game { snapshot }.to_text();
        // « Aucun jeu » ne se dit qu'une fois.
        self.shown.send_if_modified(|shown| {
            let news = playing || *shown != text;
            *shown = text;
            news
        });
    }

    pub async fn request(&self, command: GameCommand) -> Result<(), ApiError> {
        let game = self.get().ok_or_else(|| ApiError::conflict("Aucun jeu n'est ouvert."))?;
        let (reply, answer) = oneshot::channel();
        spawn_blocking(move || game.request(command, Reply(reply)));
        match timeout(PATIENCE, answer).await {
            Ok(Ok(answer)) => answer.map_err(ApiError::conflict),
            Ok(Err(_)) => Err(ApiError::conflict("Le jeu s'est fermé avant de répondre.")),
            Err(_) => Err(ApiError::new(StatusCode::GATEWAY_TIMEOUT, "Le jeu ne répond pas.")),
        }
    }
}
