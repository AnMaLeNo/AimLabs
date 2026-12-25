//! Ce qu'un programme de visée dit au jeu, et ce que le jeu peut lui apprendre.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::hit::Zone;

/// Une décision du programme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BotCommand {
    /// Tourne la vue de tant de degrés vers la droite et vers le haut.
    Turn { right: f32, up: f32 },
    /// Amène le réticule sur ce que l'image `frame` montrait au point (`x`, `y`), en pixels depuis son coin supérieur
    /// gauche, même si la vue a tourné depuis.
    AimAt { frame: u64, x: f32, y: f32 },
    /// Tire tout de suite.
    Fire,
    /// Tire `after_us` microsecondes après l'instant que montrait l'image `frame`. Remplace un tir déjà prévu ; un
    /// instant déjà passé vaut « tout de suite ».
    FireAt { frame: u64, after_us: u32 },
    /// Annule le tir prévu.
    HoldFire,
    /// « Sur l'image `frame`, la cible est sous le réticule. »
    Mark { frame: u64 },
}

/// Une décision et l'instant où le jeu l'a reçue (secondes, horloge du jeu).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedCommand {
    pub at: f64,
    pub command: BotCommand,
}

/// La géométrie de l'image livrée à un programme : un rectangle au milieu de l'écran, à une certaine échelle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageGeometry {
    pub width: u32,
    pub height: u32,
    /// Focale en pixels de cette image : un point à `x` pixels du centre est à `atan(x / focal)` de l'axe.
    pub focal: f32,
}

impl ImageGeometry {
    /// La direction dans laquelle l'œil voit ce point de l'image, en pixels depuis son coin supérieur gauche ; dans le
    /// repère de la caméra (X à droite, Y en haut, −Z devant).
    pub fn direction(&self, x: f32, y: f32) -> Vec3 {
        Vec3::new(x - self.width as f32 / 2.0, self.height as f32 / 2.0 - y, -self.focal)
    }

    /// Où tombe un point placé devant la caméra, dans son repère.
    pub fn project(&self, point: Vec3) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32) / 2.0 + Vec2::new(point.x, -point.y) * self.focal / -point.z
    }
}

/// La vérité sur une image. Le jeu ne la donne que si les règles le permettent.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Truth {
    /// Ce qui est sous le réticule.
    pub on_target: Option<Zone>,
    pub targets: Vec<TruthTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TruthTarget {
    /// Rectangles (x, y, largeur, hauteur) en pixels de l'image livrée ; ils peuvent en déborder.
    pub body: [f32; 4],
    pub head: [f32; 4],
    pub distance: f32,
    /// Part du corps que rien ne cache, de 0 à 1.
    pub visible: f32,
}

/// Ce que le programme a vu sur une image. Le jeu le dessine par-dessus la partie, et l'interface le montre.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drawing {
    pub frame: u64,
    pub shapes: Vec<DrawnShape>,
}

/// Une forme, en pixels de l'image du programme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum DrawnShape {
    Box { x: f32, y: f32, width: f32, height: f32, tone: Tone, label: String },
    Point { x: f32, y: f32, tone: Tone },
    Line { from: [f32; 2], to: [f32; 2], tone: Tone },
}

/// Le sens d'une couleur, pas la couleur : le jeu et l'interface choisissent la leur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Tone {
    /// Vu, sans plus.
    Seen,
    /// La cible choisie.
    Chosen,
    Head,
    /// Là où le programme prévoit que la cible sera.
    Predicted,
}
