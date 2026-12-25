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
    /// Taille de l'image du joueur, en pixels.
    pub view: [u32; 2],
    pub gpu: String,
    /// Images par seconde du jeu pendant l'épreuve. Un bot voit une cible d'autant plus tôt qu'il y en a : deux résultats ne se
    /// comparent que si ce nombre est à peu près le même.
    pub fps: f32,
    pub bench: BenchConfig,
    pub headline: Headline,
    pub interrupted: Option<Interruption>,
}

/// Qui a passé l'épreuve, en une ligne. Deux lignes égales ont été obtenues par le même programme, réglé pareil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum PlayerSummary {
    Human,
    Bot {
        name: String,
        version: String,
        /// Ses réglages qui n'étaient pas ceux d'origine, en clair et dans l'ordre où il les déclare : « Tirer : oui ».
        changed: Vec<String>,
        /// Il tournait sur une autre machine.
        remote: bool,
    },
    Oracle,
}

impl From<&RunPlayer> for PlayerSummary {
    fn from(player: &RunPlayer) -> Self {
        match player {
            RunPlayer::Human => Self::Human,
            RunPlayer::Bot { name, version, params, values, remote } => {
                let changed = |spec: &ParamSpec| {
                    let value = values.get(&spec.id).filter(|value| **value != spec.default)?;
                    Some(spec.told(value))
                };
                let changed = params.iter().filter_map(changed).collect();
                Self::Bot { name: name.clone(), version: version.clone(), changed, remote: *remote }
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
            view: run.conditions.view,
            gpu: run.conditions.gpu.clone(),
            fps: run.conditions.fps,
            bench: run.bench.clone(),
            headline: run.headline,
            interrupted: run.interrupted.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::ParamKind;

    /// Le classement ne met ensemble que des lignes égales : un réglage changé, ou une autre machine, en font d'autres.
    #[test]
    fn two_lines_are_equal_when_the_same_bot_was_set_the_same() {
        let toggle = |id: &str, label: &str, on| ParamSpec {
            id: id.into(),
            label: label.into(),
            help: String::new(),
            kind: ParamKind::Toggle,
            default: ParamValue::Toggle(on),
            key: None,
        };
        let line = |aim: bool, fire: bool, remote: bool| {
            PlayerSummary::from(&RunPlayer::Bot {
                name: "Débutant".into(),
                version: "0.1.0".into(),
                params: vec![toggle("aim", "Viser", true), toggle("fire", "Tirer", false)],
                values: BTreeMap::from([
                    ("aim".into(), ParamValue::Toggle(aim)),
                    ("fire".into(), ParamValue::Toggle(fire)),
                    ("gone".into(), ParamValue::Number(3.0)),
                ]),
                remote,
            })
        };
        let changed =
            |line: PlayerSummary| if let PlayerSummary::Bot { changed, .. } = line { changed } else { vec![] };
        assert_eq!(changed(line(true, false, false)), [""; 0]);
        assert_eq!(changed(line(true, true, false)), ["Tirer : oui"]);
        assert_eq!(changed(line(false, true, false)), ["Viser : non", "Tirer : oui"]);
        assert_eq!(line(true, true, false), line(true, true, false));
        assert_ne!(line(true, true, false), line(true, false, false));
        assert_ne!(line(true, true, false), line(true, true, true));
    }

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
