//! Ce qu'une balle peut toucher.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Partie du corps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Zone {
    Body,
    Head,
    Arm,
}

impl Zone {
    /// Points de vie retirés par une balle (une cible en a [`FULL_HEALTH`]).
    pub fn damage(self) -> i32 {
        match self {
            Self::Head => 100,
            Self::Body => 34,
            Self::Arm => 20,
        }
    }
}

pub const FULL_HEALTH: i32 = 100;
