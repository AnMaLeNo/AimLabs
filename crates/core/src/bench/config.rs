//! Les épreuves : ce qu'on mesure, et avec quels réglages.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Une épreuve et ses réglages. Deux résultats se comparent quand ces réglages sont égaux.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BenchConfig {
    Crossing(CrossingConfig),
    Situations(SituationsConfig),
    Aim(AimConfig),
}

/// « Traversée » : la vue est fixe, la cible passe sous le réticule. Pour un programme qui tire sans viser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct CrossingConfig {
    pub success: CrossingSuccess,
    pub speeds: CrossingSpeeds,
    /// Distances de la cible, en mètres.
    pub distances: Vec<f32>,
    /// Où passe le réticule sur le corps.
    pub heights: Vec<AimHeight>,
    pub target: String,
    pub weapon: String,
}

impl Default for CrossingConfig {
    fn default() -> Self {
        Self {
            success: CrossingSuccess::OneBullet,
            speeds: CrossingSpeeds::Limit { passes: 24, slowest: 0.5, fastest: 100.0 },
            distances: vec![5.0, 10.0, 20.0, 30.0],
            heights: vec![AimHeight::Chest],
            target: "jett".into(),
            weapon: "operator".into(),
        }
    }
}

/// Ce qui fait qu'un passage est réussi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum CrossingSuccess {
    /// Le programme a signalé la cible sur au moins une image où elle était sous le réticule. Sans arme : c'est la
    /// vue seule qui est jugée.
    Seen,
    /// Au moins une balle a touché.
    Hit,
    /// Une seule balle est partie, et elle a touché.
    OneBullet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum CrossingSpeeds {
    /// Cherche la vitesse à laquelle un passage sur deux réussit, en `passes` passages par distance.
    #[serde(rename_all = "camelCase")]
    Limit { passes: u32, slowest: f32, fastest: f32 },
    /// Joue `passes` passages à cette vitesse et compte les réussites.
    Fixed { passes: u32, speed: f32 },
}

/// Hauteur visée sur la cible.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum AimHeight {
    Head,
    Chest,
    Pelvis,
    Knees,
    Feet,
}

impl AimHeight {
    pub const ALL: [Self; 5] = [Self::Head, Self::Chest, Self::Pelvis, Self::Knees, Self::Feet];
}

/// « Situations de partie » : un joueur simulé bouge la vue comme une main sur une souris, il ne tire jamais.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct SituationsConfig {
    pub cases: Vec<Case>,
    pub trials: u32,
    pub target: String,
    pub weapon: String,
    pub seed: u32,
}

impl Default for SituationsConfig {
    fn default() -> Self {
        Self { cases: Case::ALL.to_vec(), trials: 8, target: "jett".into(), weapon: "vandal".into(), seed: 1 }
    }
}

/// Une situation de partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Case {
    /// Une cible apparaît sur le côté ; le joueur réagit et donne un coup de souris dessus.
    FlickSide,
    /// Le réticule attend au bord d'un mur ; la cible en sort dessous.
    PeekHeld,
    /// Le réticule attend dans un passage ; la cible le traverse.
    CrossHeld,
    /// Comme `PeekHeld`, avec une autre personne visible loin à l'opposé.
    PeekOtherFar,
    /// Comme `PeekHeld`, avec une autre personne visible à un mètre.
    PeekOtherNear,
    /// La cible est là depuis un moment ; le réticule la balaie à vitesse constante.
    Sweep,
    /// Le même balayage, mais la main accélère ou freine juste avant la cible.
    SweepRamp,
    /// Un coup de souris qui traverse la cible au lieu de s'arrêter dessus.
    FlickThrough,
    /// `PeekHeld` avec les murs à 30 m.
    PeekFar,
    /// `FlickSide` à 30 m.
    FlickFar,
}

impl Case {
    pub const ALL: [Self; 10] = [
        Self::FlickSide,
        Self::PeekHeld,
        Self::CrossHeld,
        Self::PeekOtherFar,
        Self::PeekOtherNear,
        Self::Sweep,
        Self::SweepRamp,
        Self::FlickThrough,
        Self::PeekFar,
        Self::FlickFar,
    ];
}

/// « Visée » : la cible apparaît loin du réticule, il faut y amener la vue, puis la suivre. Pour un programme qui
/// vise, ou pour un joueur à la souris.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct AimConfig {
    /// Nombre d'apparitions à rejoindre.
    pub acquisitions: u32,
    /// Durée du suivi d'une cible mobile, en secondes, pour chaque vitesse.
    pub tracking_seconds: f32,
    /// Vitesses de la cible pendant le suivi, en m/s.
    pub tracking_speeds: Vec<f32>,
    pub distances: Vec<f32>,
    pub target: String,
    pub weapon: String,
    pub seed: u32,
}

impl Default for AimConfig {
    fn default() -> Self {
        Self {
            acquisitions: 24,
            tracking_seconds: 8.0,
            tracking_speeds: vec![2.0, 5.0],
            distances: vec![8.0, 15.0, 25.0],
            target: "jett".into(),
            weapon: "vandal".into(),
            seed: 1,
        }
    }
}
