//! Ce que l'interface (et la ligne de commande) demandent au jeu, et ce que le jeu montre de lui-même.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::bench::{BenchConfig, BenchPlayer, Interruption};
use crate::params::{ParamSpec, ParamValue};
use crate::run::Latency;
use crate::settings::{ArenaSettings, Controls, Display, Loadout, Network, RangeSettings, Rules, Settings, Stage};

/// Une demande au jeu. Chaque section des réglages se remplace entière.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "do", content = "with", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum GameCommand {
    /// Ferme l'interface et rend la souris au jeu.
    Resume,
    Pause,
    Quit,
    SetStage(Stage),
    SetRange(RangeSettings),
    SetArena(ArenaSettings),
    SetLoadout(Loadout),
    SetRules(Rules),
    SetControls(Controls),
    SetDisplay(Display),
    SetNetwork(Network),
    SetRecording(bool),
    /// Ramène le joueur au départ, relève les cibles et remet les compteurs à zéro.
    Reset,
    /// Arme ou désarme le bot.
    Arm(bool),
    SetBotParam {
        id: String,
        value: ParamValue,
    },
    /// Remet les paramètres du bot connecté à leurs valeurs d'origine.
    ResetBotParams,
    /// Celui qui doit la passer n'est pas toujours là : elle commence quand il y est, et que ses modèles sont chargés.
    StartBench {
        bench: BenchConfig,
        player: BenchPlayer,
    },
    StopBench,
}

/// L'état du jeu, envoyé à l'interface plusieurs fois par seconde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct GameSnapshot {
    pub settings: Settings,
    pub playing: bool,
    /// Où est le joueur.
    pub place: Place,
    /// Taille de l'image du joueur, en pixels.
    pub view: [u32; 2],
    /// Champ vertical de la vue, en degrés : [`crate::view::VERTICAL_FOV_DEGREES`].
    pub vertical_fov: f32,
    /// Ce qu'écrit seule chaque touche du clavier de cette machine, par son nom du web : `KeyW` donne « z » sur un clavier
    /// français. Il y manque celles que le système ne dit pas.
    pub keyboard: BTreeMap<String, String>,
    pub gpu: String,
    pub fps: f32,
    /// Personne ne joue et aucun bot ne regarde : le jeu se repose à 60 images par seconde. Cette cadence ne dit rien de ce
    /// dont il est capable.
    pub resting: bool,
    pub stats: Stats,
    pub bot: Option<BotSnapshot>,
    pub bench: Option<BenchSnapshot>,
    /// La dernière épreuve lancée, si elle s'est arrêtée avant la fin. Rien dès qu'une autre commence.
    pub stopped: Option<StoppedBench>,
    /// Durée de la partie en cours d'enregistrement, en secondes. Rien tant que personne n'a tiré ni bougé la souris : une
    /// telle partie ne se garde pas.
    pub recording: Option<f32>,
    /// Où un bot lancé sur une autre machine doit se connecter (`192.168.1.10:7777`), si c'est permis.
    pub bot_addresses: Vec<String>,
}

/// Où est le joueur, vu de dessus. Au départ tout est à zéro, et il regarde vers les `z` négatifs.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Place {
    /// Mètres vers la droite.
    pub x: f32,
    /// Mètres vers l'arrière.
    pub z: f32,
    /// Où il regarde, en degrés : positif vers la gauche.
    pub yaw: f32,
}

/// Une épreuve arrêtée avant la fin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct StoppedBench {
    /// Secondes depuis 1970.
    #[ts(type = "number")]
    pub at: u64,
    pub bench: BenchConfig,
    pub player: BenchPlayer,
    pub why: Interruption,
    /// Le résultat partiel qui en est gardé. Rien si elle n'avait encore rien mesuré.
    pub run: Option<String>,
}

/// Les compteurs de la partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Stats {
    pub shots: u32,
    pub hits: u32,
    pub headshots: u32,
    pub kills: u32,
}

/// Le bot connecté.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct BotSnapshot {
    pub name: String,
    pub version: String,
    /// Le nom de la machine où il tourne.
    pub host: String,
    pub remote: bool,
    pub armed: bool,
    /// Largeur et hauteur du carré d'écran qu'il regarde, puis de l'image qu'il reçoit.
    pub region: [u32; 2],
    pub image: [u32; 2],
    pub params: Vec<ParamSpec>,
    pub values: BTreeMap<String, ParamValue>,
    /// Images reçues par seconde.
    pub frames_per_second: f32,
    pub latency: Option<Latency>,
    pub commands: u32,
    /// Commandes que les règles ont refusées.
    pub refused: u32,
}

/// L'épreuve en cours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct BenchSnapshot {
    pub bench: BenchConfig,
    /// Qui la passe.
    pub player: BenchPlayer,
    /// De 0 à 1.
    pub progress: f32,
    pub remaining_seconds: Option<f32>,
    pub step: BenchStep,
    pub done: u32,
    pub succeeded: u32,
}

/// Où en est l'épreuve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BenchStep {
    /// Le bot n'est pas encore connecté.
    WaitingForBot,
    /// Les modèles qu'elle montre se chargent : avant, elle ne montrerait que des mannequins.
    Loading,
    /// Quelques secondes pour que tout se stabilise.
    Settling,
    Crossing {
        height: crate::bench::AimHeight,
        distance: f32,
        speed: f32,
    },
    Situation {
        case: crate::bench::Case,
        /// À partir de 1.
        trial: u32,
    },
    Acquisition {
        /// À partir de 1.
        trial: u32,
    },
    Tracking {
        speed: f32,
        distance: f32,
    },
}
