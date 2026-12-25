//! Un navigateur relié par WebSocket. Il ne fait qu'écouter ; ce qu'il envoie ne dit que sa présence.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, close_code};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval, timeout};

/// Sans nouvelles depuis ce temps, il est parti : une machine en veille ne ferme pas ses connexions. C'est aussi le temps
/// laissé à un message pour partir.
const SILENCE: Duration = Duration::from_secs(30);

/// Le temps laissé à un au revoir.
const FAREWELL: Duration = Duration::from_millis(200);

/// Ce qui relie un navigateur à la porte par laquelle il est entré : elle se ferme, il sort.
#[derive(Clone)]
pub struct Leash {
    door: watch::Receiver<()>,
    /// La place qu'il occupe, rendue quand sa connexion et tout ce qui en est né sont finis.
    _seat: Option<Arc<OwnedSemaphorePermit>>,
}

impl Leash {
    /// La laisse d'une porte, et ce qui la tient : la lâcher ferme tout.
    pub fn new() -> (watch::Sender<()>, Self) {
        let (holder, door) = watch::channel(());
        (holder, Self { door, _seat: None })
    }

    /// Celle d'un navigateur qui entre par cette porte et y prend cette place.
    pub fn seated(&self, seat: OwnedSemaphorePermit) -> Self {
        Self { door: self.door.clone(), _seat: Some(Arc::new(seat)) }
    }

    pub async fn released(&mut self) {
        while self.door.changed().await.is_ok() {}
    }
}

pub struct Viewer {
    socket: WebSocket,
    leash: Leash,
    ping: Interval,
    heard_at: Instant,
}

/// Il n'est plus là.
#[derive(Debug)]
pub struct Gone;

impl Viewer {
    pub fn new(socket: WebSocket, leash: Leash) -> Self {
        let mut ping = interval(SILENCE / 3);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self { socket, leash, ping, heard_at: Instant::now() }
    }

    /// Rend la main quand il s'en va. L'attente peut être abandonnée et reprise.
    pub async fn gone(&mut self) -> Gone {
        loop {
            tokio::select! {
                // Dans cet ordre : ce qu'il a répondu pendant qu'on lui écrivait compte avant de le juger silencieux.
                biased;
                () = self.leash.released() => return self.dismiss().await,
                message = self.socket.recv() => match message {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Gone,
                    Some(Ok(_)) => self.heard_at = Instant::now(),
                },
                _ = self.ping.tick() => {
                    let silent = self.heard_at.elapsed() > SILENCE;
                    if silent || self.socket.send(Message::Ping(Bytes::new())).await.is_err() {
                        return Gone;
                    }
                }
            }
        }
    }

    /// Attend que le message soit parti : un navigateur lent ralentit ce qu'on lui envoie, à lui seul.
    pub async fn send(&mut self, message: Message) -> Result<(), Gone> {
        tokio::select! {
            sent = timeout(SILENCE, self.socket.send(message)) => match sent {
                Ok(Ok(())) => Ok(()),
                _ => Err(Gone),
            },
            () = self.leash.released() => Err(self.dismiss().await),
        }
    }

    async fn dismiss(&mut self) -> Gone {
        let farewell = CloseFrame { code: close_code::AWAY, reason: "Le labo se ferme.".into() };
        let _ = timeout(FAREWELL, self.socket.send(Message::Close(Some(farewell)))).await;
        Gone
    }
}
