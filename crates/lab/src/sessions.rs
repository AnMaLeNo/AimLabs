//! Les parties enregistrées, ce que leur analyse en dit, et celles qui servent de référence humaine.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use aimlabs_core::behavior::{BehaviorReport, Reference, SessionSummary};

use crate::disk::{Disk, Folder, Found, files};
use crate::error::ApiError;
use crate::id::Id;
use crate::lock;

/// L'analyse d'une partie enregistrée. Le labo garde les enregistrements tels que le jeu les lui donne : elle seule en
/// connaît la forme. Une erreur dit qu'un enregistrement est illisible.
pub trait Analysis: Send + Sync + 'static {
    /// Le rapport de la partie `id`, commencée à `started_at` (secondes depuis 1970) et comparée à `reference`, vide s'il
    /// n'y en a pas.
    fn report(
        &self,
        id: &str,
        started_at: u64,
        recording: &[u8],
        reference: &Reference,
    ) -> Result<BehaviorReport, String>;

    /// La référence que donnent ces parties, chacune avec son nom.
    fn reference(&self, sessions: Vec<(String, Vec<u8>)>) -> Result<Reference, String>;
}

pub struct Sessions {
    disk: Arc<Disk>,
    analysis: Box<dyn Analysis>,
    reference: Mutex<Reference>,
    /// Peut rester verrouillé longtemps : le temps de refaire toutes les analyses, après un changement de référence.
    summaries: Mutex<Folder<SessionSummary>>,
}

impl Sessions {
    const RECORDING: &str = "recording";
    /// Une partie qui s'enregistre encore.
    const ONGOING: &str = "ongoing";
    const REFERENCE: &str = "reference.json";

    pub fn new(disk: Arc<Disk>, analysis: Box<dyn Analysis>) -> Self {
        let reference = disk.read_json(&disk.path(Self::REFERENCE)).unwrap_or_default();
        // Le jeu s'est arrêté sans les finir : elles se lisent jusqu'à leur dernier morceau.
        for Found { path, .. } in files(&disk.path(Disk::SESSIONS), Self::ONGOING) {
            let _ = fs::rename(&path, path.with_extension(Self::RECORDING));
        }
        Self { disk, analysis, reference: Mutex::new(reference), summaries: Mutex::default() }
    }

    /// Les plus récentes d'abord.
    pub fn list(&self) -> Vec<SessionSummary> {
        let mut summaries = lock(&self.summaries);
        // Lue sous ce verrou : si elle change ensuite, `choose` fera oublier ce qui est calculé ici.
        let reference = self.reference();
        summaries.refresh(files(&self.disk.path(Disk::SESSIONS), Self::RECORDING), |name, _| {
            Some(self.report_against(&Id::parse(name)?, &reference)?.session)
        });
        let mut sessions: Vec<_> = summaries.iter().map(|(_, session)| session.clone()).collect();
        sessions.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        sessions
    }

    pub fn report(&self, id: &Id) -> Option<BehaviorReport> {
        self.report_against(id, &self.reference())
    }

    /// Commence le fichier d'une partie. Elle n'est dans la liste qu'une fois finie.
    pub fn begin(&self, started_at: u64) -> io::Result<Ongoing> {
        let path = self.path(&Id::new(started_at));
        Ok(Ongoing { file: File::create_new(path.with_extension(Self::ONGOING))?, path })
    }

    pub fn remove(&self, id: &Id) -> Result<(), ApiError> {
        if self.reference().sessions.iter().any(|session| session == id.as_str()) {
            return Err(ApiError::conflict(
                "Cette partie sert de référence humaine : retire-la d'abord de la référence.",
            ));
        }
        fs::remove_file(self.path(id)).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => unknown(),
            _ => ApiError::internal(format!("Cette partie n'a pas pu être supprimée : {error}")),
        })
    }

    pub fn reference(&self) -> Reference {
        lock(&self.reference).clone()
    }

    /// Refait la référence avec ces parties-là. Aucune : il n'y a plus de référence.
    pub fn choose(&self, mut sessions: Vec<String>) -> Result<Reference, ApiError> {
        sessions.sort();
        sessions.dedup();
        let recordings = sessions.into_iter().map(|session| {
            let recording = Id::parse(&session).and_then(|id| self.disk.read(&self.path(&id)));
            recording.map(|recording| (session, recording)).ok_or_else(unknown)
        });
        let recordings = recordings.collect::<Result<Vec<_>, _>>()?;
        let reference = if recordings.is_empty() {
            Reference::default()
        } else {
            self.analysis.reference(recordings).map_err(ApiError::conflict)?
        };
        self.disk
            .write_json(&self.disk.path(Self::REFERENCE), &reference)
            .map_err(|error| ApiError::internal(format!("La référence n'a pas pu être enregistrée : {error}")))?;
        *lock(&self.reference) = reference.clone();
        // Toutes les notes en dépendent.
        lock(&self.summaries).forget();
        Ok(reference)
    }

    fn report_against(&self, id: &Id, reference: &Reference) -> Option<BehaviorReport> {
        let path = self.path(id);
        let recording = self.disk.read(&path)?;
        let started_at = id.started_at().or_else(|| written_at(&path)).unwrap_or_default();
        let report = self.analysis.report(id.as_str(), started_at, &recording, reference);
        report.map_err(|error| self.disk.set_aside(&path, &error)).ok()
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.disk.path(Disk::SESSIONS).join(format!("{id}.{}", Self::RECORDING))
    }
}

/// Une partie qui s'enregistre.
pub struct Ongoing {
    file: File,
    /// Où elle ira une fois finie.
    path: PathBuf,
}

impl Ongoing {
    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }

    pub fn finish(self) -> io::Result<()> {
        self.file.sync_all()?;
        match fs::rename(self.path.with_extension(Sessions::ONGOING), &self.path) {
            // Un autre labo ouvert sur ce dossier l'a crue abandonnée, et l'a déjà rangée.
            Err(_) if self.path.exists() => Ok(()),
            renamed => renamed,
        }
    }
}

fn written_at(path: &Path) -> Option<u64> {
    Some(fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

pub fn unknown() -> ApiError {
    ApiError::not_found("Cette partie enregistrée n'existe pas, ou plus.")
}
