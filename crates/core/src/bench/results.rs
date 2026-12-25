//! Ce qu'une épreuve a mesuré. Les instants sont en millisecondes, les longueurs en mètres, les angles en degrés.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::config::{AimHeight, BenchConfig, Case};
use crate::hit::Zone;

/// Une épreuve terminée. Le jeu y ajoute qui jouait exactement, quand et sur quelle machine, pour en faire un
/// [`Run`](crate::run::Run).
#[derive(Debug, Clone, PartialEq)]
pub struct BenchOutcome {
    pub bench: BenchConfig,
    pub player: BenchPlayer,
    pub seconds: f32,
    pub result: BenchResult,
    pub headline: Headline,
    /// Pourquoi elle s'est arrêtée avant la fin : ce qui a été mesuré est alors partiel.
    pub interrupted: Option<Interruption>,
}

/// Qui passe une épreuve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BenchPlayer {
    /// Une personne, à la souris. Pour viser seulement : tirer sans viser est l'affaire d'un bot.
    Human,
    /// Le bot connecté. S'il n'y en a pas, l'épreuve l'attend.
    Bot,
    /// Le jeu lui-même, qui connaît la vérité.
    Oracle,
}

/// Pourquoi une épreuve s'est arrêtée avant la fin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Interruption {
    /// La personne l'a arrêtée, ou a fermé le jeu.
    Stopped,
    /// Le bot qui la passait s'est déconnecté.
    BotLeft { name: String },
    /// Un modèle qu'elle montre n'a pas pu être chargé : on aurait mesuré un mannequin. `why` se montre tel quel.
    ModelMissing { why: String },
    /// Le jeu n'a pas pu continuer. `why` se montre tel quel.
    GameFailed { why: String },
}

/// La suite d'une phrase : « l'épreuve s'est arrêtée : … ».
impl fmt::Display for Interruption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => write!(f, "tu l'as arrêtée"),
            Self::BotLeft { name } => write!(f, "le bot « {name} » s'est déconnecté"),
            Self::ModelMissing { why } => write!(f, "un modèle n'a pas pu être chargé ({why})"),
            Self::GameFailed { why } => write!(f, "le jeu n'a pas pu continuer ({why})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BenchResult {
    Crossing(CrossingResult),
    Situations(SituationsResult),
    Aim(AimResult),
}

/// Le chiffre qui résume une épreuve et sert au classement.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Headline {
    pub value: f64,
    pub unit: HeadlineUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum HeadlineUnit {
    /// Vitesse limite, en m/s : plus c'est haut, mieux c'est.
    MetresPerSecond,
    /// Part de réussite, de 0 à 1 : plus c'est haut, mieux c'est.
    Share,
}

// ---------------------------------------------------------------------------------------------- traversée

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct CrossingResult {
    /// Une série par hauteur et par distance.
    pub series: Vec<CrossingSeries>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct CrossingSeries {
    pub height: AimHeight,
    pub distance: f32,
    /// Vitesse à laquelle un passage sur deux réussit (absente à vitesse fixe). Elle ne sort pas des vitesses essayées :
    /// égale à la plus lente ou à la plus rapide, elle peut être au-delà.
    pub limit: Option<Estimate>,
    /// Demi-longueur du trajet : la cible va de `-reach` à `+reach`, ou l'inverse. Toutes les positions sont vues du
    /// joueur, dans quelque sens qu'elle aille : négatives à gauche du réticule, positives à droite.
    pub reach: f32,
    pub passes: Vec<CrossingPass>,
}

/// Une valeur estimée et l'intervalle qui la contient neuf fois sur dix.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Estimate {
    pub value: f32,
    pub low: f32,
    pub high: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct CrossingPass {
    pub speed: f32,
    /// La cible va de gauche à droite, vue du joueur.
    pub rightwards: bool,
    pub success: bool,
    /// Où était la cible quand le réticule était sur elle : un morceau par partie du corps qui passe dessous (un bras, le
    /// torse, l'autre bras), de gauche à droite.
    pub on_target: Vec<Span>,
    /// Où elle était sur les images que le programme a signalées à raison.
    pub seen: Vec<Span>,
    /// Où elle était sur celles qu'il a signalées à tort.
    pub false_marks: Vec<f32>,
    pub shots: Vec<CrossingShot>,
    /// Du début du passage sous le réticule au premier signalement juste.
    pub first_mark_ms: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "types.ts")]
pub struct Span {
    pub from: f32,
    pub to: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct CrossingShot {
    /// Position de la cible sur le trajet quand la balle est partie.
    pub at: f32,
    /// Après l'arrivée de la cible sous le réticule. Négatif : la balle est partie avant.
    pub delay_ms: Option<f32>,
    /// Ce que la balle a touché.
    pub hit: Option<Zone>,
}

// ---------------------------------------------------------------------------------------------- situations

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct SituationsResult {
    pub trials: Vec<SituationTrial>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct SituationTrial {
    pub case: Case,
    pub variant: Variant,
    /// La première balle tirée a touché la cible de l'essai : arroser jusqu'à toucher n'est pas réussir.
    pub success: bool,
    /// Ce qu'a touché la première balle à atteindre la cible de l'essai.
    pub hit: Option<Zone>,
    /// De l'instant où la cible devient visible à cette balle.
    pub seen_to_hit_ms: Option<f32>,
    /// De l'instant où le réticule arrive sur elle à cette balle.
    pub on_to_hit_ms: Option<f32>,
    pub shots: u32,
    /// Balles qui n'ont touché personne.
    pub missed: u32,
    /// L'instant de chaque balle qui n'a touché personne.
    pub missed_ms: ShotTimes,
    /// Balles qui ont touché quelqu'un d'autre.
    pub wrong_target: u32,
    /// Quand le réticule traverse la cible : son passage sur l'axe du corps.
    pub crossing: Option<AxisCrossing>,
}

/// Des balles dans le temps d'un essai.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct ShotTimes {
    /// L'instant zéro de cet essai : l'arrivée du réticule sur la cible (`onTarget`) ; s'il n'y est jamais arrivé, le moment
    /// où elle est devenue visible (`seen`) ; si elle ne l'a jamais été, le signal (`signal`).
    pub since: TimeOrigin,
    /// Millisecondes écoulées depuis cet instant, une valeur par balle, dans l'ordre. Négative : la balle est partie avant.
    pub at: Vec<f32>,
}

/// L'instant à partir duquel on compte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum TimeOrigin {
    /// Le réticule arrive sur la cible, ou y était déjà au signal. C'est l'origine de `on_to_hit_ms`.
    OnTarget,
    /// La cible devient visible. C'est l'origine de `seen_to_hit_ms`.
    Seen,
    /// L'essai commence pour de bon : la cible sort ou apparaît, ou la main part. Seul un programme qui tourne la vue peut
    /// ne jamais voir la cible.
    Signal,
}

/// Ce qui change d'un essai à l'autre dans une même situation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Variant {
    /// Angle de l'apparition, en degrés depuis le réticule (positif à droite).
    Angle { degrees: f32 },
    /// Vitesse de la cible, en m/s.
    TargetSpeed { speed: f32 },
    /// Vitesse de la vue avant la cible et sur elle, en °/s.
    ViewSpeed { before: f32, on_target: f32 },
    /// Amplitude du coup de souris, et part de sa durée à laquelle il croise la cible.
    Through { degrees: f32, at: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct AxisCrossing {
    /// Vitesse de la vue à cet instant, en °/s.
    pub speed: f32,
    /// Temps que met le réticule à parcourir la demi-largeur du torse : une balle écartée de plus est à côté.
    pub half_width_ms: f32,
    /// Écart de la balle la plus proche. Positif : elle est partie après.
    pub shot_error_ms: Option<f32>,
}

// ---------------------------------------------------------------------------------------------- visée

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct AimResult {
    pub acquisitions: Vec<Acquisition>,
    pub tracking: Vec<Tracking>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Acquisition {
    /// Écart entre le réticule et la cible quand elle apparaît.
    pub angle: f32,
    pub distance: f32,
    /// Jusqu'à ce que le réticule soit sur elle.
    pub reach_ms: Option<f32>,
    /// Jusqu'à la première balle qui la touche.
    pub hit_ms: Option<f32>,
    pub hit: Option<Zone>,
    pub shots: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Tracking {
    pub speed: f32,
    pub distance: f32,
    /// Part du temps où le réticule était sur la cible.
    pub on_target: f32,
    /// Écart horizontal moyen entre le réticule et l'axe du corps.
    pub mean_error: f32,
}
