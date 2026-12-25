//! Le hasard. Il vient toujours d'une graine : la même donne la même suite.

use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;

#[derive(Debug, Clone)]
pub(crate) struct Chance(Pcg32);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(Pcg32::seed_from_u64(seed))
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.0.random::<f64>()
    }

    /// −1 ou 1.
    pub fn side(&mut self) -> f64 {
        if self.0.random() { 1.0 } else { -1.0 }
    }

    pub fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.0.random_range(0..choices.len())]
    }

    /// Loi normale (Box et Muller).
    pub fn normal(&mut self, mean: f64, spread: f64) -> f64 {
        let radius = (-2.0 * (1.0 - self.0.random::<f64>()).ln()).sqrt();
        mean + spread * radius * (std::f64::consts::TAU * self.0.random::<f64>()).cos()
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            items.swap(last, self.0.random_range(0..=last));
        }
    }
}
