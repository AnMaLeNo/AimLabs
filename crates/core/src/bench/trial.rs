//! Un essai, décrit comme une donnée : ce qu'on place, combien on attend, ce qui se passe alors, ce qu'on en a vu.
//! Les épreuves n'écrivent que des essais ; [`super::runner`] les joue tous de la même façon.

use glam::Vec3;

use crate::arena::Arena;
use crate::control::BenchStep;
use crate::hit::Zone;
use crate::pilot::Order;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Trial {
    /// Ce que l'interface montre pendant l'essai.
    pub step: BenchStep,
    /// Les murs, s'il y en a.
    pub arena: Option<Arena>,
    pub look: Look,
    /// Où la cible attend, visible ou derrière un mur. Rien : elle n'est pas encore là.
    pub before: Option<Vec3>,
    /// Une autre personne, à découvert pendant tout l'essai.
    pub bystander: Option<Vec3>,
    /// Secondes d'attente avant le signal.
    pub wait: f64,
    /// Ce que fait la cible au signal.
    pub route: Route,
    /// Le geste du joueur simulé, tant de secondes après le signal.
    pub gesture: Option<(f64, Order)>,
    /// Le jeu pose la vue sur la cible au signal, et l'y tient : c'est lui qui passe l'épreuve.
    pub glued: bool,
    /// Secondes pendant lesquelles on observe, à partir du signal.
    pub watch: f64,
    /// On cesse d'observer dès que la cible est touchée.
    pub until_hit: bool,
    /// Secondes laissées ensuite aux décisions en route : elles comptent encore pour cet essai.
    pub rest: f64,
    /// Quand le jeu passe l'épreuve lui-même : l'instant de son tir, après le signal. Rien : dès que le réticule arrive
    /// sur la cible.
    pub perfect_shot: Option<f64>,
}

/// Où regarde le joueur quand l'essai commence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Look {
    /// Là où il l'a laissée.
    Free,
    /// Dans cette direction (lacet, tangage, en radians), et la main fait ensuite ceci.
    Toward { yaw: f64, pitch: f64, hand: Order },
    /// Dans cette direction, sans plus pouvoir en bouger.
    Locked { yaw: f64, pitch: f64 },
}

/// Où va la cible à partir du signal : des lieux et leurs instants, en secondes après lui.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Route {
    Places(Vec<(f64, Vec3)>),
    /// À cette distance, à tant de degrés du réticule tel qu'il est au signal (positif à droite). Les pas sont des
    /// écarts sur le côté, en mètres.
    FromReticle {
        degrees: f64,
        distance: f64,
        sideways: Vec<(f64, f32)>,
    },
}

impl Trial {
    /// Un essai où il ne se passe rien, à compléter.
    pub fn new(step: BenchStep) -> Self {
        Self {
            step,
            arena: None,
            look: Look::Free,
            before: None,
            bystander: None,
            wait: 0.0,
            route: Route::Places(Vec::new()),
            gesture: None,
            glued: false,
            watch: 0.0,
            until_hit: false,
            rest: 0.0,
            perfect_shot: None,
        }
    }

    /// Durée prévue, en secondes, avec une arme qui se réarme en tant de secondes : l'essai suivant attend qu'elle le soit.
    pub fn seconds(&self, rearming: f64) -> f64 {
        let hit = self.perfect_shot.unwrap_or(LIKELY_HIT);
        let watch = if self.until_hit { self.watch.min(hit) } else { self.watch };
        self.wait + (watch + self.rest).max(hit + rearming)
    }
}

/// Secondes au bout desquelles une cible qui apparaît est touchée, quand on ne sait pas qui joue : un programme en met une
/// fraction, une personne un peu plus.
const LIKELY_HIT: f64 = 0.6;

/// Ce qu'on a vu d'un essai. Les instants sont ceux de l'horloge du jeu.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Observation {
    /// L'instant du signal, et la fin de ce qu'on observe.
    pub signal: f64,
    pub over: f64,
    /// Écart entre le réticule et la cible au signal, en degrés.
    pub angle: f64,
    /// Depuis quand la cible est en vue.
    pub seen_at: Option<f64>,
    /// Les moments où le réticule était sur elle.
    pub on_target: Vec<Moment>,
    pub shots: Vec<Bullet>,
    /// Les images signalées par le programme.
    pub marks: Vec<Mark>,
    /// Le passage du réticule sur l'axe du corps : l'instant, et la vitesse de la vue en °/s.
    pub axis: Option<(f64, f64)>,
    /// Écart horizontal entre le réticule et l'axe du corps, en degrés, relevé à intervalles réguliers.
    pub errors: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Moment {
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bullet {
    pub at: f64,
    /// La partie de la cible qu'elle a touchée.
    pub hit: Option<Zone>,
}

/// Une image que le programme a signalée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mark {
    /// L'instant de ce qu'elle montrait.
    pub shown_at: f64,
    /// La cible y était bien sous le réticule.
    pub right: bool,
    pub received_at: f64,
}

impl Observation {
    /// L'arrivée du réticule sur la cible après le signal, ou le signal s'il y était déjà.
    pub fn reached_at(&self) -> Option<f64> {
        let after = |moment: &&Moment| moment.from >= self.signal || moment.to > self.signal;
        self.on_target.iter().find(after).map(|moment| moment.from.max(self.signal))
    }

    /// La première balle qui a touché la cible.
    pub fn first_hit(&self) -> Option<(f64, Zone)> {
        self.shots.iter().find_map(|shot| Some((shot.at, shot.hit?)))
    }
}
