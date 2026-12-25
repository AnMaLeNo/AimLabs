//! « Situations de partie » : un joueur simulé bouge la vue, le programme n'a qu'à tirer au bon moment.
//!
//! Tous les essais sont tirés au sort d'avance, à partir de la graine : la même suite pour tout le monde.

use std::collections::VecDeque;

use glam::Vec3;

use super::runner::{Program, Tally};
use super::trial::{Look, Observation, Route, Struck, Trial};
use super::{
    AimHeight, AxisCrossing, BenchResult, Case, Headline, HeadlineUnit, ShotTimes, SituationTrial, SituationsConfig,
    SituationsResult, TimeOrigin, Variant,
};
use crate::arena::Arena;
use crate::chance::Chance;
use crate::control::BenchStep;
use crate::pilot::{Order, Pace, Pilot, smooth_step};
use crate::player::EYE_HEIGHT;
use crate::shape::Shape;
use crate::view::angles_of;

/// Distance des murs, en mètres : la normale, et celle des situations « loin ».
const NEAR: f32 = 12.0;
const FAR: f32 = 30.0;
/// De combien une cible à découvert est en avant des murs, en mètres.
const IN_FRONT: f32 = 1.5;
/// Angle entre le réticule et l'autre personne quand elle est « loin », en degrés.
const FAR_APART: f32 = 35.0;
/// Hauteur que regarde le joueur qui attend, au milieu des murs, en mètres.
const RESTING_EYES: f32 = 1.35;

/// Un balayage part et finit à tant de degrés de la cible.
const SWEEP_SIDE: f64 = 25.0;
const SWEEP_SPEEDS: [f64; 4] = [60.0, 150.0, 300.0, 600.0];
/// Vitesses avant la cible et sur elle, en °/s ; la main change de vitesse sur les derniers degrés avant la cible.
const RAMPS: [(f64, f64); 8] = [
    (200.0, 200.0),
    (100.0, 300.0),
    (300.0, 100.0),
    (200.0, 400.0),
    (400.0, 200.0),
    (150.0, 600.0),
    (600.0, 150.0),
    (300.0, 300.0),
];
const RAMP_DEGREES: f64 = 10.0;
/// Amplitude du coup de souris en degrés, et part de sa durée à laquelle il croise la cible.
const THROUGH: [(f64, f64); 6] = [(30.0, 0.3), (30.0, 0.5), (30.0, 0.7), (60.0, 0.3), (60.0, 0.5), (60.0, 0.7)];

/// Secondes observées après la fin d'un geste, et laissées entre deux essais.
const AFTERWARDS: f64 = 0.3;
const BETWEEN: f64 = 0.4;

#[derive(Debug)]
pub(super) struct Situations {
    ahead: VecDeque<Planned>,
    done: Vec<SituationTrial>,
}

#[derive(Debug, Clone)]
struct Planned {
    case: Case,
    variant: Variant,
    trial: Trial,
    /// Demi-largeur du torse vue du joueur, en degrés.
    half_width: f64,
}

impl Situations {
    pub fn new(config: &SituationsConfig, shape: &Shape) -> Self {
        let mut chance = Chance::new(u64::from(config.seed));
        let chest = shape.aim_point(AimHeight::Chest).y;
        let torso = Torso { chest, half_width: shape.core_half_width(chest) };
        let ahead = config
            .cases
            .iter()
            .flat_map(|case| (0..config.trials).map(move |number| (*case, number)))
            .map(|(case, number)| draw(case, number, torso, &mut chance))
            .collect();
        Self { ahead, done: Vec::new() }
    }
}

impl Program for Situations {
    fn next(&mut self) -> Option<Trial> {
        self.ahead.front().map(|planned| planned.trial.clone())
    }

    fn record(&mut self, _: &Trial, seen: &Observation) {
        let Some(planned) = self.ahead.pop_front() else { return };
        let hit = seen.first_hit();
        let until_hit = |from: Option<f64>| Some(((hit?.0 - from?) * 1e3).max(0.0) as f32);
        let count = |what: Struck| seen.shots.iter().filter(|shot| shot.hit == what).count() as u32;
        let crosses = matches!(planned.case, Case::Sweep | Case::SweepRamp | Case::FlickThrough);
        self.done.push(SituationTrial {
            case: planned.case,
            variant: planned.variant,
            success: matches!(seen.shots.first(), Some(shot) if matches!(shot.hit, Struck::Target(_))),
            hit: hit.map(|(_, zone)| zone),
            seen_to_hit_ms: until_hit(seen.seen_at),
            on_to_hit_ms: until_hit(seen.reached_at()),
            shots: seen.shots.len() as u32,
            missed: count(Struck::Nobody),
            missed_ms: missed(seen),
            wrong_target: count(Struck::SomeoneElse),
            crossing: seen.axis.filter(|_| crosses).map(|(at, speed)| AxisCrossing {
                speed: speed as f32,
                half_width_ms: (planned.half_width / speed * 1e3) as f32,
                shot_error_ms: seen
                    .shots
                    .iter()
                    .map(|shot| ((shot.at - at) * 1e3) as f32)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs())),
            }),
        });
    }

    fn tally(&self) -> Tally {
        Tally { done: self.done.len() as u32, succeeded: self.done.iter().filter(|trial| trial.success).count() as u32 }
    }

    fn remaining(&self, rearming: f64) -> f64 {
        self.ahead.iter().map(|planned| planned.trial.seconds(rearming)).sum()
    }

    fn result(&self) -> (BenchResult, Headline) {
        let tally = self.tally();
        let share = f64::from(tally.succeeded) / f64::from(tally.done.max(1));
        let result = SituationsResult { trials: self.done.clone() };
        (BenchResult::Situations(result), Headline { value: share, unit: HeadlineUnit::Share })
    }
}

/// L'instant des balles qui n'ont touché personne, compté comme les autres délais de l'essai.
fn missed(seen: &Observation) -> ShotTimes {
    let (since, zero) = match (seen.reached_at(), seen.seen_at) {
        (Some(reached_at), _) => (TimeOrigin::OnTarget, reached_at),
        (None, Some(seen_at)) => (TimeOrigin::Seen, seen_at),
        (None, None) => (TimeOrigin::Signal, seen.signal),
    };
    let lost = seen.shots.iter().filter(|shot| shot.hit == Struck::Nobody);
    ShotTimes { since, at: lost.map(|shot| ((shot.at - zero) * 1e3) as f32).collect() }
}

/// Le torse de la cible : la hauteur de sa poitrine, et sa demi-largeur là, en mètres.
#[derive(Debug, Clone, Copy)]
struct Torso {
    chest: f32,
    half_width: f32,
}

/// Tire au sort un essai de cette situation.
fn draw(case: Case, number: u32, torso: Torso, chance: &mut Chance) -> Planned {
    let arena = Arena { distance: if matches!(case, Case::PeekFar | Case::FlickFar) { FAR } else { NEAR } };
    let trial =
        Trial { arena: Some(arena), rest: BETWEEN, ..Trial::new(BenchStep::Situation { case, trial: number + 1 }) };
    let mut ground = Ground { arena, chest: torso.chest, chance };
    let (variant, trial) = match case {
        Case::FlickSide | Case::FlickFar => ground.aside(trial),
        Case::PeekHeld | Case::PeekFar | Case::PeekOtherFar | Case::PeekOtherNear => ground.out_of_a_wall(case, trial),
        Case::CrossHeld => ground.across_a_gap(trial),
        Case::Sweep | Case::SweepRamp | Case::FlickThrough => ground.swept(Swing::of(case, number as usize), trial),
    };
    let half_width = torso.half_width / -ground.open();
    Planned { case, variant, trial, half_width: f64::from(half_width.atan().to_degrees()) }
}

/// Le terrain des situations : l'arène, et une cible dont la poitrine est à cette hauteur.
struct Ground<'a> {
    arena: Arena,
    chest: f32,
    chance: &'a mut Chance,
}

impl Ground<'_> {
    /// La profondeur (Z) où se tient quelqu'un à découvert, devant les murs.
    fn open(&self) -> f32 {
        -(self.arena.distance - IN_FRONT)
    }

    /// Un endroit de la ligne derrière les murs.
    fn on_lane(&self, x: f32) -> Vec3 {
        Vec3::new(x, 0.0, self.arena.lane())
    }

    /// La cible apparaît sur le côté, à découvert ; le joueur réagit et donne un coup de souris dessus.
    fn aside(&mut self, trial: Trial) -> (Variant, Trial) {
        let degrees = self.chance.side() * self.chance.between(14.0, 30.0);
        let place = Vec3::new(degrees.to_radians().tan() as f32 * -self.open(), 0.0, self.open());
        let trial = Trial {
            look: held(Vec3::new(0.0, RESTING_EYES, -self.arena.distance)),
            wait: self.chance.between(0.8, 1.6),
            route: Route::Places(vec![(0.0, place)]),
            gesture: Some((Pilot::reaction(self.chance), Order::Flick)),
            watch: 1.3,
            ..trial
        };
        (Variant::Angle { degrees: degrees as f32 }, trial)
    }

    /// Le réticule attend à l'endroit où la cible s'arrêtera en sortant de derrière un mur.
    fn out_of_a_wall(&mut self, case: Case, trial: Trial) -> (Variant, Trial) {
        let edge = self.chance.pick(&self.arena.edges());
        let (hidden, stop) = (self.on_lane(edge.hidden()), self.on_lane(edge.out(0.5)));
        let bystander = match case {
            // À découvert, loin du réticule mais encore à l'écran, du côté du milieu.
            Case::PeekOtherFar => {
                let angle = (stop.x / -stop.z).atan() - stop.x.signum() * FAR_APART.to_radians();
                Some(Vec3::new(angle.tan() * -self.open(), 0.0, self.open()))
            }
            // Un mètre plus loin que l'endroit où la cible s'arrête, et un peu derrière.
            Case::PeekOtherNear => Some(self.on_lane(edge.out(1.5)) - Vec3::Z * 0.7),
            _ => None,
        };
        let speed = self.chance.between(4.0, 9.0);
        let (route, seconds) = walk(hidden, stop, speed);
        let trial = Trial {
            look: held(stop.with_y(self.chest)),
            before: Some(hidden),
            bystander,
            wait: self.chance.between(0.9, 1.6),
            route,
            watch: seconds + 1.0,
            ..trial
        };
        (Variant::TargetSpeed { speed: speed as f32 }, trial)
    }

    /// Le réticule attend dans un passage, un demi-mètre après le bord d'où vient la cible.
    fn across_a_gap(&mut self, trial: Trial) -> (Variant, Trial) {
        let mut edges = self.chance.pick(&self.arena.gaps());
        if self.chance.side() < 0.0 {
            edges.reverse();
        }
        let [from, to] = edges.map(|edge| self.on_lane(edge.hidden()));
        let speed = self.chance.between(4.0, 8.0);
        let (route, seconds) = walk(from, to, speed);
        let trial = Trial {
            look: held(self.on_lane(edges[0].out(0.5)).with_y(self.chest)),
            before: Some(from),
            wait: self.chance.between(0.9, 1.6),
            route,
            watch: seconds + AFTERWARDS,
            ..trial
        };
        (Variant::TargetSpeed { speed: speed as f32 }, trial)
    }

    /// La cible est là depuis un moment ; la vue la traverse d'un geste.
    fn swept(&mut self, swing: Swing, trial: Trial) -> (Variant, Trial) {
        let place = Vec3::new(self.chance.between(-2.0, 2.0) as f32, 0.0, self.open());
        let side = self.chance.side();
        let (yaw, pitch) = angles_to(place.with_y(self.chest));
        let trial = Trial {
            // Pour la croiser en allant à droite, la vue part de sa gauche (lacet plus grand).
            look: Look::Toward { yaw: yaw + side * swing.lead.to_radians(), pitch, hand: Order::Rest },
            before: Some(place),
            wait: self.chance.between(1.0, 1.5),
            gesture: Some((0.0, Order::Gesture { right: side * swing.degrees, pace: swing.pace })),
            watch: swing.pace.duration(swing.degrees) + AFTERWARDS,
            perfect_shot: Some(swing.crossing),
            ..trial
        };
        (swing.variant, trial)
    }
}

/// Un geste qui traverse la cible. Ceux d'une même situation suivent une liste : chacun revient à son tour.
struct Swing {
    variant: Variant,
    /// Degrés parcourus en tout, et avant d'être sur l'axe de la cible.
    degrees: f64,
    lead: f64,
    /// Secondes pour arriver sur cet axe.
    crossing: f64,
    pace: Pace,
}

impl Swing {
    fn of(case: Case, turn: usize) -> Self {
        if case == Case::FlickThrough {
            let (degrees, at) = THROUGH[turn % THROUGH.len()];
            let seconds = 0.10 + 0.0045 * degrees;
            return Self {
                variant: Variant::Through { degrees: degrees as f32, at: at as f32 },
                degrees,
                lead: degrees * smooth_step(at),
                crossing: at * seconds,
                pace: Pace::Flick { seconds },
            };
        }
        let steady = SWEEP_SPEEDS[turn % SWEEP_SPEEDS.len()];
        let (before, after) = if case == Case::Sweep { (steady, steady) } else { RAMPS[turn % RAMPS.len()] };
        let pace = Pace::Ramp { before, lead: SWEEP_SIDE - RAMP_DEGREES, ramp: RAMP_DEGREES, after };
        Self {
            variant: Variant::ViewSpeed { before: before as f32, on_target: after as f32 },
            degrees: 2.0 * SWEEP_SIDE,
            lead: SWEEP_SIDE,
            crossing: pace.duration(SWEEP_SIDE),
            pace,
        }
    }
}

/// Le joueur a déjà le réticule sur ce point, et l'y garde.
fn held(point: Vec3) -> Look {
    let (yaw, pitch) = angles_to(point);
    Look::Toward { yaw, pitch, hand: Order::Hold(point) }
}

/// Le lacet et le tangage qui, du départ, mettent le réticule sur ce point.
fn angles_to(point: Vec3) -> (f64, f64) {
    let (yaw, pitch) = angles_of(point - Vec3::Y * EYE_HEIGHT);
    (f64::from(yaw), f64::from(pitch))
}

/// Un trajet en ligne droite, et sa durée en secondes.
fn walk(from: Vec3, to: Vec3, speed: f64) -> (Route, f64) {
    let seconds = f64::from(from.distance(to)) / speed;
    (Route::Places(vec![(0.0, from), (seconds, to)]), seconds)
}
