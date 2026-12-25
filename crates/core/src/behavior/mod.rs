//! L'enregistrement d'une partie et ce qu'il dit de la façon de jouer : une personne, ou un programme ?

mod analysis;
mod record;
mod recorder;
mod report;

pub use analysis::report;
pub use record::{Conditions, Moment, Recording, RecordingChunk, RecordingReader};
pub(crate) use recorder::Recorder;
pub use report::*;

/// Aucun humain ne réagit à une apparition en moins de temps, en millisecondes.
pub const IMPOSSIBLE_MS: f32 = 100.0;
/// En dessous, c'est rare : ces réactions comptent pour moitié.
pub const DOUBTFUL_MS: f32 = 150.0;
/// Groupes d'appuis qu'il faut pour une référence solide.
pub const SOLID_REFERENCE: u32 = 10;
