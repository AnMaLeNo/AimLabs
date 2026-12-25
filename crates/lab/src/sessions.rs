//! Les parties enregistrées, ce que leur analyse en dit, et celles qui servent de référence humaine.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use aimlabs_core::behavior::{self, BehaviorReport, Recording, Reference, SessionSummary};

use crate::disk::{Disk, Folder, Found, files};
use crate::error::{ApiError, reason};
use crate::id::Id;
use crate::lock;
use crate::news::{News, Reader};

pub struct Sessions {
    disk: Arc<Disk>,
    reference: Mutex<Reference>,
    /// Les parties finies. Peut rester verrouillé longtemps : le temps de refaire toutes les analyses, après un
    /// changement de référence.
    summaries: Mutex<Folder<SessionSummary>>,
    ongoing: Mutex<InProgress>,
    news: News<SessionSummary>,
}

/// Les parties qui s'enregistrent ici, et ce qu'on en a dit la dernière fois.
#[derive(Default)]
struct InProgress {
    names: BTreeSet<Id>,
    summaries: Folder<SessionSummary>,
}

impl Sessions {
    const RECORDING: &str = "recording";
    /// Une partie qui s'enregistre encore.
    const ONGOING: &str = "ongoing";
    const REFERENCE: &str = "reference.json";

    /// `alone` : aucun jeu n'est ouvert sur ce dossier. Les parties qu'on y trouve commencées n'ont donc pas été finies :
    /// elles se lisent jusqu'à leur dernier morceau.
    pub fn new(disk: Arc<Disk>, alone: bool) -> Self {
        let loss =
            "La référence humaine était illisible : choisis de nouveau, dans Comportement, les parties qui la font.";
        let reference = disk.read_precious(Self::REFERENCE, loss);
        if alone {
            for Found { path, .. } in files(&disk.path(Disk::SESSIONS), Self::ONGOING).into_iter().flatten() {
                let _ = fs::rename(&path, path.with_extension(Self::RECORDING));
            }
        }
        let (summaries, ongoing, news) = Default::default();
        Self { disk, reference: Mutex::new(reference), summaries, ongoing, news }
    }

    /// Les parties qui commenceront, avanceront et se garderont désormais, et celles dont la note changera.
    pub fn told(&self) -> Reader<SessionSummary> {
        self.news.reader()
    }

    /// Les plus récentes d'abord, celles qui s'enregistrent comprises. Celles qui ne sont pas jugées, ou plus, le sont au
    /// passage ; une note qui en change s'annonce.
    pub fn list(&self) -> Vec<SessionSummary> {
        // Avant de lire le dossier : celle qui se finit entre-temps s'y retrouvera.
        let ongoing = self.follow();
        let mut summaries = lock(&self.summaries);
        // Lue sous ce verrou : si elle change ensuite, `choose` fera oublier ce qui est calculé ici.
        let reference = self.reference();
        if let Ok(files) = files(&self.disk.path(Disk::SESSIONS), Self::RECORDING) {
            summaries.refresh(files, |name, _| {
                let session = self.report_finished(&Id::parse(name)?, &reference)?.session;
                self.news.observe(name, &session);
                Some(session)
            });
        }
        let mut sessions: Vec<_> = summaries.iter().map(|(_, session)| session.clone()).collect();
        sessions.extend(ongoing.into_iter().filter(|session| summaries.get(&session.id).is_none()));
        sessions.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        sessions
    }

    /// Regarde où en sont les parties qui s'enregistrent, et annonce celles qui ont avancé.
    pub fn follow(&self) -> Vec<SessionSummary> {
        // Verrouillé jusqu'au bout : une partie ne peut pas se finir ici pendant qu'on l'annonce encore en cours.
        let InProgress { names, summaries } = &mut *lock(&self.ongoing);
        let found = names.iter().filter_map(|id| {
            let path = self.unfinished(id);
            let metadata = path.metadata().ok()?;
            Some(Found::new(id.to_string(), path, &metadata))
        });
        summaries.refresh(found.collect(), |name, _| {
            let session = self.report_ongoing(&Id::parse(name)?)?.session;
            self.news.announce(name, session.clone());
            Some(session)
        });
        summaries.iter().map(|(_, session)| session.clone()).collect()
    }

    /// Annonce une partie qui vient d'être gardée. Peut attendre longtemps le verrou des notes.
    pub fn announce(&self, id: &Id) {
        // Sous le même verrou que la liste : une note faite avec l'ancienne référence ne doit pas passer après la
        // nouvelle.
        let _judging = lock(&self.summaries);
        if let Some(report) = self.report_finished(id, &self.reference()) {
            self.news.announce(id.as_str(), report.session);
        }
    }

    pub fn report(&self, id: &Id) -> Option<BehaviorReport> {
        self.report_ongoing(id).or_else(|| self.report_finished(id, &self.reference()))
    }

    /// Commence le fichier d'une partie.
    pub fn begin(&self, started_at: u64) -> io::Result<Ongoing> {
        let id = Id::new(started_at);
        let file = File::create_new(self.unfinished(&id))?;
        lock(&self.ongoing).names.insert(id.clone());
        Ok(Ongoing { id, file })
    }

    /// Range une partie : elle ne s'enregistre plus, quoi qu'en dise le disque.
    pub fn finish(&self, Ongoing { id, file }: Ongoing) -> io::Result<()> {
        let written = file.sync_all();
        let mut ongoing = lock(&self.ongoing);
        ongoing.names.remove(&id);
        match fs::rename(self.unfinished(&id), self.path(&id)) {
            // Un autre labo, ouvert à un instant où aucun jeu ne tenait ce dossier, l'a crue abandonnée et déjà rangée.
            Err(_) if self.path(&id).exists() => written,
            renamed => renamed.and(written),
        }
    }

    pub fn remove(&self, id: &Id) -> Result<(), ApiError> {
        if self.reference().sessions.iter().any(|session| session == id.as_str()) {
            return Err(ApiError::conflict(
                "Cette partie sert de référence humaine : retire-la d'abord de la référence.",
            ));
        }
        if self.is_ongoing(id) {
            return Err(ApiError::conflict(
                "Cette partie s'enregistre encore : elle pourra se supprimer une fois finie.",
            ));
        }
        fs::remove_file(self.path(id)).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => unknown(),
            _ => ApiError::internal(format!("Cette partie n'a pas pu être supprimée : {}.", reason(&error))),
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
        if sessions.iter().filter_map(|session| Id::parse(session)).any(|id| self.is_ongoing(&id)) {
            return Err(ApiError::conflict(
                "Une de ces parties s'enregistre encore : elle pourra servir de référence une fois finie.",
            ));
        }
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
        let written = self.disk.write_json(&self.disk.path(Self::REFERENCE), &reference);
        written.map_err(|error| {
            ApiError::internal(format!("La référence n'a pas pu être enregistrée : {}.", reason(&error)))
        })?;
        *lock(&self.reference) = reference.clone();
        summaries.forget();
        Ok(reference)
    }

    fn report_finished(&self, id: &Id, reference: &Reference) -> Option<BehaviorReport> {
        let recording = self.read(id)?;
        let started_at = id.started_at().or_else(|| written_at(&self.path(id))).unwrap_or_default();
        Some(behavior::report(id.as_str(), started_at, &recording, reference))
    }

    /// Ce que dit déjà une partie qui s'enregistre. `None` : elle est finie, ou si jeune que rien n'est encore écrit.
    fn report_ongoing(&self, id: &Id) -> Option<BehaviorReport> {
        let recording = Recording::read(&fs::read(self.unfinished(id)).ok()?[..]).ok()?;
        let mut report = behavior::report(id.as_str(), id.started_at()?, &recording, &self.reference());
        report.session.ongoing = true;
        Some(report)
    }

    fn is_ongoing(&self, id: &Id) -> bool {
        lock(&self.ongoing).names.contains(id)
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

    /// Où elle s'écrit avant d'être finie.
    fn unfinished(&self, id: &Id) -> PathBuf {
        self.path(id).with_extension(Self::ONGOING)
    }
}

/// Une partie qui s'enregistre.
pub struct Ongoing {
    pub id: Id,
    file: File,
}

impl Ongoing {
    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }
}

fn written_at(path: &Path) -> Option<u64> {
    Some(fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

pub fn unknown() -> ApiError {
    ApiError::not_found("Cette partie enregistrée n'existe pas, ou plus.")
}
