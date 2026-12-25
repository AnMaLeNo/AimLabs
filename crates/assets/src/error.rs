use std::io;
use std::path::PathBuf;

/// Ce qui empêche de se servir des modèles.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "Il n'y a pas de catalogue des modèles dans {0}. Lance `aimlabs fetch-assets` pour télécharger les personnages \
         et les armes."
    )]
    NoCatalog(PathBuf),
    #[error("Le catalogue des modèles {path} est illisible ({source}). Refais-le avec `aimlabs fetch-assets`.")]
    BadCatalog { path: PathBuf, source: serde_json::Error },
    #[error("Personnage inconnu : « {0} ».")]
    UnknownAgent(String),
    #[error("Le modèle {path} ne peut pas servir : {reason}. Supprime ce fichier et relance `aimlabs fetch-assets`.")]
    BadModel { path: PathBuf, reason: String },
    #[error("{path} : {source}")]
    Io { path: PathBuf, source: io::Error },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}

/// Pourquoi un modèle n'a pas pu être lu ou téléchargé, pour quelqu'un.
pub type Reason = Box<dyn std::error::Error + Send + Sync>;
