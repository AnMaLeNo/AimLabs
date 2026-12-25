//! `/api/vision` : ce que voit le programme de visée.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::Message;
use jpeg_encoder::{ColorType, Encoder};
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::{MissedTickBehavior, interval};

use crate::api::VisionMeta;
use crate::audience::Audience;
use crate::game::{Game, VisionFrame};
use crate::lab::Shared;
use crate::live::latest;
use crate::viewer::Viewer;

/// Quinze images par seconde au plus.
const PACE: Duration = Duration::from_micros(66_667);
const JPEG_QUALITY: u8 = 85;

#[derive(Default)]
pub struct Vision {
    audience: Arc<Audience>,
    /// Le dernier message : la même compression sert à tous ceux qui regardent.
    shown: watch::Sender<Option<Bytes>>,
}

/// Ce qui distingue une image de la précédente.
#[derive(PartialEq)]
struct Seen {
    id: u64,
    meta: VisionMeta,
}

pub async fn show(lab: Arc<Shared>, mut viewer: Viewer) {
    let _ticket = lab.vision.audience.enter();
    let mut shown = lab.vision.shown.subscribe();
    shown.mark_changed();
    loop {
        let image = tokio::select! {
            _ = viewer.gone() => return,
            Ok(()) = shown.changed() => latest(&mut shown),
        };
        if let Some(image) = image
            && viewer.send(Message::Binary(image)).await.is_err()
        {
            return;
        }
    }
}

/// Compresse les images du jeu tant que quelqu'un les regarde.
pub async fn follow(lab: Arc<Shared>) {
    let Vision { audience, shown } = &lab.vision;
    let mut pace = interval(PACE);
    pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last = None;
    loop {
        if audience.is_empty() {
            forget(shown, &mut last);
            audience.present().await;
        }
        pace.tick().await;
        let before = last.take();
        let looked = match lab.game.get() {
            Some(game) => spawn_blocking(move || look(&*game, before)).await.ok().flatten(),
            None => None,
        };
        match looked {
            Some((seen, image)) => {
                last = Some(seen);
                if image.is_some() {
                    shown.send_replace(image);
                }
            }
            None => forget(shown, &mut last),
        }
    }
}

/// Le prochain qui regardera ne doit pas commencer par une vieille image.
fn forget(shown: &watch::Sender<Option<Bytes>>, last: &mut Option<Seen>) {
    *last = None;
    shown.send_if_modified(|shown| shown.take().is_some());
}

/// Ce que le jeu montre maintenant, et de quoi l'envoyer si c'est nouveau. `None` : il n'a rien à montrer.
fn look(game: &dyn Game, before: Option<Seen>) -> Option<(Seen, Option<Bytes>)> {
    let VisionFrame { id, width, height, pixels, armed, shapes } = game.vision()?;
    let seen = Seen { id, meta: VisionMeta { width, height, armed, shapes } };
    let image = if before.as_ref() == Some(&seen) { None } else { encode(&seen.meta, &pixels) };
    Some((seen, image))
}

/// Un message de `/api/vision` : la longueur de l'en-tête, l'en-tête en JSON, puis le JPEG. `None` si l'image du jeu n'a
/// pas la taille qu'elle annonce.
fn encode(meta: &VisionMeta, pixels: &[u8]) -> Option<Bytes> {
    let (width, height) = (u16::try_from(meta.width).ok()?, u16::try_from(meta.height).ok()?);
    let header = serde_json::to_vec(meta).ok()?;
    let mut message = Vec::with_capacity(4 + header.len() + pixels.len() / 10);
    message.extend((header.len() as u32).to_le_bytes());
    message.extend(header);
    let encoded = Encoder::new(&mut message, JPEG_QUALITY).encode(pixels, width, height, ColorType::Rgb);
    encoded.inspect_err(|error| tracing::warn!("image du programme de visée illisible : {error}")).ok()?;
    Some(message.into())
}
