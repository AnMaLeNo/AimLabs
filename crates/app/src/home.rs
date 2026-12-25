//! Où sont les modèles, les programmes de visée et ce que le jeu garde.

use std::path::{Path, PathBuf};

use anyhow::Context;
use directories::ProjectDirs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    /// Le dossier qui contient `assets/` et `bots/` : le dépôt, ou celui du programme installé.
    root: PathBuf,
    /// Réglages, résultats, parties enregistrées, modèles entraînés.
    pub data: PathBuf,
}

impl Home {
    pub fn find(data: Option<PathBuf>) -> anyhow::Result<Self> {
        let here = std::env::current_dir().ok();
        let program = std::env::current_exe().ok();
        let root = [here, program]
            .iter()
            .flatten()
            .find_map(|start| root_above(start))
            .context("les personnages et les armes sont introuvables : lance aimlabs depuis son dossier, celui qui contient assets/")?;
        let data = match data {
            Some(data) => data,
            None => ProjectDirs::from("", "", "AimLabs")
                .context("ta session n'a pas de dossier de données : choisis-en un avec --data")?
                .data_dir()
                .to_owned(),
        };
        Ok(Self { root, data })
    }

    pub fn assets(&self) -> PathBuf {
        self.root.join("assets/ka")
    }

    pub fn manifest(&self) -> PathBuf {
        self.root.join("Cargo.toml")
    }

    pub fn bots(&self) -> PathBuf {
        self.root.join("bots")
    }
}

/// Le premier dossier qui contient les modèles, en remontant depuis `start`.
fn root_above(start: &Path) -> Option<PathBuf> {
    start.ancestors().find(|dir| dir.join("assets/ka/catalog.json").is_file()).map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_is_found_from_any_folder_below() {
        let root = tempfile::tempdir().unwrap();
        let deep = root.path().join("target/release/deps");
        std::fs::create_dir_all(&deep).unwrap();
        assert_eq!(root_above(&deep), None);
        std::fs::create_dir_all(root.path().join("assets/ka")).unwrap();
        std::fs::write(root.path().join("assets/ka/catalog.json"), "{}").unwrap();
        assert_eq!(root_above(&deep).as_deref(), Some(root.path()));
    }
}
