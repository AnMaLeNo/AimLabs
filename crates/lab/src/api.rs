//! Ce que l'interface et le labo s'échangent. Le front reçoit ces types en TypeScript (`web/src/api/types.ts`).
//!
//! | | |
//! |---|---|
//! | `GET /api/lab` | [`LabInfo`] |
//! | `GET /api/live` (WebSocket) | une suite de [`LiveMessage`] ; à l'ouverture, un de chaque sorte (sauf `runSaved` et `sessionSaved`, qui ne sont pas des états mais des évènements) |
//! | `GET /api/vision` (WebSocket) | ce que voit le programme : une image JPEG et ses dessins, voir [`VisionMeta`] |
//! | `POST /api/game` | une `GameCommand` ; 409 et [`Refusal`] si le jeu ne peut pas |
//! | `POST /api/bench/plan` | reçoit une `BenchConfig`, rend son `BenchPlan` ; 422 et [`Refusal`] si elle ne peut pas se jouer. Il n'y a pas besoin de jeu |
//! | `POST /api/bots/{id}/start`, `POST /api/bots/stop` | lance un programme (un seul à la fois), l'arrête ; répond quand c'est fait |
//! | `GET /api/runs` | `RunSummary[]`, les plus récents d'abord |
//! | `GET /api/runs/{id}`, `DELETE /api/runs/{id}` | `Run` |
//! | `GET /api/sessions` | `SessionSummary[]`, les plus récentes d'abord |
//! | `GET /api/sessions/{id}`, `DELETE /api/sessions/{id}` | `BehaviorReport` ; 409 pour supprimer une partie de la référence |
//! | `GET /api/reference`, `PUT /api/reference` | `Reference` ; `PUT` reçoit [`ReferenceChoice`] |
//! | `GET /api/detector` | [`DetectorOverview`] |
//! | `POST /api/detector/training`, `DELETE /api/detector/training` | lance ([`TrainingRequest`]) ou arrête un entraînement, ou efface l'échec du dernier |
//! | `DELETE /api/detector/models/{id}` | |
//! | `GET /?code=…` | depuis une autre machine : pose un témoin et ramène à `/` ; sans lui, tout répond 401 |
//!
//! Une demande sans réponse à donner rend 204. Toute erreur est un [`Refusal`] en JSON, avec un code HTTP qui dit de
//! quelle sorte : 401 il faut le code, 403 la demande vient d'ailleurs que de l'interface, 404 cela n'existe pas, 409 pas
//! maintenant, 422 la demande n'a pas de sens.

use aimlabs_core::behavior::SessionSummary;
use aimlabs_core::bot::DrawnShape;
use aimlabs_core::control::GameSnapshot;
use aimlabs_core::run::RunSummary;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct LabInfo {
    pub version: String,
    /// La page est affichée dans la fenêtre du jeu.
    pub embedded: bool,
    pub agents: Vec<AgentInfo>,
    pub weapons: Vec<WeaponInfo>,
    /// Où sont gardés les résultats, les parties et les modèles.
    pub data_dir: String,
    /// Où ouvrir l'interface depuis une autre machine, code compris. Vide si ce n'est pas permis.
    pub remote_urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct AgentInfo {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct WeaponInfo {
    pub slug: String,
    pub name: String,
    /// Elle tire tant que le bouton est tenu.
    pub automatic: bool,
    pub shots_per_second: f32,
    /// Jusqu'où elle touche, en mètres, si ce n'est pas une arme à feu : une épreuve la refuse.
    pub reach: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
#[expect(clippy::large_enum_variant, reason = "un message est écrit en JSON aussitôt fait, il ne voyage pas")]
pub enum LiveMessage {
    /// Le labo lui-même : à l'ouverture, puis quand ses adresses changent, donc quand on l'ouvre ou qu'on le ferme au
    /// réseau.
    Lab {
        info: LabInfo,
    },
    /// Dix fois par seconde. `null` : aucun jeu n'est ouvert, le labo ne montre que ce qui est gardé.
    Game {
        snapshot: Option<GameSnapshot>,
    },
    /// À chaque changement.
    Bots {
        programs: Vec<BotProgram>,
    },
    /// Les lignes nouvelles ; `reset` : le journal repart de zéro.
    BotLog {
        reset: bool,
        lines: Vec<LogLine>,
    },
    /// Un résultat vient d'être enregistré.
    RunSaved {
        run: RunSummary,
    },
    /// Une partie vient d'être gardée, ou ce qu'en dit la liste a changé : sa note, sa place dans la référence.
    SessionSaved {
        session: SessionSummary,
    },
    Detector {
        overview: DetectorOverview,
    },
}

/// Un programme de visée que le labo sait lancer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct BotProgram {
    pub id: String,
    pub name: String,
    pub description: String,
    pub state: BotProgramState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum BotProgramState {
    Stopped,
    /// Il se compile.
    Building,
    Running,
    /// Il s'est arrêté tout seul sur une erreur, ou n'a pas pu être lancé. `code` absent : tué par le système, ou jamais
    /// lancé.
    Failed {
        code: Option<i32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct LogLine {
    pub from: LogSource,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum LogSource {
    Lab,
    Output,
    Error,
}

/// En tête de chaque message binaire de `/api/vision` : sa longueur (`u32` petit-boutiste), lui en JSON, puis le JPEG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct VisionMeta {
    pub width: u32,
    pub height: u32,
    pub armed: bool,
    pub shapes: Vec<DrawnShape>,
}

/// Les parties qui font la référence humaine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct ReferenceChoice {
    pub sessions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct DetectorOverview {
    pub models: Vec<ModelInfo>,
    pub training: Option<TrainingStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct ModelInfo {
    pub id: String,
    #[ts(type = "number")]
    pub created_at: u64,
    /// Livré avec le jeu : il ne se supprime pas.
    pub builtin: bool,
    /// Millions de paramètres.
    pub parameters: f32,
    pub steps: u32,
    pub evaluation: Vec<EvaluationRow>,
}

/// La justesse d'un modèle à une distance, sur des images qu'il n'a jamais vues.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct EvaluationRow {
    pub from_metres: f32,
    pub to_metres: f32,
    /// Part des personnes trouvées.
    pub found: f32,
    /// Écart médian sur le centre de la tête, en pixels.
    pub head_error: f32,
    /// Réticule sur la tête : part des images où le modèle le dit.
    pub head_recall: f32,
    /// Réticule hors de la tête : part des images où le modèle dit à tort qu'il est dessus.
    pub head_false: f32,
    /// Les deux mêmes parts, pour le corps entier.
    pub body_recall: f32,
    pub body_false: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct TrainingRequest {
    pub name: String,
    pub steps: u32,
    /// Modèle dont on part. Absent : de zéro.
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct TrainingStatus {
    pub request: TrainingRequest,
    pub step: u32,
    pub steps_per_second: f32,
    /// L'erreur au fil des pas : `[pas, erreur]`.
    pub loss: Vec<[f32; 2]>,
    pub evaluation: Vec<EvaluationRow>,
    pub failure: Option<String>,
}

/// Pourquoi une demande est refusée, en une phrase à montrer telle quelle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct Refusal {
    pub message: String,
}
