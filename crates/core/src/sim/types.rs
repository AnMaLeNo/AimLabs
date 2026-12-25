//! Ce que le jeu et la simulation s'échangent à chaque pas.

use glam::{Vec2, Vec3};

use crate::bench::{BenchOutcome, Interruption};
use crate::bot::TimedCommand;
use crate::hit::Zone;
use crate::scene::Hit;

/// Ce qui s'est passé depuis le pas précédent.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// Secondes depuis le lancement du jeu.
    pub now: f64,
    /// Points de souris reçus pendant le pas, vers la droite et vers le bas. La vue les parcourt à vitesse constante.
    pub mouse: Vec2,
    /// Les touches tenues à l'instant `now`, jusqu'au pas suivant.
    pub held: Held,
    /// Les touches enfoncées pendant le pas, même déjà relâchées. Elles comptent à l'instant `now`.
    pub pressed: Pressed,
    /// Les décisions du programme de visée, chacune à son instant de réception.
    pub commands: &'a [TimedCommand],
}

/// Les touches tenues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub sprint: bool,
    pub fire: bool,
    /// Arme le programme de visée tant qu'elle est tenue, qu'il soit armé ou non par ailleurs.
    pub assist: bool,
}

/// Les touches qui viennent d'être enfoncées.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pressed {
    pub fire: bool,
    pub jump: bool,
    pub reload: bool,
}

/// Ce qu'un pas a produit.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Le numéro de l'image qui montrera l'état du monde à la fin du pas.
    pub frame: u64,
    /// La cible sous le réticule à la fin du pas, et la partie du corps.
    pub on_target: Option<(usize, Zone)>,
    /// Ce qui s'est passé, dans l'ordre.
    pub events: Vec<Event>,
}

/// Ce qui fait du bruit, s'affiche ou s'enregistre. Les instants sont ceux de l'horloge du jeu.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Shot(Shot),
    /// Une cible est abattue.
    Down {
        at: f64,
        target: usize,
    },
    /// Une cible abattue se relève.
    Up {
        at: f64,
        target: usize,
    },
    /// L'arme se recharge ; elle ne tire pas pendant ce temps.
    Reload {
        at: f64,
    },
    /// Une épreuve est finie, ou a été arrêtée après avoir mesuré quelque chose.
    BenchFinished(Box<BenchOutcome>),
    /// Une épreuve a été arrêtée avant d'avoir rien mesuré.
    BenchAborted(Interruption),
}

/// Une balle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub at: f64,
    pub by: Shooter,
    /// De l'œil…
    pub from: Vec3,
    /// … à ce qu'elle a rencontré, ou au bout de sa portée.
    pub to: Vec3,
    pub hit: Hit,
}

/// Qui a décidé d'un tir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shooter {
    /// Une personne, avec le bouton.
    Player,
    /// Le programme de visée, ou le jeu quand il passe lui-même une épreuve.
    Bot,
}

/// Les commandes du programme connecté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommandCount {
    pub received: u32,
    /// Celles que les règles, l'assistance désarmée ou l'épreuve en cours ont empêchées.
    pub refused: u32,
}

/// Pourquoi une demande ne peut pas être suivie : une phrase à montrer telle quelle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("Une épreuve est en cours : arrête-la d'abord.")]
    BenchRunning,
    #[error("{0}")]
    Invalid(String),
}
