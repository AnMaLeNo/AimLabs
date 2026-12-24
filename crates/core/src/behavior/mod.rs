//! L'enregistrement d'une partie et ce qu'il dit de la façon de jouer : une personne, ou un programme ?

mod record;
mod report;

pub use record::*;
pub use report::*;

/// Aucun humain ne réagit à une apparition en moins de temps, en millisecondes.
pub const IMPOSSIBLE_MS: f32 = 100.0;
/// En dessous, c'est rare : ces réactions comptent pour moitié.
pub const DOUBTFUL_MS: f32 = 150.0;
/// Groupes d'appuis qu'il faut pour une référence solide.
pub const SOLID_REFERENCE: u32 = 10;
