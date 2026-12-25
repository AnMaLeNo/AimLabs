//! Les parties enregistrées, ce que leur analyse en dit, et celles qui servent de référence humaine.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aimlabs_core::behavior::{BehaviorReport, Reference, SessionSummary};
use serde::{Deserialize, Serialize};

use crate::disk::{self, Disk, Folder, files};
use crate::error::ApiError;
use crate::id::Id;
use crate::lock;

/// L'analyse d'une partie enregistrée. Le labo garde les enregistrements tels que le jeu les lui donne : elle seule en
/// connaît la forme.
pub trait Analysis: Send + Sync + 'static {
    /// À augmenter quand un même enregistrement ne donne plus le même rapport : ceux qui sont gardés sont alors refaits.
    fn version(&self) -> u32;

    /// Le rapport d'une partie, comparée à la référence s'il y en a une. Une erreur dit que l'enregistrement est
    /// illisible : il est mis de côté. Le labo remplit lui-même `session.id` et `session.in_reference`.
    fn report(&self, recording: &[u8], reference: Option<&Reference>) -> Result<BehaviorReport, String>;

    /// Ce que ces parties donnent comme référence, ou pourquoi elles n'en font pas une, en une phrase à montrer. Le labo
    /// remplit lui-même `sessions`.
    fn reference(&self, recordings: &[Vec<u8>]) -> Result<Reference, String>;
}

pub struct Sessions {
    disk: Arc<Disk>,
    analysis: Box<dyn Analysis>,
    reference: Mutex<Reference>,
    /// Peut rester verrouillé longtemps : le temps de refaire toutes les analyses, après un changement de référence.
    summaries: Mutex<Folder<SessionSummary>>,
}

/// Un rapport gardé à côté de son enregistrement (`sessions/<nom>.json`), pour ne pas refaire l'analyse à chaque fois.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// Ce dont il dépend en plus de l'enregistrement : voir [`Sessions::stamp`].
    stamp: String,
    report: BehaviorReport,
}

impl Sessions {
    const RECORDING: &str = "recording";
    const REFERENCE: &str = "reference.json";

    pub fn new(disk: Arc<Disk>, analysis: Box<dyn Analysis>) -> Self {
        let reference = disk.read_json(&disk.path(Self::REFERENCE)).unwrap_or_default();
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

    pub fn save(&self, id: &Id, recording: &[u8]) -> io::Result<()> {
        disk::replace(&self.path(id, Self::RECORDING), recording, false)
    }

    pub fn remove(&self, id: &Id) -> Result<(), ApiError> {
        if self.reference().sessions.iter().any(|session| session == id.as_str()) {
            return Err(ApiError::conflict(
                "Cette partie sert de référence humaine : retire-la d'abord de la référence.",
            ));
        }
        let removed = std::fs::remove_file(self.path(id, Self::RECORDING));
        let _ = std::fs::remove_file(self.path(id, "json"));
        removed.map_err(|error| match error.kind() {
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
        let recordings = sessions.iter().map(|session| {
            Id::parse(session).and_then(|id| self.disk.read(&self.path(&id, Self::RECORDING))).ok_or_else(unknown)
        });
        let recordings = recordings.collect::<Result<Vec<_>, _>>()?;
        let made = if recordings.is_empty() { Ok(Reference::default()) } else { self.analysis.reference(&recordings) };
        let reference = Reference { sessions, ..made.map_err(ApiError::conflict)? };
        self.disk
            .write_json(&self.disk.path(Self::REFERENCE), &reference)
            .map_err(|error| ApiError::internal(format!("La référence n'a pas pu être enregistrée : {error}")))?;
        *lock(&self.reference) = reference.clone();
        // Toutes les notes dépendent de la référence.
        lock(&self.summaries).forget();
        Ok(reference)
    }

    fn report_against(&self, id: &Id, reference: &Reference) -> Option<BehaviorReport> {
        let stamp = self.stamp(reference);
        let kept_at = self.path(id, "json");
        // Illisible (une ancienne version, une coupure), il se refait comme s'il n'existait pas.
        let kept = std::fs::read(&kept_at).ok().and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
        if let Some(kept) = kept.filter(|kept| kept.stamp == stamp) {
            return Some(kept.report);
        }
        let path = self.path(id, Self::RECORDING);
        let recording = self.disk.read(&path)?;
        let compared_to = (!reference.sessions.is_empty()).then_some(reference);
        let mut report =
            self.analysis.report(&recording, compared_to).map_err(|error| self.disk.set_aside(&path, &error)).ok()?;
        report.session.id = id.to_string();
        report.session.in_reference = reference.sessions.contains(&report.session.id);
        // S'il ne peut pas être gardé, il sera refait.
        let _ = self.disk.write_json(&kept_at, &Kept { stamp, report: report.clone() });
        Some(report)
    }

    /// Change dès qu'un même enregistrement peut donner un autre rapport : l'analyse, ou la référence.
    fn stamp(&self, reference: &Reference) -> String {
        let mut hasher = DefaultHasher::new();
        self.analysis.version().hash(&mut hasher);
        serde_json::to_string(reference).unwrap_or_default().hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    fn path(&self, id: &Id, extension: &str) -> PathBuf {
        self.disk.path(Disk::SESSIONS).join(format!("{id}.{extension}"))
    }
}

pub fn unknown() -> ApiError {
    ApiError::not_found("Cette partie enregistrée n'existe pas, ou plus.")
}
