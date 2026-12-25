//! Ce que l'analyse d'une partie dit de la façon de jouer.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings::Stage;

/// Une ligne de la liste des parties enregistrées.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct SessionSummary {
    pub id: String,
    #[ts(type = "number")]
    pub started_at: u64,
    pub seconds: f32,
    pub stage: Stage,
    pub weapon: String,
    /// Le programme de visée connecté pendant la partie.
    pub bot: Option<String>,
    pub shots: u32,
    pub hits: u32,
    /// De 0 à 100. Absent : pas assez de tirs pour juger.
    pub score: Option<f32>,
    /// Cette partie sert de référence humaine.
    pub in_reference: bool,
    /// Elle s'enregistre encore : tout ce qui en est dit ne vaut que pour l'instant.
    pub ongoing: bool,
}

/// L'analyse complète d'une partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct BehaviorReport {
    pub session: SessionSummary,
    pub reactions: Reactions,
    /// Une ligne par mesure, dans l'ordre où elles se lisent.
    pub measures: Vec<Measure>,
    /// Ressemblance aux parties de référence, de 0 à 100. Absente sans référence ou avec trop peu d'appuis.
    pub likeness: Option<f32>,
}

/// Les délais entre l'apparition d'une cible et l'appui qui l'a touchée.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Reactions {
    pub appearances: u32,
    pub hit: u32,
    /// Touchées par un appui, ou une rafale d'appuis, qui avait commencé avant l'apparition : ce n'est pas une réaction.
    pub prefired: u32,
    /// Chaque délai, en millisecondes.
    pub delays_ms: Vec<f32>,
    /// Part de délais sous [`crate::behavior::IMPOSSIBLE_MS`].
    pub impossible: f32,
    /// Part de délais entre ce seuil et [`crate::behavior::DOUBTFUL_MS`].
    pub doubtful: f32,
    /// De 0 à 100. Absent s'il y a trop peu de délais.
    pub score: Option<f32>,
}

/// Une mesure de la façon de tirer, comparée aux parties de référence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Measure {
    pub id: MeasureId,
    pub value: Option<f32>,
    pub reference: Option<MeasureReference>,
    /// Écart à la référence, en nombre de dispersions.
    pub deviation: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct MeasureReference {
    pub median: f32,
    pub spread: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum MeasureId {
    /// Durée d'un appui, médiane (ms).
    PressDuration,
    /// Dispersion relative de cette durée.
    PressDurationSpread,
    /// Intervalle entre deux appuis rapprochés, médiane (ms).
    PressGap,
    /// Dispersion relative de cet intervalle.
    PressGapSpread,
    /// Temps passé sur la cible avant l'appui, médiane (ms).
    TimeOnTarget,
    /// Son premier décile (ms).
    TimeOnTargetLow,
    /// Son écart interquartile (ms).
    TimeOnTargetSpread,
    /// Part des appuis faits avec le réticule sur la cible.
    PressesOnTarget,
    /// Dispersion de la position du réticule sur la cible à l'appui, en demi-largeurs.
    PositionSpread,
    /// Durée du passage du réticule sur la cible pendant lequel l'appui a lieu, médiane (ms).
    CrossingDuration,
    /// Vitesse de la vue à l'appui, rapportée à celle d'un instant plus tôt (1 : la main ne ralentit pas).
    SlowDown,
}

impl MeasureId {
    /// Dans l'ordre où elles se lisent.
    pub const ALL: [Self; 11] = [
        Self::PressDuration,
        Self::PressDurationSpread,
        Self::PressGap,
        Self::PressGapSpread,
        Self::TimeOnTarget,
        Self::TimeOnTargetLow,
        Self::TimeOnTargetSpread,
        Self::PressesOnTarget,
        Self::PositionSpread,
        Self::CrossingDuration,
        Self::SlowDown,
    ];
}

/// La référence humaine : ce que donnent des parties jouées par des personnes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Reference {
    pub sessions: Vec<String>,
    /// Groupes d'appuis qui l'ont faite. Sous [`crate::behavior::SOLID_REFERENCE`], elle est fragile.
    pub windows: u32,
    pub measures: std::collections::BTreeMap<MeasureId, MeasureReference>,
}
