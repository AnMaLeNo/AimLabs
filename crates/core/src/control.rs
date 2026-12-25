//! Ce que l'interface (et la ligne de commande) demandent au jeu, et ce que le jeu montre de lui-même.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::bench::BenchConfig;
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
    /// Remet les cibles debout et les compteurs à zéro.
    Reset,
    /// Arme ou désarme le programme de visée.
    Arm(bool),
    SetBotParam {
        id: String,
        value: ParamValue,
    },
    /// Remet les paramètres du programme connecté à leurs valeurs d'origine.
    ResetBotParams,
    StartBench {
        bench: BenchConfig,
        oracle: bool,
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
    /// Taille de l'image du joueur, en pixels.
    pub view: [u32; 2],
    /// Champ vertical de la vue, en degrés : [`crate::view::VERTICAL_FOV_DEGREES`].
    pub vertical_fov: f32,
    pub gpu: String,
    pub fps: f32,
    pub stats: Stats,
    pub bot: Option<BotSnapshot>,
    pub bench: Option<BenchSnapshot>,
    /// Durée de la partie en cours d'enregistrement, en secondes.
    pub recording: Option<f32>,
    /// Où un programme lancé sur une autre machine doit se connecter (`192.168.1.10:7777`), si c'est permis.
    pub bot_addresses: Vec<String>,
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

/// Le programme de visée connecté.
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
    pub values: std::collections::BTreeMap<String, ParamValue>,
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
    /// Le programme n'est pas encore connecté.
    WaitingForBot,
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
