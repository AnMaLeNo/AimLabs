//! « Traversée » : la vue est figée, la cible passe et repasse sous le réticule.

use std::sync::Arc;

use glam::Vec3;

use super::limit::LimitSearch;
use super::runner::{Program, Tally};
use super::trial::{Look, Mark, Observation, Route, Struck, Trial};
use super::{
    AimHeight, BenchResult, CrossingConfig, CrossingPass, CrossingResult, CrossingSeries, CrossingShot, CrossingSpeeds,
    CrossingSuccess, Headline, HeadlineUnit, Span,
};
use crate::control::BenchStep;
use crate::motion::Motion;
use crate::player::EYE_HEIGHT;
use crate::scene::Target;
use crate::shape::Shape;
use crate::view::View;

/// Le trajet va de deux largeurs de cible d'un côté du réticule à deux largeurs de l'autre.
const WIDTHS: f32 = 2.0;
/// Secondes entre deux passages : les décisions en route comptent encore pour le passage qui vient de finir.
const PAUSE: f64 = 0.3;
/// Secondes laissées quand la distance ou la hauteur change.
const NEW_SERIES: f64 = 1.0;

/// La vitesse limite qu'on suppose tant qu'on n'a rien mesuré, en m/s : celle d'un programme qui tire 20 ms après que la
/// cible est arrivée sous le réticule.
const LIKELY_LIMIT: f32 = 25.0;

/// Pas du balayage qui cherche où le réticule touche la cible, en mètres.
const SCAN: f32 = 0.005;

#[derive(Debug)]
pub(super) struct Crossing {
    config: CrossingConfig,
    shape: Arc<Shape>,
    /// Les séries à jouer après celle en cours.
    ahead: Vec<(AimHeight, f32)>,
    series: Vec<CrossingSeries>,
    search: Option<LimitSearch>,
    /// Où est la cible quand le réticule est sur elle, de gauche à droite, dans la série en cours.
    spans: Vec<Span>,
    rightwards: bool,
}

impl Crossing {
    pub fn new(config: CrossingConfig, shape: Arc<Shape>) -> Self {
        let mut ahead: Vec<(AimHeight, f32)> = config
            .heights
            .iter()
            .flat_map(|height| config.distances.iter().map(|distance| (*height, *distance)))
            .collect();
        ahead.reverse();
        let search = match config.speeds {
            CrossingSpeeds::Limit { slowest, fastest, .. } => Some(LimitSearch::new(slowest, fastest)),
            CrossingSpeeds::Fixed { .. } => None,
        };
        let mut crossing =
            Self { config, shape, ahead, series: Vec::new(), search, spans: Vec::new(), rightwards: true };
        crossing.open_series();
        crossing
    }

    fn passes(&self) -> usize {
        self.config.speeds.passes() as usize
    }

    fn speed(&self) -> f32 {
        match (&self.search, self.config.speeds.clone()) {
            (Some(search), _) => search.speed(),
            (None, CrossingSpeeds::Fixed { speed, .. }) => speed,
            (None, CrossingSpeeds::Limit { slowest, .. }) => slowest,
        }
    }

    fn open_series(&mut self) -> bool {
        let Some((height, distance)) = self.ahead.pop() else { return false };
        let reach = WIDTHS * 2.0 * self.shape.half_width();
        let series = CrossingSeries { height, distance, limit: None, reach, passes: Vec::new() };
        self.spans = spans(&self.shape, pitch(&self.shape, height, distance), distance, reach);
        self.search = self.search.as_ref().map(LimitSearch::afresh);
        self.series.push(series);
        true
    }

    /// Le chemin parcouru, depuis le début du passage, quand la cible est à cette place (positive à droite du réticule).
    fn walked(&self, place: f32, reach: f32) -> f32 {
        reach + if self.rightwards { place } else { -place }
    }
}

impl Program for Crossing {
    fn next(&mut self) -> Option<Trial> {
        let full = self.series.last().is_none_or(|series| series.passes.len() >= self.passes());
        if full && !self.open_series() {
            return None;
        }
        let speed = self.speed();
        let series = self.series.last()?;
        let (distance, reach) = (series.distance, series.reach);
        let start = if self.rightwards { -reach } else { reach };
        let seconds = f64::from(2.0 * reach / speed);
        let widest = self.spans.iter().max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)));
        let middle = widest.map(|span| self.walked((span.from + span.to) / 2.0, reach));
        Some(Trial {
            look: Look::Locked { yaw: 0.0, pitch: f64::from(pitch(&self.shape, series.height, distance)) },
            before: Some(Vec3::new(start, 0.0, -distance)),
            wait: if series.passes.is_empty() { NEW_SERIES } else { 0.0 },
            route: Route::Places(vec![
                (0.0, Vec3::new(start, 0.0, -distance)),
                (seconds, Vec3::new(-start, 0.0, -distance)),
            ]),
            watch: seconds,
            rest: PAUSE,
            perfect_shot: middle.map(|walked| f64::from(walked / speed)),
            ..Trial::new(BenchStep::Crossing { height: series.height, distance, speed })
        })
    }

    fn record(&mut self, trial: &Trial, seen: &Observation) {
        let BenchStep::Crossing { speed, .. } = trial.step else { return };
        let Some(reach) = self.series.last().map(|series| series.reach) else { return };
        let way = if self.rightwards { 1.0 } else { -1.0 };
        let at = |instant: f64| {
            let walked = ((instant - seen.signal) * f64::from(speed)) as f32;
            way * (walked - reach).clamp(-reach, reach)
        };
        let edges = self.spans.iter().flat_map(|span| [span.from, span.to]);
        let first_edge = edges.map(|place| self.walked(place, reach)).reduce(f32::min);
        let arrival = first_edge.map(|walked| seen.signal + f64::from(walked / speed));
        let since_arrival = |instant: f64| arrival.map(|arrival| ((instant - arrival) * 1e3) as f32);

        let shots: Vec<CrossingShot> = seen
            .shots
            .iter()
            .map(|shot| CrossingShot {
                at: at(shot.at),
                delay_ms: since_arrival(shot.at),
                hit: if let Struck::Target(zone) = shot.hit { Some(zone) } else { None },
            })
            .collect();
        let (right, wrong): (Vec<Mark>, Vec<Mark>) = seen.marks.iter().partition(|mark| mark.right);
        let first_mark = right.iter().map(|mark| mark.received_at).reduce(f64::min);

        let hits = shots.iter().filter(|shot| shot.hit.is_some()).count();
        let success = match self.config.success {
            CrossingSuccess::Seen => first_mark.is_some(),
            CrossingSuccess::Hit => hits > 0,
            CrossingSuccess::OneBullet => hits == 1 && shots.len() == 1,
        };
        let Some(series) = self.series.last_mut() else { return };
        series.passes.push(CrossingPass {
            speed,
            rightwards: self.rightwards,
            success,
            on_target: self.spans.clone(),
            seen: seen_spans(&right, &self.spans, at),
            false_marks: wrong.iter().map(|mark| at(mark.shown_at)).collect(),
            shots,
            first_mark_ms: first_mark.and_then(since_arrival),
        });
        if let Some(search) = &mut self.search {
            search.learn(success);
            series.limit = Some(search.estimate());
        }
        self.rightwards = !self.rightwards;
    }

    fn tally(&self) -> Tally {
        let made = self.series.iter().flat_map(|series| &series.passes);
        Tally { done: made.clone().count() as u32, succeeded: made.filter(|pass| pass.success).count() as u32 }
    }

    fn remaining(&self, rearming: f64) -> f64 {
        let series = self.series.len() + self.ahead.len();
        let started = self.series.iter().filter(|series| !series.passes.is_empty()).count();
        let passes = self.passes() * series - self.tally().done as usize;
        // La recherche se joue surtout autour de la limite : la dernière mesurée, ou celle qu'on suppose.
        let speed = match self.config.speeds {
            CrossingSpeeds::Fixed { speed, .. } => speed,
            CrossingSpeeds::Limit { slowest, fastest, .. } => {
                let known = self.series.iter().rev().find_map(|series| series.limit);
                known.map_or(LIKELY_LIMIT.clamp(slowest, fastest), |limit| limit.value)
            }
        };
        let seconds = self.series.last().map_or(0.0, |series| f64::from(2.0 * series.reach / speed));
        // La balle part au milieu du passage, et le suivant attend que l'arme soit réarmée.
        let pass = (seconds + PAUSE).max(seconds / 2.0 + rearming);
        passes as f64 * pass + (series - started) as f64 * NEW_SERIES
    }

    fn result(&self) -> (BenchResult, Headline) {
        let series: Vec<CrossingSeries> =
            self.series.iter().filter(|series| !series.passes.is_empty()).cloned().collect();
        let limits: Vec<f64> = series.iter().filter_map(|series| Some(f64::from(series.limit?.value).ln())).collect();
        let headline = if limits.is_empty() {
            let passes = series.iter().flat_map(|series| &series.passes);
            let share = passes.clone().filter(|pass| pass.success).count() as f64 / passes.count().max(1) as f64;
            Headline { value: share, unit: HeadlineUnit::Share }
        } else {
            let mean = limits.iter().sum::<f64>() / limits.len() as f64;
            Headline { value: mean.exp(), unit: HeadlineUnit::MetresPerSecond }
        };
        (BenchResult::Crossing(CrossingResult { series }), headline)
    }
}

/// Où était la cible sur les images signalées à raison, de gauche à droite. Des signalements qui se suivent font un seul
/// morceau, tant que c'est la même partie du corps qui passe et qu'il n'en manque pas : le programme ne regarde pas toutes
/// les images, mais il en regarde à peu près tant par seconde, et un trou deux fois plus long que d'habitude veut dire
/// qu'il ne l'a plus vue.
fn seen_spans(marks: &[Mark], body: &[Span], at: impl Fn(f64) -> f32) -> Vec<Span> {
    let part = |place: f32| {
        let away = |span: &Span| (span.from - place).max(place - span.to);
        (0..body.len()).min_by(|a, b| away(&body[*a]).total_cmp(&away(&body[*b])))
    };
    let marks: Vec<(f64, f32)> = marks.iter().map(|mark| (mark.shown_at, at(mark.shown_at))).collect();
    let mut gaps: Vec<f64> =
        marks.windows(2).filter(|pair| part(pair[0].1) == part(pair[1].1)).map(|pair| pair[1].0 - pair[0].0).collect();
    gaps.sort_by(f64::total_cmp);
    let longest = gaps.get(gaps.len() / 2).map_or(f64::INFINITY, |usual| 2.0 * usual);

    let mut spans: Vec<Span> = Vec::new();
    let mut last: Option<(f64, f32)> = None;
    for (shown_at, place) in marks {
        let follows = last.is_some_and(|(before, from)| shown_at - before <= longest && part(from) == part(place));
        match spans.last_mut().filter(|_| follows) {
            Some(span) => *span = Span { from: span.from.min(place), to: span.to.max(place) },
            None => spans.push(Span { from: place, to: place }),
        }
        last = Some((shown_at, place));
    }
    spans.sort_by(|a, b| a.from.total_cmp(&b.from));
    spans
}

/// Le tangage qui fait passer le réticule à cette hauteur du corps, à cette distance.
fn pitch(shape: &Shape, height: AimHeight, distance: f32) -> f32 {
    ((shape.aim_point(height).y - EYE_HEIGHT) / distance).atan()
}

/// Les positions de la cible, de gauche à droite, où le réticule est sur elle.
fn spans(shape: &Arc<Shape>, pitch: f32, distance: f32, reach: f32) -> Vec<Span> {
    let view = View::new(Vec3::Y * EYE_HEIGHT, 0.0, pitch);
    let mut target = Target::new("", shape.clone(), Motion::Still(Vec3::ZERO));
    let mut touched = |x: f32| {
        target.motion = Motion::Still(Vec3::new(x, 0.0, -distance));
        target.place(0.0);
        target.ray(view.eye, view.forward()).is_some()
    };
    let mut spans: Vec<Span> = Vec::new();
    let (mut before, mut was_on) = (-reach, false);
    for step in 0..=(2.0 * reach / SCAN) as usize {
        let x = step as f32 * SCAN - reach;
        let on = touched(x);
        if on != was_on {
            let (mut off_side, mut on_side) = if on { (before, x) } else { (x, before) };
            for _ in 0..10 {
                let middle = (off_side + on_side) / 2.0;
                if touched(middle) { on_side = middle } else { off_side = middle }
            }
            match spans.last_mut().filter(|_| !on) {
                Some(span) => span.to = on_side,
                None => spans.push(Span { from: on_side, to: on_side }),
            }
        }
        (before, was_on) = (x, on);
    }
    spans
}
