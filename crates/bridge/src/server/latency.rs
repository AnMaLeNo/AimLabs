//! Le trajet de chaque décision, et la cadence des images.
//!
//! Tout est mesuré à l'horloge du jeu, sauf le temps de réflexion du programme : lui le mesure à la sienne et n'en dit
//! que la durée, parce que les horloges de deux machines ne se comparent pas.

use std::collections::VecDeque;

use aimlabs_core::run::Latency;

use super::Picture;
use crate::wire::Thought;

/// Durée sur laquelle les médianes sont prises, en secondes.
const RECENT: f64 = 3.0;
/// Temps pendant lequel on attend ce que le programme dira d'une image, en secondes. Ce n'est pas un nombre d'images : une
/// carte rapide en fait des milliers par seconde, et un programme lent n'aurait plus de latence.
const PATIENCE: f64 = 2.0;

#[derive(Default)]
pub(super) struct Timings {
    awaited: VecDeque<Awaited>,
    decisions: VecDeque<Decision>,
    /// Les instants, depuis une seconde, où le programme en a eu fini avec une image.
    finished: VecDeque<f64>,
}

struct Awaited {
    id: u64,
    time: f64,
    captured_at: f64,
    /// L'arrivée de la première commande que cette image a motivée.
    decided_at: Option<f64>,
}

/// Le trajet d'une décision, en secondes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Decision {
    at: f64,
    capture: f64,
    think: f64,
    total: f64,
}

impl Timings {
    pub fn sent(&mut self, picture: &Picture) {
        let Picture { id, time, captured_at, .. } = *picture;
        // Une nouvelle partie renumérote ses images : on n'attend plus rien des anciennes.
        if self.awaited.back().is_some_and(|last| last.id >= id) {
            self.awaited.clear();
        }
        while self.awaited.pop_front_if(|first| time - first.time > PATIENCE).is_some() {}
        self.awaited.push_back(Awaited { id, time, captured_at, decided_at: None });
    }

    pub fn decided(&mut self, id: u64, at: f64) {
        if let Ok(index) = self.awaited.binary_search_by_key(&id, |awaited| awaited.id) {
            self.awaited[index].decided_at.get_or_insert(at);
        }
    }

    pub fn thought(&mut self, thought: Thought, at: f64) {
        self.finished.push_back(at);
        while self.finished.front().is_some_and(|first| at - first > 1.0) {
            self.finished.pop_front();
        }
        while let Some(awaited) = self.awaited.pop_front_if(|awaited| awaited.id <= thought.frame) {
            if awaited.id == thought.frame {
                let decision = Decision {
                    at,
                    capture: awaited.captured_at - awaited.time,
                    think: f64::from(thought.think_us) * 1e-6,
                    total: awaited.decided_at.unwrap_or(at) - awaited.time,
                };
                self.decisions.push_back(decision);
            }
        }
        while self.decisions.front().is_some_and(|first| at - first.at > RECENT) {
            self.decisions.pop_front();
        }
    }

    /// Images que le programme a fini de regarder pendant la dernière seconde.
    pub fn frames_per_second(&self, now: f64) -> f32 {
        self.finished.iter().rev().take_while(|at| now - **at <= 1.0).count() as f32
    }

    pub fn recent(&self, now: f64) -> Vec<Decision> {
        self.decisions.iter().rev().take_while(|decision| now - decision.at <= RECENT).copied().collect()
    }
}

/// `None` sans aucune décision.
pub(super) fn summarize(decisions: &[Decision]) -> Option<Latency> {
    let quantile = |share: f64, of: fn(&Decision) -> f64| {
        let mut values: Vec<f64> = decisions.iter().map(of).collect();
        let index = ((values.len() as f64 * share) as usize).min(values.len() - 1);
        (*values.select_nth_unstable_by(index, f64::total_cmp).1 * 1e3) as f32
    };
    (!decisions.is_empty()).then(|| Latency {
        capture: quantile(0.5, |decision| decision.capture),
        think: quantile(0.5, |decision| decision.think),
        transport: quantile(0.5, |decision| (decision.total - decision.capture - decision.think).max(0.0)),
        total: quantile(0.5, |decision| decision.total),
        total_p90: quantile(0.9, |decision| decision.total),
    })
}

#[cfg(test)]
mod tests {
    use aimlabs_core::bot::ImageGeometry;

    use super::*;

    fn picture(id: u64, time: f64) -> Picture {
        Picture {
            id,
            time,
            captured_at: time + 0.002,
            image: ImageGeometry { width: 1, height: 1, focal: 1.0 },
            yaw: 0.0,
            pitch: 0.0,
            armed: true,
            ready: true,
            truth: None,
        }
    }

    fn close(left: f32, right: f32) -> bool {
        (left - right).abs() < 1e-3
    }

    #[test]
    fn a_decision_is_split_into_its_legs() {
        let mut timings = Timings::default();
        timings.sent(&picture(1, 10.0));
        timings.decided(1, 10.006);
        timings.decided(1, 10.007);
        timings.thought(Thought { frame: 1, think_us: 1500 }, 10.009);
        let latency = summarize(&timings.recent(10.01)).unwrap();
        assert!(close(latency.capture, 2.0) && close(latency.think, 1.5), "{latency:?}");
        assert!(close(latency.total, 6.0) && close(latency.transport, 2.5), "{latency:?}");
    }

    #[test]
    fn without_a_command_the_end_of_the_thought_counts() {
        let mut timings = Timings::default();
        timings.sent(&picture(1, 10.0));
        timings.thought(Thought { frame: 1, think_us: 0 }, 10.004);
        assert!(close(summarize(&timings.recent(10.01)).unwrap().total, 4.0));
    }

    #[test]
    fn images_the_program_skipped_do_not_count() {
        let mut timings = Timings::default();
        for id in 1..=5 {
            timings.sent(&picture(id, id as f64 * 0.002));
        }
        timings.thought(Thought { frame: 4, think_us: 100 }, 0.02);
        timings.thought(Thought { frame: 2, think_us: 100 }, 0.02);
        assert_eq!(timings.recent(0.02).len(), 1);
    }

    #[test]
    fn a_new_numbering_starts_afresh() {
        let mut timings = Timings::default();
        for id in [5000, 5001, 1, 2] {
            timings.sent(&picture(id, 10.0));
        }
        timings.thought(Thought { frame: 1, think_us: 100 }, 10.004);
        assert_eq!(timings.recent(10.01).len(), 1);
    }

    #[test]
    fn a_slow_program_has_a_latency_whatever_the_rate() {
        let mut timings = Timings::default();
        for id in 0..8000 {
            timings.sent(&picture(id, id as f64 / 4000.0));
        }
        timings.thought(Thought { frame: 400, think_us: 1_800_000 }, 1.95);
        assert!(close(summarize(&timings.recent(1.95)).unwrap().total, 1850.0));
    }

    #[test]
    fn only_the_last_seconds_count() {
        let mut timings = Timings::default();
        for id in 0..10 {
            timings.sent(&picture(id, id as f64));
            timings.thought(Thought { frame: id, think_us: 100 }, id as f64);
        }
        assert_eq!(timings.recent(9.0).len(), 4);
        assert_eq!(timings.frames_per_second(9.0), 2.0);
        assert!(summarize(&timings.recent(60.0)).is_none());
        assert_eq!(timings.frames_per_second(60.0), 0.0);
    }

    #[test]
    fn the_ninth_decile_shows_the_slow_ones() {
        let mut timings = Timings::default();
        for id in 0..100 {
            timings.sent(&picture(id, 0.0));
            timings.thought(Thought { frame: id, think_us: 0 }, if id < 85 { 0.004 } else { 0.012 });
        }
        let latency = summarize(&timings.recent(0.1)).unwrap();
        assert!(close(latency.total, 4.0) && close(latency.total_p90, 12.0), "{latency:?}");
    }
}
