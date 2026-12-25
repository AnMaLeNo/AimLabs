//! Les réglages : ce que l'interface change, que le jeu applique tout de suite et que le disque garde.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::params::ParamValue;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Settings {
    pub stage: Stage,
    pub range: RangeSettings,
    pub arena: ArenaSettings,
    pub loadout: Loadout,
    pub rules: Rules,
    pub controls: Controls,
    pub display: Display,
    pub network: Network,
    pub recording: bool,
    /// Les valeurs choisies pour chaque bot, par nom de bot puis par paramètre.
    pub bot_params: BTreeMap<String, BTreeMap<String, ParamValue>>,
    /// Où était la fenêtre du jeu quand il s'est fermé. Le jeu seul s'en sert.
    pub window: Option<WindowPlace>,
}

/// Les terrains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Stage {
    /// Tous les personnages en ligne, toutes les armes au sol.
    Showcase,
    /// Une cible qui suit un trajet connu.
    #[default]
    Range,
    /// Des murs, et une cible qui en sort à des moments imprévisibles.
    Arena,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct RangeSettings {
    /// Personnage qui sert de cible.
    pub target: String,
    pub path: Path,
    /// Longueur du trajet (ligne), côté (carré) ou rayon (cercle), en mètres.
    pub size: f32,
    /// Vitesse le long du trajet, en m/s.
    pub speed: f32,
    /// Du joueur au centre du trajet, en mètres.
    pub distance: f32,
}

impl Default for RangeSettings {
    fn default() -> Self {
        Self { target: "jett".into(), path: Path::Line, size: 4.0, speed: 2.0, distance: 10.0 }
    }
}

/// Le trajet de la cible au stand de tir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Path {
    Still,
    #[default]
    Line,
    Square,
    Circle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct ArenaSettings {
    pub target: String,
    /// Les façons d'apparaître tirées au sort. Vide : toutes.
    pub acts: Vec<Act>,
    /// Du joueur aux murs, en mètres.
    pub distance: f32,
    /// La même suite d'apparitions à chaque partie. Absent : différente à chaque fois.
    pub seed: Option<u32>,
}

impl Default for ArenaSettings {
    fn default() -> Self {
        Self { target: "jett".into(), acts: Vec::new(), distance: 12.0, seed: None }
    }
}

/// Une façon d'apparaître dans l'arène.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Act {
    /// Sort de derrière un mur, reste un instant, y retourne.
    Peek,
    /// Traverse le passage entre deux murs.
    Cross,
    /// Apparaît d'un coup à découvert, puis disparaît.
    PopUp,
}

impl Act {
    pub const ALL: [Self; 3] = [Self::Peek, Self::Cross, Self::PopUp];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Loadout {
    /// Personnage dont on voit les bras.
    pub agent: String,
    pub weapon: String,
}

impl Default for Loadout {
    fn default() -> Self {
        Self { agent: "jett".into(), weapon: "classic".into() }
    }
}

/// Ce qu'un programme de visée a le droit de faire et de savoir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Rules {
    /// Il peut tourner la vue.
    pub look: bool,
    /// Il peut tirer.
    pub fire: bool,
    pub vision: VisionLimit,
    /// Le jeu lui dit où sont les cibles : pour mettre au point un programme, jamais pour comparer des résultats.
    pub truth: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self { look: true, fire: true, vision: VisionLimit::Native, truth: false }
    }
}

/// La finesse de l'image donnée aux programmes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum VisionLimit {
    /// Les pixels du joueur.
    #[default]
    Native,
    /// L'écran ramené à 360 lignes.
    Low,
    /// L'écran ramené à 180 lignes.
    Tiny,
}

impl VisionLimit {
    /// Nombre de lignes de l'écran tel que le programme le voit.
    pub fn lines(self, view_height: u32) -> u32 {
        match self {
            Self::Native => view_height,
            Self::Low => view_height.min(360),
            Self::Tiny => view_height.min(180),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Controls {
    /// Multiplicateur : la vue tourne de 0,07° × cette valeur par point de souris.
    pub sensitivity: f32,
    pub bindings: Bindings,
}

/// Rotation de la vue par point de souris quand la sensibilité vaut 1, en degrés.
pub const DEGREES_PER_COUNT: f32 = 0.07;

impl Default for Controls {
    fn default() -> Self {
        Self { sensitivity: 1.0, bindings: Bindings::default() }
    }
}

impl Controls {
    pub fn degrees_per_count(&self) -> f32 {
        DEGREES_PER_COUNT * self.sensitivity
    }
}

/// Ce que le joueur peut commander au clavier ou à la souris. Échap ouvre toujours l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Action {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sprint,
    Fire,
    Reload,
    Inspect,
    ResetTargets,
    /// Arme ou désarme le programme de visée.
    AssistToggle,
    /// L'arme tant que la touche est tenue.
    AssistHold,
}

/// Les touches de chaque action. Une touche porte son nom du web (`KeyW`, `Space`, `CapsLock`…, sa place sur le
/// clavier et non la lettre imprimée), un bouton de souris `MouseLeft`, `MouseRight`, `MouseMiddle`, `MouseBack`
/// ou `MouseForward`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(export_to = "types.ts")]
pub struct Bindings(pub BTreeMap<Action, Vec<String>>);

impl Default for Bindings {
    fn default() -> Self {
        let binding = |action, keys: &[&str]| (action, keys.iter().map(|key| (*key).to_owned()).collect());
        Self(BTreeMap::from([
            binding(Action::Forward, &["KeyW"]),
            binding(Action::Back, &["KeyS"]),
            binding(Action::Left, &["KeyA"]),
            binding(Action::Right, &["KeyD"]),
            binding(Action::Jump, &["Space"]),
            binding(Action::Sprint, &["ShiftLeft"]),
            binding(Action::Fire, &["MouseLeft"]),
            binding(Action::Reload, &["KeyR"]),
            binding(Action::Inspect, &["KeyF"]),
            binding(Action::ResetTargets, &["KeyT"]),
            binding(Action::AssistToggle, &["CapsLock"]),
            binding(Action::AssistHold, &["AltLeft"]),
        ]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Display {
    pub fullscreen: bool,
    pub vsync: bool,
    /// Images par seconde au plus. Absent : aucune limite.
    pub max_fps: Option<u32>,
    pub crosshair: Crosshair,
}

/// La place d'une fenêtre sur le bureau, dans l'unité du système : des points sous macOS, des pixels ailleurs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct WindowPlace {
    /// Son coin en haut à gauche. Absent quand le système ne le dit pas, comme Wayland.
    pub corner: Option<[i32; 2]>,
    /// Largeur et hauteur de ce qu'elle montre, sans sa barre de titre.
    pub size: [u32; 2],
}

/// Le réticule du joueur. Il n'est jamais dans l'image donnée aux programmes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum Crosshair {
    #[default]
    Cross,
    Dot,
    Circle,
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export_to = "types.ts")]
pub struct Network {
    /// Un programme lancé sur une autre machine du réseau peut se connecter au jeu.
    pub remote_bots: bool,
    /// L'interface peut être ouverte depuis une autre machine, avec le code affiché par le jeu.
    pub remote_lab: bool,
}
