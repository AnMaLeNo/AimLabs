//! Une partie enregistrée.

/// Un morceau de partie enregistrée, à écrire à la suite des précédents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingChunk {
    /// Un nouveau numéro : une nouvelle partie, donc un nouveau fichier.
    pub session: u32,
    pub bytes: Vec<u8>,
    /// La partie est finie, son fichier est complet.
    pub last: bool,
}
