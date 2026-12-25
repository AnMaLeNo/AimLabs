//! La justesse d'un modèle, mesurée sur des images qu'il n'a jamais vues.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// La justesse d'un modèle à une distance. Les distances valent pour un écran 1440p en pixels natifs : sur un écran deux
/// fois moins haut, les mêmes chiffres valent pour des cibles deux fois plus proches.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct EvaluationRow {
    pub from_metres: f32,
    pub to_metres: f32,
    /// Part des personnes trouvées : là où le modèle dit de viser, il y a bien leur corps.
    pub found: f32,
    /// Écart médian sur le centre de la tête, en pixels. Une tête manquée compte pour tout le côté de l'image.
    pub head_error: f32,
    /// Le réticule posé partout autour d'une tête, à moins de deux rayons et demi de son centre. Dessus : part des fois où
    /// le modèle le dit.
    pub head_recall: f32,
    /// À côté : part des fois où le modèle dit à tort qu'il est dessus.
    pub head_false: f32,
    /// Les deux mêmes parts, pour le corps entier et ses abords.
    pub body_recall: f32,
    pub body_false: f32,
}
