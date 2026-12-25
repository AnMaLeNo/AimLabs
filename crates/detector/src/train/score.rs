//! Compare ce qu'un modèle a vu à ce que montrait l'image.

use super::Sample;
use super::targets::{self, MASKS, Visible};
use super::view::View;
use crate::evaluation::EvaluationRow;
use crate::maps::{CELL, HEAD, PERSON, PITCH, POINTS};
use crate::seen::Seen;

/// Les tranches de distance des évaluations, en mètres, pour un écran 1440p.
pub const RANGES: [[f32; 2]; 5] = [[3.0, 10.0], [10.0, 20.0], [20.0, 40.0], [40.0, 60.0], [60.0, 90.0]];

/// Une réponse « oui » du modèle : au moins une chance sur deux.
const YES: f32 = 0.0;
/// Jusqu'où poser le réticule autour d'une tête, en rayons.
const AROUND_HEAD: f32 = 2.5;

/// Accumule les images d'une évaluation.
#[derive(Debug, Clone, Default)]
pub struct Score {
    ranges: [Tally; RANGES.len()],
}

#[derive(Debug, Clone, Default)]
struct Tally {
    people: usize,
    found: usize,
    /// Pour chaque tête, l'écart sur son centre ; tout le côté de l'image si elle n'est pas trouvée.
    head_errors: Vec<f32>,
    head: Answers,
    body: Answers,
}

/// Les réponses à « est-ce dessous ? », chaque personne comptant autant qu'une autre.
#[derive(Debug, Clone, Copy, Default)]
struct Answers {
    right: Mean,
    wrong: Mean,
    // ESSAI : répartition des réponses, dessus et à côté.
    curve: Curve,
}

#[derive(Debug, Clone, Copy)]
struct Curve([[f64; 2]; 400]);

impl Default for Curve {
    fn default() -> Self {
        Self([[0.0; 2]; 400])
    }
}

impl Curve {
    fn recall_at(&self, false_share: f64) -> f64 {
        let total = self.0.iter().fold([0.0, 0.0], |sum, bin| [sum[0] + bin[0], sum[1] + bin[1]]);
        let (mut on, mut off) = (0.0, 0.0);
        for bin in self.0.iter().rev() {
            if (off + bin[1]) / total[1] > false_share {
                let room = (false_share * total[1] - off) / bin[1];
                return (on + room * bin[0]) / total[0];
            }
            on += bin[0];
            off += bin[1];
        }
        1.0
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Mean {
    sum: f64,
    count: f64,
}

impl Mean {
    fn add(&mut self, part: f64, whole: f64) {
        if whole > 0.0 {
            self.sum += part / whole;
            self.count += 1.0;
        }
    }

    fn value(self) -> f32 {
        if self.count == 0.0 { 0.0 } else { (self.sum / self.count) as f32 }
    }
}

impl Score {
    /// Compte une image : `seen` est ce que le modèle a vu du milieu de `sample`.
    pub fn add(&mut self, sample: &Sample, seen: &Seen) {
        let grid = seen.maps.grid;
        let view = View::centered(sample, grid * CELL);
        let mut masks = vec![0; MASKS * grid * grid];
        targets::write_masks(view, grid, &mut masks);
        for person in &targets::visible(view) {
            let distance = sample.distances[person.person];
            let range = RANGES.iter().position(|[from, to]| (*from..*to).contains(&distance));
            if let Some(range) = range.filter(|_| person.area >= targets::LEAST_BODY) {
                self.ranges[range].add(view, &masks, person, seen);
            }
        }
    }

    /// ESSAI : têtes et corps, part des « oui » justes quand 1 % des « non » sont faux.
    pub fn at_one_percent(&self) -> Vec<[f64; 4]> {
        self.ranges
            .iter()
            .map(|tally| {
                let mut errors = tally.head_errors.clone();
                errors.sort_unstable_by(f32::total_cmp);
                let p90 = errors.get(errors.len() * 9 / 10).copied().unwrap_or(0.0);
                [
                    tally.head.curve.recall_at(0.01),
                    tally.body.curve.recall_at(0.01),
                    tally.body.curve.recall_at(0.03),
                    p90.into(),
                ]
            })
            .collect()
    }

    pub fn rows(&self) -> Vec<EvaluationRow> {
        RANGES
            .iter()
            .zip(&self.ranges)
            .filter(|(_, tally)| tally.people > 0)
            .map(|(range, tally)| tally.row(*range))
            .collect()
    }
}

impl Tally {
    fn add(&mut self, view: View, masks: &[u8], person: &Visible, seen: &Seen) {
        self.people += 1;
        // Un pixel de tolérance : le bord d'un corps n'est pas à un pixel près.
        let on_it = |[x, y]: [f32; 2]| {
            [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
                .iter()
                .any(|(right, down)| view.at(x + right, y + down).person() == Some(person.person))
        };
        let nearest = seen
            .people
            .iter()
            .filter(|other| other.confidence >= 0.5 && on_it(other.aim()))
            .min_by(|a, b| away(a.aim(), person.anchor).total_cmp(&away(b.aim(), person.anchor)));
        self.found += usize::from(nearest.is_some());
        if person.head.is_some() {
            let head = nearest.and_then(|other| other.head);
            self.head_errors.push(head.map_or(view.side as f32, |head| away([head.x, head.y], person.anchor)));
        }
        if let Some([x, y, half_width, half_height]) = person.head {
            let reach = AROUND_HEAD * (half_width + half_height) / 2.0;
            let around = [x - reach, y - reach, x + reach, y + reach];
            self.head.ask(masks, seen, HEAD, around, |point| away(point, [x, y]) <= reach);
        }
        let [left, top, right, bottom] = person.body;
        let margin = (right - left) / 4.0 + 2.0;
        let around = [left - margin, top - margin, right + margin, bottom + margin];
        self.body.ask(masks, seen, PERSON, around, |_| true);
    }

    fn row(&self, [from_metres, to_metres]: [f32; 2]) -> EvaluationRow {
        let mut errors = self.head_errors.clone();
        errors.sort_unstable_by(f32::total_cmp);
        EvaluationRow {
            from_metres,
            to_metres,
            found: self.found as f32 / self.people as f32,
            head_error: errors.get(errors.len() / 2).copied().unwrap_or(0.0),
            head_recall: self.head.right.value(),
            head_false: self.head.wrong.value(),
            body_recall: self.body.right.value(),
            body_false: self.body.wrong.value(),
        }
    }
}

impl Answers {
    /// Pose le réticule sur chaque point du rectangle `around` que retient `kept`.
    fn ask(&mut self, masks: &[u8], seen: &Seen, mask: usize, around: [f32; 4], kept: impl Fn([f32; 2]) -> bool) {
        let grid = seen.maps.grid;
        let last = grid * POINTS;
        let [left, top, right, bottom] = around.map(|edge| (edge / PITCH as f32).clamp(0.0, last as f32));
        let (mut on, mut off, mut right_yes, mut wrong_yes) = (0.0, 0.0, 0.0, 0.0);
        let mut curve = Curve::default();
        for y in top.ceil() as usize..bottom as usize {
            for x in left.ceil() as usize..right as usize {
                if !kept([(x * PITCH) as f32, (y * PITCH) as f32]) {
                    continue;
                }
                let plane = mask + y % POINTS * POINTS + x % POINTS;
                let share = f64::from(masks[(plane * grid + y / POINTS) * grid + x / POINTS]);
                on += share;
                off += 1.0 - share;
                let bin = ((seen.maps.point(mask, x, y) + 10.0) * 20.0).clamp(0.0, 399.0) as usize;
                curve.0[bin][0] += share;
                curve.0[bin][1] += 1.0 - share;
                if seen.maps.point(mask, x, y) > YES {
                    right_yes += share;
                    wrong_yes += 1.0 - share;
                }
            }
        }
        if on > 0.0 && off > 0.0 {
            for (sum, bin) in self.curve.0.iter_mut().zip(curve.0) {
                sum[0] += bin[0] / on;
                sum[1] += bin[1] / off;
            }
        }
        self.right.add(right_yes, on);
        self.wrong.add(wrong_yes, off);
    }
}

fn away(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
