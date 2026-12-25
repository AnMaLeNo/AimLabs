//! Les épreuves : ce qu'on mesure, et avec quels réglages.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::situations::FAR;
use crate::scene::RANGE;
use crate::sim::Refused;

/// Une épreuve et ses réglages. Deux résultats se comparent quand ces réglages sont égaux.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BenchConfig {
    Crossing(CrossingConfig),
    Situations(SituationsConfig),
    Aim(AimConfig),
}

impl BenchConfig {
    /// Le personnage qui sert de cible.
    pub fn target(&self) -> &str {
        match self {
            Self::Crossing(config) => &config.target,
            Self::Situations(config) => &config.target,
            Self::Aim(config) => &config.target,
        }
    }

    /// L'arme que l'épreuve met en main.
    pub fn weapon(&self) -> &str {
        match self {
            Self::Crossing(config) => &config.weapon,
            Self::Situations(config) => &config.weapon,
            Self::Aim(config) => &config.weapon,
        }
    }

    /// Où est la cible la plus lointaine, en mètres.
    pub(crate) fn farthest(&self) -> f32 {
        let farthest = |distances: &[f32]| distances.iter().copied().fold(0.0, f32::max);
        match self {
            Self::Crossing(config) => farthest(&config.distances),
            Self::Situations(_) => FAR,
            Self::Aim(config) => farthest(&config.distances),
        }
    }

    /// Refuse des réglages qui ne peuvent pas se jouer, avec la raison.
    pub fn check(&self) -> Result<(), Refused> {
        let within = |values: &[f32], range: RangeInclusive<f32>| values.iter().all(|value| range.contains(value));
        let (distances, speeds): (&[f32], &[f32]) = match self {
            Self::Crossing(config) => match &config.speeds {
                CrossingSpeeds::Limit { slowest, fastest, .. } => (&config.distances, &[*slowest, *fastest]),
                CrossingSpeeds::Fixed { speed, .. } => (&config.distances, &[*speed]),
            },
            Self::Situations(_) => (&[], &[]),
            Self::Aim(config) => (&config.distances, &config.tracking_speeds),
        };
        let problem = match self {
            Self::Crossing(config) if distances.is_empty() || config.heights.is_empty() => {
                "Choisis au moins une distance et une hauteur de visée."
            }
            Self::Crossing(_) if self.trials() == 0 => "Il faut au moins un passage.",
            Self::Situations(_) if self.trials() == 0 => "Choisis au moins une situation et un essai.",
            Self::Aim(_) if self.trials() == 0 => "Choisis au moins une apparition, ou une vitesse de suivi.",
            Self::Aim(_) if distances.is_empty() => "Choisis au moins une distance.",

            _ if self.trials() > MOST_TRIALS => "Cela fait trop d'essais : 10 000 au plus.",
            _ if !within(distances, METRES) => "Une distance va de 1 à 500 mètres.",
            _ if !within(speeds, METRES_PER_SECOND) => "Une vitesse va de 0,01 à 1000 m/s.",

            Self::Crossing(CrossingConfig { speeds: CrossingSpeeds::Limit { slowest, fastest, .. }, .. })
                if slowest >= fastest =>
            {
                "La vitesse la plus lente doit rester sous la plus rapide."
            }
            Self::Aim(config) if !speeds.is_empty() && !within(&[config.tracking_seconds], SECONDS) => {
                "Un suivi dure de 0,1 à 600 secondes."
            }
            _ => return Ok(()),
        };
        Err(Refused::Invalid(problem.to_owned()))
    }

    /// Le nombre d'essais, quel que soit celui qui la passe.
    pub(crate) fn trials(&self) -> u32 {
        let count = |values: usize| u32::try_from(values).unwrap_or(u32::MAX);
        match self {
            Self::Crossing(config) => {
                let series = count(config.heights.len()).saturating_mul(count(config.distances.len()));
                series.saturating_mul(config.speeds.passes())
            }
            Self::Situations(config) => count(config.cases.len()).saturating_mul(config.trials),
            Self::Aim(config) => config.acquisitions.saturating_add(count(config.tracking_speeds.len())),
        }
    }
}

/// Ce qui se joue. Les essais et les trajets se préparent d'avance : un zéro de trop prendrait toute la mémoire.
const MOST_TRIALS: u32 = 10_000;
const METRES: RangeInclusive<f32> = 1.0..=RANGE;
const METRES_PER_SECOND: RangeInclusive<f32> = 0.01..=1000.0;
const SECONDS: RangeInclusive<f32> = 0.1..=600.0;

/// Ce qu'une épreuve demande à qui la passe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct BenchPlan {
    /// Le nombre exact d'essais : passages, situations, ou apparitions et suivis.
    pub trials: u32,
    /// La durée estimée, à partir de l'arrivée de celui qui la passe. S'il est lent, elle sera plus longue.
    pub seconds: f32,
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
            speeds: CrossingSpeeds::Limit { passes: 24, slowest: 0.5, fastest: 1000.0 },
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
    /// Le programme a signalé la cible plus souvent à raison (elle était sous le réticule) qu'à tort (elle en était à plus
    /// d'une largeur de corps). Sans arme : c'est la vue seule qui est jugée.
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

impl CrossingSpeeds {
    /// Passages par distance et par hauteur.
    pub fn passes(&self) -> u32 {
        match self {
            Self::Limit { passes, .. } | Self::Fixed { passes, .. } => *passes,
        }
    }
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
