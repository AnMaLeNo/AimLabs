//! Le jeu : la boucle, la fenêtre, les entrées, l'image donnée au programme de visée, ce que le joueur voit par-dessus.
//! Ce qui décide est dans `aimlabs-core`, ce qui dessine la partie dans `aimlabs-scene`.
//!
//! Une image, dans l'ordre : les entrées et les commandes du programme, un pas de simulation, le rendu dans une texture à
//! la taille de l'écran, la découpe pour le programme, puis, si l'écran veut bien d'une image, le HUD par-dessus. Le
//! programme n'attend donc jamais ni le HUD ni l'écran.

mod clock;
mod display;
mod engine;
mod hud;
mod offscreen;
mod play;
mod window;
#[cfg(test)]
mod witness;

use std::io;
use std::ops::ControlFlow;

use aimlabs_core::bench::BenchConfig;
use aimlabs_core::roster::Roster;
use aimlabs_core::run::Run;
use aimlabs_core::settings::Settings;
use aimlabs_lab::{Lab, Served};

pub use engine::FrameTimes;

/// Ce que la ligne de commande demande au jeu.
pub struct GameOptions {
    pub surface: Surface,
    /// Les réglages au départ : ceux que le labo a gardés, avec ce que la ligne de commande y change.
    pub settings: Settings,
    pub roster: Roster,
    /// Où les programmes de visée se connectent. Zéro : un port libre.
    pub bot_port: u16,
    /// Où répond l'interface. Absent : le jeu ne la montre pas.
    pub interface: Option<Served>,
    /// Une épreuve à passer tout de suite ; le jeu se ferme ensuite.
    pub trial: Option<Trial>,
    /// Apprend les instants de chaque image finie, et ferme le jeu quand il en a vu assez : de quoi le mesurer.
    pub watch: Option<Watch>,
}

pub type Watch = Box<dyn FnMut(FrameTimes) -> ControlFlow<()>>;

/// Où le jeu montre ce qu'il dessine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Window,
    /// Nulle part, aussi vite que possible, pour un écran de cette taille.
    Offscreen {
        size: [u32; 2],
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub bench: BenchConfig,
    /// Le jeu la passe lui-même : c'est le plafond de l'épreuve.
    pub oracle: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("{0}")]
    Bridge(io::Error),
    #[error("aucune carte graphique ne convient au jeu : {0}")]
    Graphics(String),
    #[error("la carte graphique ne répond plus : relance le jeu, et mets son pilote à jour si cela recommence")]
    GraphicsLost,
    #[error("la fenêtre du jeu n'a pas pu s'ouvrir : {0}")]
    Window(String),
    #[error("le système refuse un fil de plus au jeu : {0}")]
    Thread(io::Error),
    #[error("l'épreuve ne peut pas commencer : {0}")]
    Trial(String),
}

/// Joue, jusqu'à ce que la personne quitte ou que l'épreuve demandée soit finie. Rend le résultat de celle-ci, si elle a
/// mesuré quelque chose.
///
/// À appeler du fil principal : macOS n'ouvre pas de fenêtre ailleurs.
pub fn run(lab: &Lab, options: GameOptions) -> Result<Option<Run>, GameError> {
    match options.surface {
        Surface::Window => window::run(lab, options),
        Surface::Offscreen { size } => offscreen::run(lab, options, size),
    }
}
