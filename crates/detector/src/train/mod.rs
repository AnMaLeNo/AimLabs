//! L'entraînement.

mod learner;
mod loss;
mod sample;
mod score;
mod targets;
mod trainer;
mod variation;
mod view;

pub use sample::{Mark, Sample};
pub use score::{RANGES, Score};
pub use trainer::{Batch, Recipe, Trainer, Tutor, evaluate};
