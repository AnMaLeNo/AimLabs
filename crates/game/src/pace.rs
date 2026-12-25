//! Retient la boucle quand le joueur a demandé une cadence.

use std::thread;
use std::time::{Duration, Instant};

/// Le système réveille en retard, de cela au plus d'habitude : on dort jusque-là, et on veille le reste.
const LATE: Duration = if cfg!(target_os = "linux") { Duration::from_micros(150) } else { Duration::from_millis(1) };

#[derive(Debug, Default)]
pub struct Pace {
    next: Option<Instant>,
}

impl Pace {
    /// Attend l'heure de l'image suivante, à `max_fps` images par seconde au plus. Sans limite, n'attend pas.
    pub fn wait(&mut self, max_fps: Option<u32>) {
        let Some(max_fps) = max_fps.filter(|max_fps| *max_fps > 0) else {
            self.next = None;
            return;
        };
        let now = Instant::now();
        let (due, next) = schedule(self.next, now, Duration::from_secs(1) / max_fps);
        self.next = Some(next);
        if let Some(sleep) = due.checked_sub(LATE).and_then(|wake| wake.checked_duration_since(now)) {
            thread::sleep(sleep);
        }
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }
}

/// Quand part l'image de maintenant, et quand partira la suivante. Une image en retard ne se rattrape pas en en serrant
/// plusieurs : la cadence repart d'elle.
fn schedule(planned: Option<Instant>, now: Instant, period: Duration) -> (Instant, Instant) {
    let due = planned.filter(|planned| *planned + period > now).unwrap_or(now);
    (due, due + period)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(4);

    #[test]
    fn images_leave_at_regular_times() {
        let start = Instant::now();
        let mut planned = None;
        // Chaque image prend un temps différent, toujours moins que la période : les départs restent réguliers.
        let mut now = start;
        for (index, work) in [1, 3, 2, 0, 3].into_iter().enumerate() {
            let (due, next) = schedule(planned, now, PERIOD);
            assert_eq!(due, start + PERIOD * index as u32);
            (planned, now) = (Some(next), due + Duration::from_millis(work));
        }
    }

    #[test]
    fn a_late_image_is_not_made_up_for() {
        let start = Instant::now();
        let (_, next) = schedule(None, start, PERIOD);
        let late = start + PERIOD * 5;
        assert_eq!(schedule(Some(next), late, PERIOD), (late, late + PERIOD));
        // Un petit retard, lui, est rattrapé par l'image d'après.
        let slightly = next + Duration::from_millis(1);
        assert_eq!(schedule(Some(next), slightly, PERIOD), (next, next + PERIOD));
    }

    #[test]
    fn the_loop_never_runs_faster_than_asked() {
        let mut pace = Pace::default();
        pace.wait(Some(500));
        let start = Instant::now();
        for _ in 0..20 {
            pace.wait(Some(500));
        }
        assert!(start.elapsed() >= Duration::from_millis(38), "{:?}", start.elapsed());
        let start = Instant::now();
        for _ in 0..1000 {
            pace.wait(None);
        }
        assert!(start.elapsed() < Duration::from_millis(20));
    }
}
