//! À qui est le dossier des données. Deux jeux ouverts dessus y écriraient chacun leurs réglages par-dessus ceux de
//! l'autre : seul le premier y écrit les siens.

use std::fs::{File, TryLockError};

use crate::disk::Disk;

/// Ce dossier est à nous, tant que cette valeur existe et que notre processus vit.
pub struct Claim {
    /// Verrouillé tant qu'il reste ouvert.
    _file: Option<File>,
}

impl Claim {
    const FILE: &str = "in-use";

    /// `None` : un autre jeu s'en sert.
    pub fn take(disk: &Disk) -> Option<Self> {
        let file = File::options().create(true).truncate(false).write(true).open(disk.path(Self::FILE)).ok();
        match file.as_ref().map(File::try_lock) {
            Some(Err(TryLockError::WouldBlock)) => None,
            // Le dossier est protégé, ou son disque ne sait pas verrouiller : rien ne dit qu'il est à quelqu'un d'autre.
            _ => Some(Self { _file: file }),
        }
    }
}
