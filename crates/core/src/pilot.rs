//! Le joueur simulé : il bouge la vue comme une main sur une souris, en points entiers envoyés mille fois par seconde, et
//! par le même chemin qu'une vraie. Il ne tire jamais : c'est l'affaire de ce qu'on mesure.

use std::f64::consts::{PI, TAU};

use glam::{DVec2, Vec2, Vec3};

use crate::chance::Chance;
use crate::player::wrapped;
use crate::view::View;

/// Une souris de jeu envoie son mouvement toutes les millisecondes.
pub(crate) const REPORT: f64 = 0.001;

const DEGREE: f64 = PI / 180.0;

/// Constante de temps, en secondes, avec laquelle la main rejoint le point qu'elle tient.
const HOLD_LAG: f64 = 0.10;

/// Ce qui distingue une main d'une autre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Hand {
    /// Erreur de visée d'un coup de souris, en degrés (écart type en largeur, en hauteur).
    aim_error: DVec2,
    /// Tremblement, en degrés.
    tremor: f64,
    /// Retard, en secondes, avec lequel elle suit une cible.
    track_lag: f64,
    /// Durée d'un coup de souris : tant de secondes, et tant par degré.
    flick_base: f64,
    flick_per_degree: f64,
}

impl Hand {
    pub const PERSON: Self = Self {
        aim_error: DVec2::new(0.25, 0.2),
        tremor: 0.02,
        track_lag: 0.06,
        flick_base: 0.10,
        flick_per_degree: 0.0045,
    };

    /// Deux fois plus rapide, et sûre d'elle : ce qu'une épreuve permet au mieux à une main.
    pub const FAST: Self =
        Self { aim_error: DVec2::ZERO, tremor: 0.0, track_lag: 0.02, flick_base: 0.05, flick_per_degree: 0.002_25 };
}

/// Ce que la main est en train de faire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Order {
    Rest,
    /// Garder le réticule sur un point.
    Hold(Vec3),
    /// Amener le réticule sur la cible d'un coup de souris, puis la suivre.
    Flick,
    /// Parcourir un angle vers la droite (en degrés, négatif vers la gauche), à un rythme décidé d'avance.
    Gesture {
        right: f64,
        pace: Pace,
    },
}

/// L'avancée d'un geste dans le temps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pace {
    /// `before` °/s pendant `lead` degrés ; puis une accélération constante, sur `ramp` degrés, jusqu'à `after` °/s.
    Ramp { before: f64, lead: f64, ramp: f64, after: f64 },
    /// Le départ et l'arrivée en douceur d'un geste humain (secousse minimale).
    Flick { seconds: f64 },
}

impl Pace {
    /// Degrés parcourus `elapsed` secondes après le départ, sur `total`.
    fn travelled(&self, elapsed: f64, total: f64) -> f64 {
        let walked = match *self {
            Self::Ramp { before, lead, ramp, after } => {
                let (steady, changing) = (lead / before, 2.0 * ramp / (before + after));
                if elapsed < steady {
                    before * elapsed
                } else if elapsed < steady + changing {
                    let since = elapsed - steady;
                    lead + before * since + (after - before) / changing * since * since / 2.0
                } else {
                    lead + ramp + after * (elapsed - steady - changing)
                }
            }
            Self::Flick { seconds } => total * smooth_step(elapsed / seconds),
        };
        walked.min(total)
    }

    /// Secondes pour parcourir `total` degrés.
    pub fn duration(&self, total: f64) -> f64 {
        match *self {
            Self::Ramp { before, lead, ramp, after } => {
                lead / before + 2.0 * ramp / (before + after) + (total - lead - ramp) / after
            }
            Self::Flick { seconds } => seconds,
        }
    }
}

/// Part du chemin faite à cette part du temps par un geste à secousse minimale.
pub(crate) fn smooth_step(part: f64) -> f64 {
    let part = part.clamp(0.0, 1.0);
    part * part * part * (10.0 - 15.0 * part + 6.0 * part * part)
}

#[derive(Debug, Clone)]
pub(crate) struct Pilot {
    hand: Hand,
    chance: Chance,
    order: Order,
    /// Quand le geste a commencé, et où regardait alors la vue (lacet, tangage).
    since: f64,
    from: DVec2,
    /// Durée du coup de souris en cours, et l'écart qu'il laisse au milieu de la cible.
    flick_seconds: f64,
    miss: DVec2,
    /// Le chemin déjà demandé à la main depuis le début du geste, en radians.
    done: DVec2,
    /// Ce qui ne fait pas encore un point entier, en radians.
    unsent: DVec2,
    phase: DVec2,
}

impl Pilot {
    pub fn new(hand: Hand, mut chance: Chance) -> Self {
        let phase = DVec2::new(chance.between(0.0, TAU), chance.between(0.0, TAU));
        Self {
            hand,
            chance,
            order: Order::Rest,
            since: 0.0,
            from: DVec2::ZERO,
            flick_seconds: 0.0,
            miss: DVec2::ZERO,
            done: DVec2::ZERO,
            unsent: DVec2::ZERO,
            phase,
        }
    }

    /// Temps que met une personne à réagir à ce qu'elle voit apparaître, en secondes.
    pub fn reaction(chance: &mut Chance) -> f64 {
        chance.normal(0.25, 0.04).clamp(0.17, 0.45)
    }

    /// La vue vient d'être posée ailleurs : ce qui restait à envoyer n'a plus de sens.
    pub fn settle(&mut self) {
        self.unsent = DVec2::ZERO;
    }

    pub fn obey(&mut self, order: Order, now: f64, view: View, target: Vec3) {
        self.order = order;
        self.since = now;
        self.from = DVec2::new(f64::from(view.yaw), f64::from(view.pitch));
        self.done = DVec2::ZERO;
        if order == Order::Flick {
            let error = self.hand.aim_error;
            self.miss = DVec2::new(self.chance.normal(0.0, error.x), self.chance.normal(0.0, error.y)) * DEGREE;
            let degrees = offset(view, target).length() / DEGREE;
            let pace = self.chance.between(0.9, 1.1);
            self.flick_seconds = (self.hand.flick_base + self.hand.flick_per_degree * degrees) * pace;
        }
    }

    /// La main bouge.
    pub fn moving(&self) -> bool {
        self.order != Order::Rest
    }

    /// Ce que la main a parcouru sans que la souris l'ait encore dit, vers la gauche et vers le haut, en radians.
    pub fn unsent(&self) -> DVec2 {
        self.unsent
    }

    /// Les points de souris envoyés à cet instant : vers la droite, vers le bas. `target` : le point visé sur la cible.
    pub fn report(&mut self, now: f64, view: View, target: Vec3, degrees_per_count: f32) -> Vec2 {
        let elapsed = now - self.since;
        let turn = match self.order {
            Order::Rest => DVec2::ZERO,
            Order::Hold(point) => (offset(view, point) + self.tremor(now)) * closing(HOLD_LAG),
            Order::Flick if elapsed <= self.flick_seconds + REPORT => {
                // Le geste est lancé : la main ne corrige en route ni le recul, ni un programme qui tourne la vue.
                let (yaw, pitch) = view.angles_to(target);
                let way = DVec2::new(wrapped(f64::from(yaw) - self.from.x), f64::from(pitch) - self.from.y);
                (way + self.miss) * smooth_step(elapsed / self.flick_seconds) - self.done
            }
            Order::Flick => (offset(view, target) + self.miss + self.tremor(now)) * closing(self.hand.track_lag),
            Order::Gesture { right, pace } => {
                let way = -right.signum() * pace.travelled(elapsed, right.abs()) * DEGREE;
                DVec2::new(way - self.done.x, 0.0)
            }
        };
        self.done += turn;
        self.unsent += turn;
        // Une sensibilité nulle ne bouge pas la vue ; elle ne doit pas non plus donner une infinité de points.
        let count = f64::from(degrees_per_count).max(1e-6) * DEGREE;
        let counts = (self.unsent / count).round();
        self.unsent -= counts * count;
        -counts.as_vec2()
    }

    fn tremor(&self, now: f64) -> DVec2 {
        DVec2::new((now * 7.3 + self.phase.x).sin(), (now * 5.1 + self.phase.y).sin()) * self.hand.tremor * DEGREE
    }
}

/// Part d'un écart comblée d'un envoi au suivant, quand la main le rattrape avec ce retard.
fn closing(lag: f64) -> f64 {
    1.0 - (-REPORT / lag).exp()
}

/// Ce dont il faut tourner (lacet, tangage) pour mettre le réticule sur ce point, en radians.
pub(crate) fn offset(view: View, point: Vec3) -> DVec2 {
    let (yaw, pitch) = view.angles_to(point);
    DVec2::new(wrapped(f64::from(yaw - view.yaw)), f64::from(pitch - view.pitch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::counts_to_turn;

    const DEGREES_PER_COUNT: f32 = 0.07;
    /// Un point à dix mètres, vingt degrés à droite.
    const TARGET: Vec3 = Vec3::new(3.42, 0.0, -9.397);

    /// Fait suivre un ordre pendant `seconds` ; rend le lacet et le tangage en degrés, à chaque envoi.
    fn follow(hand: Hand, order: Order, seconds: f64, seed: u64) -> Vec<(f64, f64)> {
        let mut pilot = Pilot::new(hand, Chance::new(seed));
        let mut view = View::new(Vec3::ZERO, 0.0, 0.0);
        pilot.obey(order, 0.0, view, TARGET);
        (1..=(seconds / REPORT) as u32)
            .map(|number| {
                let counts = pilot.report(f64::from(number) * REPORT, view, TARGET, DEGREES_PER_COUNT);
                assert_eq!(counts, counts.round(), "une souris n'envoie que des points entiers");
                let turn = counts_to_turn(counts, DEGREES_PER_COUNT);
                view = View::new(view.eye, view.yaw + turn.x as f32, view.pitch + turn.y as f32);
                (f64::from(view.yaw).to_degrees(), f64::from(view.pitch).to_degrees())
            })
            .collect()
    }

    #[test]
    fn a_flick_starts_and_ends_gently_and_lands_near_the_middle() {
        let landings: Vec<f64> = (0..200)
            .map(|seed| {
                let path = follow(Hand::PERSON, Order::Flick, 0.5, seed);
                let speed = |from: usize| (path[from].0 - path[from + 20].0) / 0.02;
                assert!(speed(0) < 20.0 && speed(85) > 100.0, "{} puis {} °/s", speed(0), speed(85));
                path[499].0 + 20.0
            })
            .collect();
        let spread = (landings.iter().map(|error| error * error).sum::<f64>() / 200.0).sqrt();
        assert!((0.2..0.3).contains(&spread), "un quart de degré d'erreur, pas {spread}");
        let sure = follow(Hand::FAST, Order::Flick, 0.5, 1);
        assert!((sure[499].0 + 20.0).abs() < f64::from(DEGREES_PER_COUNT));
    }

    #[test]
    fn a_ramp_changes_speed_just_before_the_target() {
        let pace = Pace::Ramp { before: 100.0, lead: 15.0, ramp: 10.0, after: 300.0 };
        let path = follow(Hand::PERSON, Order::Gesture { right: 50.0, pace }, pace.duration(50.0) + 0.05, 1);
        let at = |seconds: f64| -path[(seconds / REPORT) as usize - 1].0;
        // 15° à 100°/s, puis 10° en accélérant de 100 à 300 (50 ms), puis 25° à 300°/s.
        for (seconds, degrees) in [(0.1, 10.0), (0.15, 15.0), (0.2, 25.0), (0.25, 40.0), (0.3, 50.0)] {
            assert!((at(seconds) - degrees).abs() < 0.4, "à {seconds} s : {}", at(seconds));
        }
        assert!((path[path.len() - 1].0 + 50.0).abs() < 0.04, "elle s'arrête où il faut");
    }

    #[test]
    fn a_held_point_is_kept_with_a_slight_tremor() {
        let path = follow(Hand::PERSON, Order::Hold(TARGET), 3.0, 1);
        let kept = &path[1000..];
        assert!(kept.iter().all(|(yaw, pitch)| (yaw + 20.0).abs() < 0.08 && pitch.abs() < 0.08));
        assert!(kept.iter().any(|place| *place != kept[0]), "une main n'est jamais tout à fait immobile");
    }

    #[test]
    fn reactions_are_those_of_a_person() {
        let mut chance = Chance::new(1);
        let mut delays: Vec<f64> = (0..5000).map(|_| Pilot::reaction(&mut chance)).collect();
        delays.sort_by(f64::total_cmp);
        assert!((delays[2500] - 0.25).abs() < 0.003);
        assert!((delays[4207] - delays[793] - 0.08).abs() < 0.006, "deux écarts types de 40 ms");
        assert!(delays[0] >= 0.17 && delays[4999] <= 0.45);
    }
}
