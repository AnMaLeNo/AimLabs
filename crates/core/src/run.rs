//! Un résultat d'épreuve tel qu'on le garde : ce qui a été mesuré, et dans quelles conditions.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::bench::{BenchConfig, BenchResult, Headline, Interruption};
use crate::params::{ParamSpec, ParamValue};
use crate::settings::Rules;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Run {
    pub id: String,
    /// Secondes depuis 1970.
    #[ts(type = "number")]
    pub started_at: u64,
    pub seconds: f32,
    pub player: RunPlayer,
    pub conditions: RunConditions,
    pub bench: BenchConfig,
    pub result: BenchResult,
    pub headline: Headline,
    /// Pourquoi l'épreuve s'est arrêtée avant la fin, s'il y a lieu : le résultat est alors partiel et n'entre pas au
    /// classement.
    #[serde(deserialize_with = "interruption")]
    pub interrupted: Option<Interruption>,
}

/// Les premiers résultats ne disaient que oui ou non.
fn interruption<'de, D: Deserializer<'de>>(source: D) -> Result<Option<Interruption>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Said(bool),
        Told(Option<Interruption>),
    }
    Ok(match Kept::deserialize(source)? {
        Kept::Said(interrupted) => interrupted.then_some(Interruption::Stopped),
        Kept::Told(why) => why,
    })
}

/// Qui a passé l'épreuve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum RunPlayer {
    /// Une personne, à la souris.
    Human,
    #[serde(rename_all = "camelCase")]
    Bot {
        name: String,
        version: String,
        /// Les paramètres qu'il déclarait : leur nom et leur explication se lisent encore quand il a changé, ou disparu.
        params: Vec<ParamSpec>,
        /// La valeur de chacun pendant l'épreuve, par `id`.
        values: BTreeMap<String, ParamValue>,
        remote: bool,
    },
    /// Le jeu lui-même, qui connaît la vérité : le plafond de l'épreuve.
    Oracle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct RunConditions {
    pub game_version: String,
    pub rules: Rules,
    /// Taille de l'image du joueur, en pixels.
    pub view: [u32; 2],
    pub gpu: String,
    /// Images par seconde du jeu pendant l'épreuve.
    pub fps: f32,
    /// Largeur et hauteur, en pixels, du rectangle d'écran que le programme regardait. Rien quand ce n'est pas un
    /// programme qui passait l'épreuve.
    pub region: Option<[u32; 2]>,
    /// Largeur et hauteur, en pixels, de l'image qu'il en recevait. Rien dans les mêmes cas.
    pub image: Option<[u32; 2]>,
    pub latency: Option<Latency>,
}

/// Le trajet d'une décision, en millisecondes (médianes).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Latency {
    /// Du début de l'image à ses pixels lisibles par le processeur.
    pub capture: f32,
    /// Le programme : de l'image reçue à sa décision.
    pub think: f32,
    /// Tout le reste : l'aller des pixels, le retour de la commande.
    pub transport: f32,
    /// Du début de l'image à la commande appliquée.
    pub total: f32,
    /// Neuvième décile du total.
    pub total_p90: f32,
}

/// Une ligne de la liste des résultats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct RunSummary {
    pub id: String,
    #[ts(type = "number")]
    pub started_at: u64,
    pub seconds: f32,
    pub player: PlayerSummary,
    pub rules: Rules,
    pub bench: BenchConfig,
    pub headline: Headline,
    pub interrupted: Option<Interruption>,
}

/// Qui a passé l'épreuve, en une ligne : ses paramètres sont dans le résultat entier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum PlayerSummary {
    Human,
    Bot { name: String, version: String, remote: bool },
    Oracle,
}

impl From<&RunPlayer> for PlayerSummary {
    fn from(player: &RunPlayer) -> Self {
        match player {
            RunPlayer::Human => Self::Human,
            RunPlayer::Bot { name, version, remote, .. } => {
                Self::Bot { name: name.clone(), version: version.clone(), remote: *remote }
            }
            RunPlayer::Oracle => Self::Oracle,
        }
    }
}

impl From<&Run> for RunSummary {
    fn from(run: &Run) -> Self {
        Self {
            id: run.id.clone(),
            started_at: run.started_at,
            seconds: run.seconds,
            player: PlayerSummary::from(&run.player),
            rules: run.conditions.rules,
            bench: run.bench.clone(),
            headline: run.headline,
            interrupted: run.interrupted.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct Kept {
        #[serde(deserialize_with = "interruption")]
        interrupted: Option<Interruption>,
    }

    #[test]
    fn the_first_results_are_still_read() {
        let read = |text: &str| serde_json::from_str::<Kept>(text).unwrap().interrupted;
        assert_eq!(read(r#"{"interrupted":false}"#), None);
        assert_eq!(read(r#"{"interrupted":true}"#), Some(Interruption::Stopped));
        assert_eq!(read(r#"{"interrupted":null}"#), None);
        let left = Interruption::BotLeft { name: "Débutant".into() };
        assert_eq!(read(r#"{"interrupted":{"kind":"botLeft","name":"Débutant"}}"#), Some(left));
    }
}
