//! Le jeu : la boucle, la fenêtre, les entrées, l'image donnée au bot, ce que le joueur voit par-dessus.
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
mod pace;
mod play;
mod window;
#[cfg(test)]
mod witness;

use std::collections::BTreeMap;
use std::io;
use std::ops::ControlFlow;

use aimlabs_assets::Catalog;
use aimlabs_core::bench::{BenchConfig, BenchPlayer, Interruption};
use aimlabs_core::params::ParamValue;
use aimlabs_core::run::Run;
use aimlabs_core::settings::Settings;
use aimlabs_lab::{Lab, Served};

use engine::{Drawn, Engine};
use play::Play;

pub use engine::FrameTimes;

/// Ce que la ligne de commande demande au jeu.
pub struct GameOptions {
    pub surface: Surface,
    /// Les réglages au départ : ceux que le labo a gardés, avec ce que la ligne de commande y change.
    pub settings: Settings,
    /// Les personnages et les armes.
    pub catalog: Catalog,
    /// Où les bots se connectent. Zéro : un port libre.
    pub bot_port: u16,
    /// Où répond l'interface. Absent : le jeu ne la montre pas.
    pub interface: Option<Served>,
    /// Un bot à lancer avec le jeu : le nom de son dossier. Le labo l'arrête quand le jeu se ferme.
    pub bot: Option<String>,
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

/// Une épreuve demandée au lancement.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub bench: BenchConfig,
    /// Qui la passe. Un bot se fait attendre aussi longtemps qu'il le faut.
    pub player: BenchPlayer,
    /// Des réglages imposés au bot qui la passe, quel que soit son nom et où qu'il tourne. Ils ne se gardent pas ; ceux
    /// qu'on ne cite pas sont ceux que la personne lui a choisis. Un réglage qu'il n'a pas arrête tout.
    pub params: BTreeMap<String, ParamValue>,
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error(transparent)]
    Models(#[from] aimlabs_assets::Error),
    #[error("{0}")]
    Bridge(io::Error),
    #[error("aucune carte graphique ne convient au jeu : {0}")]
    Graphics(String),
    #[error("la carte graphique refuse les images du jeu : {0}")]
    Refused(String),
    #[error("la carte graphique est pleine : ferme ce qui l'occupe, ou joue dans une fenêtre plus petite")]
    GraphicsFull,
    #[error("la carte graphique ne répond plus : relance le jeu, et mets son pilote à jour si cela recommence")]
    GraphicsLost,
    #[error("la fenêtre du jeu n'a pas pu s'ouvrir : {0}")]
    Window(String),
    #[error("le système refuse un fil de plus au jeu : {0}")]
    Thread(io::Error),
    #[error("le bot ne démarre pas : {0}")]
    Bot(String),
    #[error("l'épreuve ne peut pas commencer : {0}")]
    Trial(String),
    #[error("l'épreuve s'est arrêtée avant d'avoir rien mesuré : {0}")]
    Unmeasured(Interruption),
}

/// Joue, jusqu'à ce que la personne quitte ou que l'épreuve demandée soit finie. Rend le résultat de celle-ci ; rien si la
/// personne y a mis fin avant qu'elle ait rien mesuré.
///
/// À appeler du fil principal : macOS n'ouvre pas de fenêtre ailleurs.
pub fn run(lab: &Lab, options: GameOptions) -> Result<Option<Run>, GameError> {
    match options.surface {
        Surface::Window => window::run(lab, options),
        Surface::Offscreen { size } => offscreen::run(lab, options, size),
    }
}

/// Une image, de ce qui est arrivé depuis la précédente à ce que la carte graphique dessine. La fenêtre et le jeu hors
/// écran ne diffèrent que par ce qui vient après.
fn next_image(play: &mut Play, engine: &mut Engine) -> Result<Option<Drawn>, GameError> {
    if let Some((figure, neutral)) = play.approached()
        && let Some(shape) = engine.posed_shape(figure, &neutral)
    {
        play.set_shape(figure, shape);
    }
    play.hear_scene(engine.readiness());
    let shown = play.step(engine.size());
    if play.take_retry() {
        engine.retry();
    }
    engine.draw(shown)
}
