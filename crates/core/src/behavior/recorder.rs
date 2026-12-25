//! Ce qui note la partie pendant qu'elle se joue. Tout reste en mémoire jusqu'à ce que le jeu le demande.

use glam::Vec2;

use super::record::{Conditions, Encoder, Moment, RecordingChunk};
use crate::sim::{Hit, Shooter, Shot};
use crate::world::World;

/// Secondes entre deux relevés de la vue, au moins.
const LOOK_EVERY: f64 = 0.004;

#[derive(Debug, Clone, Default)]
pub(crate) struct Recorder {
    /// Numéro de la dernière partie commencée.
    session: u32,
    open: Option<Open>,
    closed: Vec<RecordingChunk>,
}

/// La partie en cours.
#[derive(Debug, Clone)]
struct Open {
    conditions: Conditions,
    encoder: Encoder,
    /// Quelqu'un a tiré ou bougé la souris. Avant, il n'y a pas de partie à garder : une épreuve qui finit, l'interface qui
    /// s'ouvre aussitôt, en laisseraient une vide à chaque fois.
    lived: bool,
    started_at: f64,
    playing: bool,
    /// Secondes jouées avant la dernière reprise, et l'instant de celle-ci.
    played: f64,
    resumed_at: f64,
    looked_at: f64,
    mouse: Vec2,
    under: Option<u32>,
    in_view: Vec<bool>,
}

impl Recorder {
    /// À appeler quand les conditions changent, ou que le joueur s'arrête ou reprend. Sans `conditions`, on n'enregistre
    /// pas. Une partie ne commence que quand on joue.
    pub fn follow(&mut self, conditions: Option<Conditions>, playing: bool, world: &World) {
        if self.open.as_ref().is_some_and(|open| conditions.as_ref() != Some(&open.conditions)) {
            self.close(world);
        }
        match (&mut self.open, conditions) {
            (Some(open), _) => open.set_playing(playing, world),
            (None, Some(conditions)) if playing => {
                self.session += 1;
                let mut open = Open {
                    encoder: Encoder::new(&conditions),
                    lived: false,
                    conditions,
                    started_at: world.now,
                    playing: false,
                    played: 0.0,
                    resumed_at: world.now,
                    looked_at: f64::NEG_INFINITY,
                    mouse: Vec2::ZERO,
                    under: None,
                    in_view: Vec::new(),
                };
                open.set_playing(true, world);
                self.open = Some(open);
            }
            _ => {}
        }
    }

    /// Le joueur vient d'être ramené au départ : sa vue a sauté, sans que sa main y soit pour rien. Notée comme une pause,
    /// que l'analyse n'enjambe jamais.
    pub fn cut(&mut self, world: &World) {
        if let Some(open) = self.playing() {
            open.set_playing(false, world);
            open.set_playing(true, world);
        }
    }

    /// Ce qui a été écrit depuis le dernier appel.
    pub fn take(&mut self) -> Vec<RecordingChunk> {
        let session = self.session;
        let open = self.open.as_mut().filter(|open| open.lived);
        let written = open.map(|open| open.encoder.take()).filter(|bytes| !bytes.is_empty());
        let mut chunks = std::mem::take(&mut self.closed);
        chunks.extend(written.map(|bytes| RecordingChunk { session, bytes, last: false }));
        chunks
    }

    /// Secondes jouées dans la partie en cours, dès qu'elle est à garder.
    pub fn seconds(&self, now: f64) -> Option<f32> {
        self.open.as_ref().filter(|open| open.lived).map(|open| open.seconds(now) as f32)
    }

    fn close(&mut self, world: &World) {
        if let Some(mut open) = self.open.take().filter(|open| open.lived) {
            open.set_playing(false, world);
            self.closed.push(RecordingChunk { session: self.session, bytes: open.encoder.take(), last: true });
        }
    }

    /// Ce que voit le joueur vient de changer.
    pub fn sighted(&mut self, world: &World) {
        if let Some(open) = self.playing() {
            open.note_sight(world);
        }
    }

    pub fn press(&mut self, by: Shooter, world: &World) {
        if let Some(open) = self.playing() {
            open.lived = true;
            open.note(world.now, Moment::Press { by, place: world.place_on_target() });
        }
    }

    pub fn release(&mut self, by: Shooter, now: f64) {
        self.note(now, Moment::Release { by });
    }

    pub fn shot(&mut self, shot: &Shot) {
        let hit = if let Hit::Target { index, zone } = shot.hit { Some((index as u32, zone)) } else { None };
        self.note(shot.at, Moment::Shot { by: shot.by, hit });
    }

    /// À la fin de chaque pas, avec les points de souris qu'il a reçus.
    pub fn look(&mut self, world: &World, mouse: Vec2) {
        if let Some(open) = self.playing() {
            open.mouse += mouse;
            open.lived |= mouse != Vec2::ZERO;
            if world.now - open.looked_at >= LOOK_EVERY {
                let [yaw, pitch] = world.player.aim_degrees();
                let mouse = std::mem::take(&mut open.mouse).to_array();
                open.looked_at = world.now;
                open.note(world.now, Moment::Look { yaw, pitch, mouse });
            }
        }
    }

    fn note(&mut self, now: f64, moment: Moment) {
        if let Some(open) = self.playing() {
            open.note(now, moment);
        }
    }

    fn playing(&mut self) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.playing)
    }
}

impl Open {
    fn note(&mut self, now: f64, moment: Moment) {
        self.encoder.push(now - self.started_at, moment);
    }

    fn seconds(&self, now: f64) -> f64 {
        self.played + if self.playing { now - self.resumed_at } else { 0.0 }
    }

    fn set_playing(&mut self, playing: bool, world: &World) {
        if playing == self.playing {
            return;
        }
        self.played = self.seconds(world.now);
        self.playing = playing;
        self.resumed_at = world.now;
        self.note(world.now, if playing { Moment::Playing } else { Moment::Paused });
        if playing {
            // On redit ce que le joueur a devant lui : pendant la pause, personne ne l'a noté.
            (self.under, self.in_view, self.mouse) = (None, Vec::new(), Vec2::ZERO);
            self.note_sight(world);
        }
    }

    fn note_sight(&mut self, world: &World) {
        let under = world.sight.under.map(|(index, _)| index as u32);
        if under != self.under {
            self.under = under;
            self.note(world.now, Moment::Under(under));
        }
        self.in_view.resize(world.sight.in_view.len(), false);
        for (index, since) in world.sight.in_view.iter().enumerate() {
            if since.is_some() != self.in_view[index] {
                self.in_view[index] = since.is_some();
                let index = index as u32;
                self.note(world.now, if since.is_some() { Moment::Appears(index) } else { Moment::Vanishes(index) });
            }
        }
    }
}
