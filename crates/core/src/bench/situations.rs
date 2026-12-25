//! « Situations de partie » : un joueur simulé bouge la vue, le programme n'a qu'à tirer au bon moment.
//!
//! Tous les essais sont tirés au sort d'avance, à partir de la graine : la même suite pour tout le monde.

use std::collections::VecDeque;

use glam::Vec3;

use super::runner::{Program, Tally};
use super::trial::{Look, Observation, Route, Struck, Trial};
use super::{
    AimHeight, AxisCrossing, BenchResult, Case, Headline, HeadlineUnit, SituationTrial, SituationsConfig,
    SituationsResult, Variant,
};
use crate::arena::{Arena, Edge};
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
        let ahead = config
            .cases
            .iter()
            .flat_map(|case| (0..config.trials).map(move |number| (*case, number)))
            .map(|(case, number)| plan(case, number, shape, &mut chance))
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
        Tally {
            done: self.done.len() as u32,
            succeeded: self.done.iter().filter(|trial| trial.success).count() as u32,
            total: (self.done.len() + self.ahead.len()) as u32,
            remaining: self.ahead.iter().map(|planned| planned.trial.seconds()).sum(),
        }
    }

    fn result(&self) -> (BenchResult, Headline) {
        let tally = self.tally();
        let share = f64::from(tally.succeeded) / f64::from(tally.done.max(1));
        let result = SituationsResult { trials: self.done.clone() };
        (BenchResult::Situations(result), Headline { value: share, unit: HeadlineUnit::Share })
    }
}

/// Tire au sort un essai de cette situation. Ce qui varie d'un essai à l'autre suit une liste : chaque valeur revient à
/// son tour.
fn plan(case: Case, number: u32, shape: &Shape, chance: &mut Chance) -> Planned {
    let arena = Arena { distance: if matches!(case, Case::PeekFar | Case::FlickFar) { FAR } else { NEAR } };
    let chest = shape.aim_point(AimHeight::Chest).y;
    let open = -(arena.distance - IN_FRONT);
    let looking = |point: Vec3, hand: Order| {
        let (yaw, pitch) = angles_of(point - Vec3::Y * EYE_HEIGHT);
        Look::Toward { yaw: f64::from(yaw), pitch: f64::from(pitch), hand }
    };
    let holding = |x: f32, y: f32, z: f32| looking(Vec3::new(x, y, z), Order::Hold(Vec3::new(x, y, z)));
    let walk = |from: Vec3, to: Vec3, speed: f64| {
        let seconds = f64::from(from.distance(to)) / speed;
        (Route::Places(vec![(0.0, from), (seconds, to)]), seconds)
    };
    let step = BenchStep::Situation { case, trial: number + 1 };
    let trial = Trial { arena: Some(arena), rest: BETWEEN, ..Trial::new(step) };

    let (variant, trial) = match case {
        Case::FlickSide | Case::FlickFar => {
            let degrees = chance.side() * chance.between(14.0, 30.0);
            let place = Vec3::new(degrees.to_radians().tan() as f32 * -open, 0.0, open);
            let trial = Trial {
                look: holding(0.0, RESTING_EYES, -arena.distance),
                wait: chance.between(0.8, 1.6),
                route: Route::Places(vec![(0.0, place)]),
                gesture: Some((Pilot::reaction(chance), Order::Flick)),
                watch: 1.3,
                ..trial
            };
            (Variant::Angle { degrees: degrees as f32 }, trial)
        }
        Case::PeekHeld | Case::PeekFar | Case::PeekOtherFar | Case::PeekOtherNear => {
            let edge: Edge = chance.pick(&arena.edges());
            let on_lane = |x: f32| Vec3::new(x, 0.0, arena.lane());
            let (hidden, stop) = (on_lane(edge.hidden()), on_lane(edge.out(0.5)));
            let speed = chance.between(4.0, 9.0);
            let (route, seconds) = walk(hidden, stop, speed);
            let trial = Trial {
                look: holding(stop.x, chest, stop.z),
                before: Some(hidden),
                bystander: match case {
                    // À découvert, loin du réticule mais encore à l'écran, du côté du milieu.
                    Case::PeekOtherFar => {
                        let angle = (stop.x / -stop.z).atan() - stop.x.signum() * FAR_APART.to_radians();
                        Some(Vec3::new(angle.tan() * -open, 0.0, open))
                    }
                    // Un mètre plus loin que l'endroit où la cible s'arrête, et un peu derrière.
                    Case::PeekOtherNear => Some(Vec3::new(edge.out(1.5), 0.0, arena.lane() - 0.7)),
                    _ => None,
                },
                wait: chance.between(0.9, 1.6),
                route,
                watch: seconds + 1.0,
                ..trial
            };
            (Variant::TargetSpeed { speed: speed as f32 }, trial)
        }
        Case::CrossHeld => {
            let [mut from, mut to] = chance.pick(&arena.gaps());
            if chance.side() < 0.0 {
                (from, to) = (to, from);
            }
            let on_lane = |x: f32| Vec3::new(x, 0.0, arena.lane());
            let speed = chance.between(4.0, 8.0);
            let (route, seconds) = walk(on_lane(from.hidden()), on_lane(to.hidden()), speed);
            let trial = Trial {
                look: holding(from.out(0.5), chest, arena.lane()),
                before: Some(on_lane(from.hidden())),
                wait: chance.between(0.9, 1.6),
                route,
                watch: seconds + AFTERWARDS,
                ..trial
            };
            (Variant::TargetSpeed { speed: speed as f32 }, trial)
        }
        Case::Sweep | Case::SweepRamp | Case::FlickThrough => {
            let turn = number as usize;
            // Le réticule est sur l'axe de la cible après `start` degrés, à l'instant `crossing`.
            let (variant, degrees, start, crossing, pace) = match case {
                Case::FlickThrough => {
                    let (degrees, at) = THROUGH[turn % THROUGH.len()];
                    let seconds = 0.10 + 0.0045 * degrees;
                    let variant = Variant::Through { degrees: degrees as f32, at: at as f32 };
                    (variant, degrees, degrees * smooth_step(at), at * seconds, Pace::Flick { seconds })
                }
                _ => {
                    let steady = SWEEP_SPEEDS[turn % SWEEP_SPEEDS.len()];
                    let (before, after) =
                        if case == Case::Sweep { (steady, steady) } else { RAMPS[turn % RAMPS.len()] };
                    let pace = Pace::Ramp { before, lead: SWEEP_SIDE - RAMP_DEGREES, ramp: RAMP_DEGREES, after };
                    let variant = Variant::ViewSpeed { before: before as f32, on_target: after as f32 };
                    (variant, 2.0 * SWEEP_SIDE, SWEEP_SIDE, pace.duration(SWEEP_SIDE), pace)
                }
            };
            let place = Vec3::new(chance.between(-2.0, 2.0) as f32, 0.0, open);
            let side = chance.side();
            let (yaw, pitch) = angles_of(place.with_y(chest) - Vec3::Y * EYE_HEIGHT);
            // Pour croiser la cible en allant à droite, la vue part de sa gauche (lacet plus grand).
            let yaw = f64::from(yaw) + side * start.to_radians();
            let trial = Trial {
                look: Look::Toward { yaw, pitch: f64::from(pitch), hand: Order::Rest },
                before: Some(place),
                wait: chance.between(1.0, 1.5),
                gesture: Some((0.0, Order::Gesture { right: side * degrees, pace })),
                watch: pace.duration(degrees) + AFTERWARDS,
                perfect_shot: Some(crossing),
                ..trial
            };
            (variant, trial)
        }
    };
    let depth = f64::from(-open);
    let half_width = (f64::from(shape.core_half_width(chest)) / depth).atan().to_degrees();
    Planned { case, variant, trial, half_width }
}
