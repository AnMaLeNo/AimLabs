//! L'horloge du jeu : les secondes écoulées depuis son lancement. Tout ce qui est daté l'est par elle, dans tous les fils.

use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Clock {
    start: Instant,
    /// Secondes du jeu par seconde : une, sauf dans les tests, qui n'ont pas le temps d'attendre.
    #[cfg(test)]
    rate: f64,
}

impl Clock {
    pub fn start() -> Self {
        Self {
            start: Instant::now(),
            #[cfg(test)]
            rate: 1.0,
        }
    }

    #[cfg(test)]
    pub fn hurried(rate: f64) -> Self {
        Self { rate, ..Self::start() }
    }

    pub fn now(self) -> f64 {
        let seconds = self.start.elapsed().as_secs_f64();
        #[cfg(test)]
        let seconds = seconds * self.rate;
        seconds
    }
}
