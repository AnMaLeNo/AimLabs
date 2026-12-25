//! Les parties enregistrées, ce que leur analyse en dit, et celles qui servent de référence humaine.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use aimlabs_core::behavior::{self, BehaviorReport, Recording, Reference, SessionSummary};

use crate::disk::{Disk, Folder, Found, files};
use crate::error::ApiError;
use crate::id::Id;
use crate::lock;
use crate::news::{News, Reader};

pub struct Sessions {
    disk: Arc<Disk>,
    reference: Mutex<Reference>,
    /// Peut rester verrouillé longtemps : le temps de refaire toutes les analyses, après un changement de référence.
    summaries: Mutex<Folder<SessionSummary>>,
    news: News<SessionSummary>,
}

impl Sessions {
    const RECORDING: &str = "recording";
    /// Une partie qui s'enregistre encore.
    const ONGOING: &str = "ongoing";
    const REFERENCE: &str = "reference.json";

    pub fn new(disk: Arc<Disk>) -> Self {
        let reference = disk.read_json(&disk.path(Self::REFERENCE)).unwrap_or_default();
        for Found { path, .. } in files(&disk.path(Disk::SESSIONS), Self::ONGOING) {
            // Un jeu ouvert à côté tient encore la sienne. Celles que personne ne tient n'ont pas été finies : elles se
            // lisent jusqu'à leur dernier morceau.
            if File::open(&path).is_ok_and(|file| file.try_lock().is_ok()) {
                let _ = fs::rename(&path, path.with_extension(Self::RECORDING));
            }
        }
        Self { disk, reference: Mutex::new(reference), summaries: Mutex::default(), news: News::default() }
    }

    /// Les parties qui se garderont désormais, et celles dont la note changera.
    pub fn saved(&self) -> Reader<SessionSummary> {
        self.news.reader()
    }

    /// Les plus récentes d'abord. Celles qui ne sont pas jugées, ou plus, le sont au passage ; une note qui en change
    /// s'annonce.
    pub fn list(&self) -> Vec<SessionSummary> {
        let mut summaries = lock(&self.summaries);
        // Lue sous ce verrou : si elle change ensuite, `choose` fera oublier ce qui est calculé ici.
        let reference = self.reference();
        summaries.refresh(files(&self.disk.path(Disk::SESSIONS), Self::RECORDING), |name, _| {
            let session = self.report_against(&Id::parse(name)?, &reference)?.session;
            self.news.observe(name, &session);
            Some(session)
        });
        let mut sessions: Vec<_> = summaries.iter().map(|(_, session)| session.clone()).collect();
        sessions.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        sessions
    }

    /// Annonce une partie qui vient d'être gardée. Peut attendre longtemps le verrou des notes.
    pub fn announce(&self, id: &Id) {
        // Sous le même verrou que la liste : une note faite avec l'ancienne référence ne doit pas passer après la
        // nouvelle.
        let _judging = lock(&self.summaries);
        if let Some(report) = self.report(id) {
            self.news.announce(id.as_str(), report.session);
        }
    }

    pub fn report(&self, id: &Id) -> Option<BehaviorReport> {
        self.report_against(id, &self.reference())
    }

    /// Commence le fichier d'une partie. Elle n'est dans la liste qu'une fois finie.
    pub fn begin(&self, started_at: u64) -> io::Result<Ongoing> {
        let id = Id::new(started_at);
        let path = self.path(&id);
        let file = File::create_new(path.with_extension(Self::ONGOING))?;
        // Un autre labo ouvert sur ce dossier (`aimlabs runs` pendant la partie) voit ainsi qu'elle n'est pas abandonnée.
        // Certains disques ne savent pas le faire : au pire, il la range avant qu'elle soit finie.
        let _ = file.try_lock();
        Ok(Ongoing { id, file, path })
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
        })?;
        self.news.forget(id.as_str());
        Ok(())
    }

    pub fn reference(&self) -> Reference {
        lock(&self.reference).clone()
    }

    /// Refait la référence avec ces parties-là. Aucune : il n'y a plus de référence.
    pub fn choose(&self, mut sessions: Vec<String>) -> Result<Reference, ApiError> {
        sessions.sort();
        sessions.dedup();
        let mut all_read = true;
        // Une par une : ensemble, des heures de jeu tiendraient beaucoup de mémoire.
        let recordings = sessions.into_iter().map_while(|session| {
            let recording = Id::parse(&session).and_then(|id| self.read(&id));
            all_read = recording.is_some();
            Some((session, recording?))
        });
        let reference = Reference::from_sessions(recordings);
        if !all_read {
            return Err(unknown());
        }
        // D'un seul tenant : deux personnes peuvent la choisir en même temps, et toutes les notes en dépendent.
        let mut summaries = lock(&self.summaries);
        self.disk
            .write_json(&self.disk.path(Self::REFERENCE), &reference)
            .map_err(|error| ApiError::internal(format!("La référence n'a pas pu être enregistrée : {error}")))?;
        *lock(&self.reference) = reference.clone();
        summaries.forget();
        Ok(reference)
    }

    fn report_against(&self, id: &Id, reference: &Reference) -> Option<BehaviorReport> {
        let recording = self.read(id)?;
        let started_at = id.started_at().or_else(|| written_at(&self.path(id))).unwrap_or_default();
        Some(behavior::report(id.as_str(), started_at, &recording, reference))
    }

    /// `None` : elle n'existe pas, ou elle est illisible et vient d'être mise de côté.
    fn read(&self, id: &Id) -> Option<Recording> {
        let path = self.path(id);
        let bytes = self.disk.read(&path)?;
        Recording::read(&bytes[..]).map_err(|error| self.disk.set_aside(&path, &error.to_string())).ok()
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.disk.path(Disk::SESSIONS).join(format!("{id}.{}", Self::RECORDING))
    }
}

/// Une partie qui s'enregistre.
pub struct Ongoing {
    pub id: Id,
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
