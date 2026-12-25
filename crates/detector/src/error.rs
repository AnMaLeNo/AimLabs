use std::io;
use std::path::PathBuf;

#[cfg(feature = "engines")]
use crate::engine::Engine;
use crate::model::Model;

/// Pourquoi le détecteur n'a pas pu servir. Chaque message se montre tel quel.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("aucun modèle ne s'appelle « {name} » ; il y a toujours {}", Model::BUILTIN.join(" et "))]
    NoSuchModel { name: String },
    #[error("{} : {source}", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error("{} n'est pas un modèle de ce détecteur : {reason}", path.display())]
    BadModel { path: PathBuf, reason: String },
    #[cfg(feature = "engines")]
    #[error("le moteur « {engine} » ne marche pas ici : {reason}")]
    Engine { engine: Engine, reason: String },
    #[error("« {name} » n'a pas la taille du réseau à apprendre : on ne peut pas partir de lui")]
    OtherSize { name: String },
    #[error("l'image doit être un carré dont le côté est un multiple de 32, de 64 à 1024 pixels ; celle-ci fait {0}")]
    Side(u32),
    #[error("un carré de {side} pixels fait {expected} octets, trois par pixel ; l'image en a {found}")]
    Pixels { side: u32, expected: usize, found: usize },
}
