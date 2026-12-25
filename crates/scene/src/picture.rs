//! Ce qu'une image doit montrer. Le jeu la remplit à chaque pas d'après la simulation, le studio d'après une scène tirée
//! au sort ; la scène la dessine et ne décide de rien.

use aimlabs_core::settings::Stage;
use aimlabs_core::sim::{View, Wall};
use aimlabs_core::view::VERTICAL_FOV_DEGREES;
use bevy::ecs::resource::Resource;
use glam::Vec3;

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Picture {
    /// Secondes depuis le lancement : l'horloge des animations et des effets.
    pub now: f64,
    pub view: View,
    /// La vitrine ajoute les armes au sol.
    pub stage: Stage,
    pub walls: Vec<Wall>,
    pub figures: Vec<Figure>,
    /// Les bras et l'arme du joueur. Absents : on ne les dessine pas.
    pub hands: Option<Hands>,
    /// Les balles parties depuis l'image précédente.
    pub shots: Vec<ShotTrace>,
}

impl Default for Picture {
    /// Un joueur seul, debout au départ.
    fn default() -> Self {
        let view = View {
            eye: Vec3::new(0.0, 1.65, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            vertical_fov: VERTICAL_FOV_DEGREES.to_radians(),
        };
        let (walls, figures, shots) = (Vec::new(), Vec::new(), Vec::new());
        Self { now: 0.0, view, stage: Stage::default(), walls, figures, hands: None, shots }
    }
}

/// Un personnage.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// Nom court dans le catalogue.
    pub agent: String,
    /// Ses pieds.
    pub position: Vec3,
    /// En radians ; à zéro il est tourné vers +Z.
    pub yaw: f32,
    pub shown: bool,
    pub pose: Pose,
    /// Bascule en arrière, en radians, et enfoncement dans le sol, en mètres, d'une cible abattue.
    pub tilt: f32,
    pub sink: f32,
    /// Secondes depuis la dernière balle reçue : il rougit un instant.
    pub since_hit: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pose {
    /// Debout, bras écartés : la pose sur laquelle les balles sont jugées.
    #[default]
    Neutral,
    /// Son animation d'attente, dans la vitrine.
    Idle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hands {
    pub agent: String,
    pub weapon: String,
    pub gesture: Gesture,
    /// Quand ce geste a commencé, sur l'horloge de l'image. Un nouveau tir relance le geste au début.
    pub since: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Equip,
    Fire,
    Reload,
    Inspect,
}

/// Une balle à montrer : la traînée depuis le canon, l'éclair, et la marque sur ce qu'elle a rencontré.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShotTrace {
    pub to: Vec3,
    /// Perpendiculaire à la surface, si elle a rencontré le décor : elle y laisse une marque.
    pub scenery: Option<Vec3>,
}
