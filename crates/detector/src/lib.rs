//! Détecteur.

mod decode;
mod detector;
mod engine;
mod error;
mod evaluation;
mod maps;
mod model;
mod net;
mod plan;
mod seen;
#[cfg(feature = "train")]
pub mod train;
mod weights;

pub use detector::Detector;
pub use engine::Engine;
pub use error::Error;
pub use evaluation::EvaluationRow;
pub use model::{Card, Model};
pub use plan::Size;
pub use seen::{Center, Head, Person, Rect, Seen, Span};
