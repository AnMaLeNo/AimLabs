//! L'horloge du jeu : les secondes écoulées depuis son lancement. Tout ce qui est daté l'est par elle, dans tous les fils.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Clock {
    start: Instant,
}

impl Clock {
    pub fn start() -> Self {
        Self { start: Instant::now() }
    }

    pub fn now(self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// L'instant du système qui correspond à cette seconde du jeu.
    pub fn instant(self, seconds: f64) -> Instant {
        self.start + Duration::from_secs_f64(seconds.max(0.0))
    }
}
