//! « Traversée » : la vue est figée, la cible passe et repasse sous le réticule.

use std::sync::Arc;

use glam::Vec3;

use super::limit::{Judged, LimitSearch, Outcome, Track};
use super::runner::{Program, Tally};
use super::trial::{Look, Mark, Observation, Route, Trial};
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
    /// La recherche de la limite, à partir du premier passage de la série en cours.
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
        let mut crossing =
            Self { config, shape, ahead, series: Vec::new(), search: None, spans: Vec::new(), rightwards: true };
        crossing.open_series();
        crossing
    }

    fn passes(&self) -> usize {
        self.config.speeds.passes() as usize
    }

    /// La vitesse du prochain passage. Une nouvelle série cherche sa limite de zéro : ce n'est plus le même corps.
    fn speed(&mut self) -> f32 {
        let (slowest, fastest) = match self.config.speeds {
            CrossingSpeeds::Fixed { speed, .. } => return speed,
            CrossingSpeeds::Limit { slowest, fastest, .. } => (slowest, fastest),
        };
        let body = [self.rightwards, !self.rightwards].map(|rightwards| track(&self.spans, rightwards));
        let judged = if self.config.success == CrossingSuccess::Seen { Judged::Marks } else { Judged::Shots };
        self.search.get_or_insert_with(|| LimitSearch::new(slowest, fastest, &body, judged)).speed()
    }

    fn open_series(&mut self) -> bool {
        let Some((height, distance)) = self.ahead.pop() else { return false };
        let reach = WIDTHS * 2.0 * self.shape.half_width();
        let series = CrossingSeries { height, distance, limit: None, reach, passes: Vec::new() };
        self.spans = spans(&self.shape, pitch(&self.shape, height, distance), distance, reach);
        self.search = None;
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
            .map(|shot| CrossingShot { at: at(shot.at), delay_ms: since_arrival(shot.at), hit: shot.hit })
            .collect();
        let (right, beside): (Vec<Mark>, Vec<Mark>) = seen.marks.iter().partition(|mark| mark.right);
        // À côté du corps, il y a le vide sous un bras, et tous les détecteurs honnêtes : l'un donne le cadre qui entoure la
        // personne, l'autre déborde de quelques pixels. À tort, c'est quand elle n'était pas là.
        let width = 2.0 * self.shape.half_width();
        let wrong = beside.iter().filter(|mark| at(mark.shown_at).abs() > width).count();
        let first_mark = right.iter().map(|mark| mark.received_at).reduce(f64::min);

        let hits = shots.iter().filter(|shot| shot.hit.is_some()).count();
        // De combien une balle seule est en retard ne se sait que si elle est partie après le premier contact.
        let walked = match shots[..] {
            [CrossingShot { delay_ms: Some(delay), .. }] if delay > 0.0 => Some(f64::from(delay * speed) / 1e3),
            _ => None,
        };
        let success = match self.config.success {
            // Le trajet fait quatre largeurs de corps, dont la moitié à plus d'une largeur du réticule : qui signale tout a tort
            // au moins deux fois pour chaque fois où il a raison.
            CrossingSuccess::Seen => wrong < right.len(),
            CrossingSuccess::Hit => hits > 0,
            CrossingSuccess::OneBullet => hits == 1 && shots.len() == 1,
        };
        // Il l'a touchée, puis a tiré encore : elle est restée trop longtemps sous le réticule. Plus vite, il n'aurait pas pu.
        let lingered = !success && hits > 0;
        let outcome = match success {
            true => Outcome::Success,
            false if shots.is_empty() => Outcome::Silence,
            false => Outcome::Miss,
        };
        let Some(series) = self.series.last_mut() else { return };
        series.passes.push(CrossingPass {
            speed,
            rightwards: self.rightwards,
            success,
            on_target: self.spans.clone(),
            seen: runs_of(&right, at, |place| nearest_part(place, &self.spans)),
            beside: runs_of(&beside, at, |place| self.spans.iter().filter(|span| span.to < place).count()),
            right_marks: right.len() as u32,
            wrong_marks: wrong as u32,
            shots,
            first_mark_ms: first_mark.and_then(since_arrival),
        });
        if let Some(search) = &mut self.search {
            if lingered {
                search.too_slow()
            } else {
                search.learn(outcome, walked)
            }
            // Sans aucune réussite, il n'y a pas de limite à donner : elle serait celle du calcul, pas la sienne.
            series.limit = series.passes.iter().any(|pass| pass.success).then(|| search.estimate());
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
        let passes = series.iter().flat_map(|series| &series.passes);
        let succeeded = passes.clone().filter(|pass| pass.success).count();
        let headline = match self.config.speeds {
            CrossingSpeeds::Fixed { .. } => {
                Headline { value: succeeded as f64 / passes.count().max(1) as f64, unit: HeadlineUnit::Share }
            }
            CrossingSpeeds::Limit { .. } if succeeded == 0 => {
                Headline { value: 0.0, unit: HeadlineUnit::MetresPerSecond }
            }
            // Une série où rien n'a réussi compte pour la vitesse la plus lente : l'oublier rendrait meilleur qui la rate.
            CrossingSpeeds::Limit { slowest, .. } => {
                let limits = series.iter().map(|series| series.limit.map_or(slowest, |limit| limit.value));
                let mean = limits.map(|limit| f64::from(limit).ln()).sum::<f64>() / series.len() as f64;
                Headline { value: mean.exp(), unit: HeadlineUnit::MetresPerSecond }
            }
        };
        (BenchResult::Crossing(CrossingResult { series }), headline)
    }
}

/// Les mêmes morceaux dans l'ordre où ils passent, en mètres parcourus depuis le premier contact.
fn track(spans: &[Span], rightwards: bool) -> Track {
    let ends = spans.first().zip(spans.last());
    let Some((left, right)) = ends.map(|(first, last)| (f64::from(first.from), f64::from(last.to))) else {
        return Track::new();
    };
    let places = spans.iter().map(|span| (f64::from(span.from), f64::from(span.to)));
    if rightwards {
        places.map(|(from, to)| (from - left, to - left)).collect()
    } else {
        places.rev().map(|(from, to)| (right - to, right - from)).collect()
    }
}

/// Le morceau du corps le plus proche de cette place.
fn nearest_part(place: f32, body: &[Span]) -> usize {
    let away = |span: &Span| (span.from - place).max(place - span.to);
    (0..body.len()).min_by(|a, b| away(&body[*a]).total_cmp(&away(&body[*b]))).unwrap_or(0)
}

/// Où était la cible sur ces images signalées, de gauche à droite. Des signalements qui se suivent font un seul morceau, tant
/// que le réticule reste au même endroit du corps (`part`) et qu'il n'en manque pas : le programme ne regarde pas toutes les
/// images, mais il en regarde à peu près tant par seconde, et un trou deux fois plus long que d'habitude veut dire qu'il
/// s'est tu.
fn runs_of(marks: &[Mark], at: impl Fn(f64) -> f32, part: impl Fn(f32) -> usize) -> Vec<Span> {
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
