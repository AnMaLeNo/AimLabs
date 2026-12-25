//! Le dossier des données : des fichiers écrits d'un coup, et mis de côté quand ils sont abîmés.
//!
//! ```text
//! settings.json               les réglages
//! runs/<nom>.json             un résultat d'épreuve
//! sessions/<nom>.recording    une partie enregistrée (`.ongoing` tant qu'elle ne l'est pas en entier)
//! reference.json              la référence humaine, et les parties qui la font
//! models/<nom>.json           l'en-tête d'un modèle, à côté de ses poids
//! remote-code                 le code qui ouvre l'interface aux autres machines
//! in-use                      vide ; le jeu qui se sert de ce dossier le tient verrouillé
//! damaged/                    ce qui n'a pas pu être lu
//! ```

use std::collections::BTreeMap;
use std::fs::{self, DirEntry, File, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::SystemTime;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::reason;
use crate::journal::Journal;

pub struct Disk {
    root: PathBuf,
    journal: Arc<Journal>,
    /// L'interface sait déjà que des fichiers étaient abîmés.
    damage_told: AtomicBool,
}

impl Disk {
    pub const RUNS: &str = "runs";
    pub const SESSIONS: &str = "sessions";
    pub const MODELS: &str = "models";
    /// Où vont les fichiers illisibles, au lieu d'être effacés.
    const DAMAGED: &str = "damaged";

    pub fn open(root: PathBuf, journal: Arc<Journal>) -> io::Result<Self> {
        for folder in [Self::RUNS, Self::SESSIONS, Self::MODELS] {
            fs::create_dir_all(root.join(folder))?;
        }
        // Un programme lancé d'un autre dossier reçoit certains de ces chemins : ils ne doivent pas dépendre du nôtre.
        Ok(Self { root: std::path::absolute(root)?, journal, damage_told: AtomicBool::new(false) })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn write_json(&self, path: &Path, value: &impl Serialize) -> io::Result<()> {
        replace(path, &serde_json::to_vec(value)?, false)
    }

    /// `None` : il n'existe pas, ou il était abîmé et vient d'être mis de côté.
    pub fn read_json<T: DeserializeOwned>(&self, path: &Path) -> Option<T> {
        let bytes = self.read(path)?;
        serde_json::from_slice(&bytes).map_err(|error| self.set_aside(path, &error.to_string())).ok()
    }

    /// Un fichier dont tout dépend : s'il était illisible, `loss` dit à la personne ce qu'elle y perd.
    pub fn read_precious<T: DeserializeOwned + Default>(&self, name: &str, loss: &str) -> T {
        let path = self.path(name);
        let existed = path.exists();
        let read = self.read(&path).map(|bytes| serde_json::from_slice(&bytes));
        let value = read.and_then(|read| read.map_err(|error| self.shelve(&path, &error.to_string())).ok());
        if existed && value.is_none() {
            self.journal.notices().give(&format!("{loss} Le journal des bots dit ce qu'est devenu l'ancien fichier."));
        }
        value.unwrap_or_default()
    }

    /// `None` : il n'existe pas, ou le disque refuse de le rendre.
    pub fn read(&self, path: &Path) -> Option<Vec<u8>> {
        match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.journal.note(&format!("{} n'a pas pu être lu : {}.", self.shown(path), reason(&error)));
                None
            }
        }
    }

    /// Range un fichier illisible à part, où il ne gêne plus et où on peut encore l'examiner.
    pub fn set_aside(&self, path: &Path, why: &str) {
        self.shelve(path, why);
        // Il peut y en avoir mille : l'interface ne le dit qu'une fois.
        if !self.damage_told.swap(true, Ordering::Relaxed) {
            let told = "Des fichiers abîmés ont été mis de côté : le journal des bots dit lesquels, et où ils sont.";
            self.journal.notices().give(told);
        }
    }

    fn shelve(&self, path: &Path, why: &str) {
        let shown = self.shown(path);
        let shelf = self.root.join(Self::DAMAGED);
        let name = shown.replace(['/', '\\'], "-");
        let place = (0..)
            .map(|copy| shelf.join(if copy == 0 { name.clone() } else { format!("{name}.{copy}") }))
            .find(|place| !place.exists())
            .unwrap_or_else(|| shelf.join(&name));
        match fs::create_dir_all(&shelf).and_then(|()| fs::rename(path, &place)) {
            Ok(()) => self.journal.note(&format!("{shown} est abîmé ({why}). Il est gardé dans {}.", place.display())),
            Err(error) => {
                self.journal.note(&format!("{shown} est abîmé ({why}) et n'a pas pu être rangé : {}.", reason(&error)))
            }
        }
    }

    /// Le chemin tel qu'on le montre : depuis le dossier des données.
    fn shown(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).unwrap_or(path).display().to_string()
    }
}

/// Écrit un fichier en entier ou pas du tout : une coupure laisse l'ancien. `private` : lisible par son propriétaire
/// seul.
pub fn replace(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Le numéro du processus : un autre labo peut servir le même dossier.
    let draft =
        path.with_file_name(format!(".{name}.{}-{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let written = create(&draft, private)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&draft, path));
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written
}

fn create(path: &Path, private: bool) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    // Sous Windows, le dossier d'une personne n'est déjà lisible que par elle.
    #[cfg(not(unix))]
    let _ = private;
    options.open(path)
}

/// Un fichier trouvé, et de quoi voir s'il a changé depuis.
pub struct Found {
    /// Son nom, sans l'extension.
    pub name: String,
    pub path: PathBuf,
    stamp: Stamp,
}

type Stamp = (Option<SystemTime>, u64);

impl Found {
    pub fn new(name: String, path: PathBuf, metadata: &Metadata) -> Self {
        Self { name, path, stamp: (metadata.modified().ok(), metadata.len()) }
    }
}

/// Les fichiers `*.<extension>` d'un dossier. Une erreur ne dit pas qu'il est vide : ce qu'on en savait reste vrai.
pub fn files(folder: &Path, extension: &str) -> io::Result<Vec<Found>> {
    let found = |entry: DirEntry| {
        let name = entry.file_name().into_string().ok()?;
        let stem = name.strip_suffix(extension)?.strip_suffix('.')?;
        // Un brouillon commence par un point.
        let named = !stem.is_empty() && !stem.starts_with('.');
        // Sous Windows, le listage du dossier donne déjà ces informations : les redemander coûterait une ouverture.
        named.then(|| Some(Found::new(stem.to_owned(), entry.path(), &entry.metadata().ok()?))).flatten()
    };
    Ok(entries(folder)?.into_iter().filter_map(found).collect())
}

/// Ce que contient un dossier. Rien, s'il n'existe pas.
pub fn entries(folder: &Path) -> io::Result<Vec<DirEntry>> {
    match fs::read_dir(folder) {
        Ok(entries) => entries.collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Ce que disent les fichiers d'un dossier. Chacun n'est relu que s'il a changé : regarder mille résultats ne coûte que
/// la liste du dossier.
pub struct Folder<T> {
    known: BTreeMap<String, Known<T>>,
}

struct Known<T> {
    stamp: Stamp,
    /// `None` : le fichier ne disait rien d'utilisable.
    said: Option<T>,
}

impl<T> Default for Folder<T> {
    fn default() -> Self {
        Self { known: BTreeMap::new() }
    }
}

impl<T> Folder<T> {
    /// Rend `true` si quelque chose a changé depuis la dernière fois.
    pub fn refresh(&mut self, files: Vec<Found>, mut read: impl FnMut(&str, &Path) -> Option<T>) -> bool {
        let mut before = std::mem::take(&mut self.known);
        let mut changed = false;
        for Found { name, path, stamp } in files {
            let known = before.remove(&name).filter(|known| known.stamp == stamp).unwrap_or_else(|| {
                changed = true;
                Known { stamp, said: read(&name, &path) }
            });
            self.known.insert(name, known);
        }
        changed || !before.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.known.iter().filter_map(|(name, known)| Some((name.as_str(), known.said.as_ref()?)))
    }

    pub fn get(&self, name: &str) -> Option<&T> {
        self.known.get(name)?.said.as_ref()
    }

    /// Oublie tout : les fichiers seront relus.
    pub fn forget(&mut self) {
        self.known.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> (tempfile::TempDir, Disk) {
        let scratch = tempfile::tempdir().unwrap();
        let disk = Disk::open(scratch.path().join("data"), Arc::default()).unwrap();
        (scratch, disk)
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_never_overwrites_another() {
        let (_scratch, disk) = disk();
        let path = disk.path("settings.json");
        for damage in ["{\"stage\":", "pas du JSON"] {
            fs::write(&path, damage).unwrap();
            assert_eq!(disk.read_json::<Vec<u8>>(&path), None);
            assert!(!path.exists());
        }
        let kept = |name: &str| fs::read_to_string(disk.path(Disk::DAMAGED).join(name)).unwrap();
        assert_eq!(kept("settings.json"), "{\"stage\":");
        assert_eq!(kept("settings.json.1"), "pas du JSON");
    }

    #[test]
    fn a_write_leaves_no_draft_behind() {
        let (_scratch, disk) = disk();
        disk.write_json(&disk.path("runs/a.json"), &1).unwrap();
        disk.write_json(&disk.path("runs/a.json"), &2).unwrap();
        assert_eq!(disk.read_json::<u8>(&disk.path("runs/a.json")), Some(2));
        assert_eq!(fs::read_dir(disk.path("runs")).unwrap().count(), 1);
        assert!(disk.write_json(&disk.path("nulle-part/a.json"), &1).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_for_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let (_scratch, disk) = disk();
        replace(&disk.path("secret"), b"x", true).unwrap();
        assert_eq!(fs::metadata(disk.path("secret")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_folder_reads_a_file_again_only_when_it_changes() {
        let (_scratch, disk) = disk();
        let runs = disk.path(Disk::RUNS);
        fs::write(runs.join("a.json"), "1").unwrap();
        fs::write(runs.join("b.json"), "2").unwrap();
        fs::write(runs.join(".c.json.1-1.tmp"), "brouillon").unwrap();
        let mut folder = Folder::default();
        let mut refresh = |expected_reads: &[&str]| {
            let mut reads = Vec::new();
            let changed = folder.refresh(files(&runs, "json").unwrap(), |name, path| {
                reads.push(name.to_owned());
                fs::read_to_string(path).ok()
            });
            reads.sort();
            assert_eq!(reads, expected_reads);
            let said: Vec<_> = folder.iter().map(|(name, text)| format!("{name}={text}")).collect();
            (changed, said.join(" "))
        };
        assert_eq!(refresh(&["a", "b"]), (true, "a=1 b=2".into()));
        assert_eq!(refresh(&[]), (false, "a=1 b=2".into()));
        fs::write(runs.join("a.json"), "10").unwrap();
        assert_eq!(refresh(&["a"]), (true, "a=10 b=2".into()));
        fs::remove_file(runs.join("b.json")).unwrap();
        assert_eq!(refresh(&[]), (true, "a=10".into()));
    }
}
