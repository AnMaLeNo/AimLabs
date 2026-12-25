//! « Visée » : la cible apparaît loin du réticule, il faut y amener la vue et tirer ; puis la suivre quand elle change de
//! sens sans prévenir.

use std::collections::VecDeque;

use super::runner::{Program, Tally};
use super::trial::{Moment, Observation, Route, Trial};
use super::{Acquisition, AimConfig, AimResult, BenchResult, Headline, HeadlineUnit, Tracking};
use crate::chance::Chance;
use crate::control::BenchStep;
use crate::pilot::Order;

/// Écart au réticule d'une cible qui apparaît, en degrés.
const ANGLES: (f64, f64) = (5.0, 35.0);
/// Secondes que reste une cible qu'on ne touche pas.
const EXPOSURE: f64 = 2.0;
const REST: f64 = 0.25;

/// Secondes laissées pour rejoindre la cible avant de mesurer le suivi.
const JOINING: f64 = 1.5;
/// Durée d'une course entre deux changements de sens, en secondes.
const RUN: (f64, f64) = (0.3, 1.2);
/// Un suivi reste dans ce secteur, et à moins de tant de mètres sur le côté.
const TRACK_DEGREES: f64 = 20.0;
const TRACK_METRES: f64 = 4.0;

#[derive(Debug)]
pub(super) struct Aim {
    ahead: VecDeque<Trial>,
    seconds: f64,
    result: AimResult,
    total: usize,
}

impl Aim {
    /// `hand` : le geste du jeu quand il passe l'épreuve lui-même.
    pub fn new(config: &AimConfig, hand: Option<Order>) -> Self {
        let mut chance = Chance::new(u64::from(config.seed));
        let gesture = hand.map(|order| (0.0, order));

        // Les écarts couvrent tout l'intervalle à parts égales, les distances reviennent autant l'une que l'autre.
        let count = config.acquisitions as usize;
        let (nearest, farthest) = ANGLES;
        let step = (farthest - nearest) / count.max(1) as f64;
        let mut angles: Vec<f64> =
            (0..count).map(|index| nearest + step * (index as f64 + chance.between(0.0, 1.0))).collect();
        let mut distances: Vec<f32> = config.distances.iter().copied().cycle().take(count).collect();
        chance.shuffle(&mut angles);
        chance.shuffle(&mut distances);
        let acquisitions = angles.into_iter().zip(distances).enumerate().map(|(index, (degrees, distance))| Trial {
            wait: chance.between(0.6, 1.4),
            route: Route::FromReticle {
                degrees: chance.side() * degrees,
                distance: f64::from(distance),
                sideways: vec![(0.0, 0.0)],
            },
            gesture,
            watch: EXPOSURE,
            until_hit: true,
            rest: REST,
            ..Trial::new(BenchStep::Acquisition { trial: index as u32 + 1 })
        });
        let mut ahead: VecDeque<Trial> = acquisitions.collect();

        // Toutes les vitesses à la même distance, pour qu'elles se comparent.
        let mut distances = config.distances.clone();
        distances.sort_by(f32::total_cmp);
        let distance = distances[distances.len() / 2];
        let watch = JOINING + f64::from(config.tracking_seconds);
        ahead.extend(config.tracking_speeds.iter().map(|speed| Trial {
            wait: 1.0,
            route: Route::FromReticle {
                degrees: 0.0,
                distance: f64::from(distance),
                sideways: runs(f64::from(*speed), f64::from(distance), watch, &mut chance),
            },
            gesture,
            watch,
            rest: REST,
            ..Trial::new(BenchStep::Tracking { speed: *speed, distance })
        }));
        Self { total: ahead.len(), ahead, seconds: f64::from(config.tracking_seconds), result: AimResult::default() }
    }
}

impl Program for Aim {
    fn next(&mut self) -> Option<Trial> {
        self.ahead.front().cloned()
    }

    fn record(&mut self, trial: &Trial, seen: &Observation) {
        self.ahead.pop_front();
        let since_signal = |instant: f64| ((instant - seen.signal) * 1e3) as f32;
        match (&trial.step, &trial.route) {
            (BenchStep::Tracking { speed, distance }, _) => {
                let from = seen.signal + JOINING;
                let measured = Moment { from, to: from + self.seconds };
                let on_target: f64 = seen.on_target.iter().map(|moment| overlap(*moment, measured)).sum();
                let errors: Vec<f64> =
                    seen.errors.iter().filter(|(at, _)| *at >= from).map(|(_, error)| *error).collect();
                self.result.tracking.push(Tracking {
                    speed: *speed,
                    distance: *distance,
                    on_target: (on_target / self.seconds) as f32,
                    mean_error: (errors.iter().sum::<f64>() / errors.len().max(1) as f64) as f32,
                });
            }
            (_, Route::FromReticle { distance, .. }) => {
                let hit = seen.first_hit();
                self.result.acquisitions.push(Acquisition {
                    angle: seen.angle as f32,
                    distance: *distance as f32,
                    reach_ms: seen.reached_at().map(since_signal),
                    hit_ms: hit.map(|(at, _)| since_signal(at)),
                    hit: hit.map(|(_, zone)| zone),
                    shots: seen.shots.len() as u32,
                });
            }
            _ => {}
        }
    }

    fn tally(&self) -> Tally {
        let AimResult { acquisitions, tracking } = &self.result;
        let hit = acquisitions.iter().filter(|trial| trial.hit.is_some()).count();
        let followed = tracking.iter().filter(|trial| trial.on_target >= 0.5).count();
        Tally {
            done: (acquisitions.len() + tracking.len()) as u32,
            succeeded: (hit + followed) as u32,
            total: self.total as u32,
            remaining: self.ahead.iter().map(Trial::seconds).sum(),
        }
    }

    /// Deux parts de temps, à égalité : celle dont on prive une cible qui apparaît (tout, si elle est touchée aussitôt ;
    /// rien, si elle ne l'est pas), et celle qu'on passe sur une cible qu'on suit. Compter seulement les cibles touchées
    /// donnerait le même score à qui met une demi-seconde et à qui met deux secondes.
    fn result(&self) -> (BenchResult, Headline) {
        let AimResult { acquisitions, tracking } = &self.result;
        let denied = |trial: &Acquisition| trial.hit_ms.map_or(0.0, |hit| 1.0 - f64::from(hit) / (EXPOSURE * 1e3));
        let mean = |sum: f64, count: usize| (count > 0).then_some(sum / count as f64);
        let parts = [
            mean(acquisitions.iter().map(denied).sum(), acquisitions.len()),
            mean(tracking.iter().map(|trial| f64::from(trial.on_target)).sum(), tracking.len()),
        ];
        let known: Vec<f64> = parts.into_iter().flatten().collect();
        let value = known.iter().sum::<f64>() / known.len().max(1) as f64;
        (BenchResult::Aim(self.result.clone()), Headline { value, unit: HeadlineUnit::Share })
    }
}

/// Des allers et retours à vitesse constante, qui changent de sens à des instants tirés au sort.
fn runs(speed: f64, distance: f64, seconds: f64, chance: &mut Chance) -> Vec<(f64, f32)> {
    let widest = (distance * TRACK_DEGREES.to_radians().tan()).min(TRACK_METRES);
    let (mut at, mut place, mut side) = (0.0, 0.0, chance.side());
    let mut stops = vec![(at, 0.0)];
    while at < seconds {
        let run = chance.between(RUN.0, RUN.1);
        let next = (place + side * speed * run).clamp(-widest, widest);
        at += (next - place).abs() / speed;
        place = next;
        side = -side;
        stops.push((at, place as f32));
    }
    stops
}

fn overlap(a: Moment, b: Moment) -> f64 {
    (a.to.min(b.to) - a.from.max(b.from)).max(0.0)
}
