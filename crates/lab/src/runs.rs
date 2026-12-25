//! Les résultats d'épreuves : un fichier chacun, `runs/<nom>.json`, jamais modifié ensuite.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aimlabs_core::run::{Run, RunSummary};

use crate::disk::{Disk, Folder, files};
use crate::id::Id;
use crate::lock;

pub struct Runs {
    disk: Arc<Disk>,
    summaries: Mutex<Folder<RunSummary>>,
}

impl Runs {
    pub fn new(disk: Arc<Disk>) -> Self {
        Self { disk, summaries: Mutex::default() }
    }

    /// Les plus récents d'abord. La première fois, lit tous les fichiers ; ensuite, seulement les nouveaux.
    pub fn list(&self) -> Vec<RunSummary> {
        let mut summaries = lock(&self.summaries);
        summaries.refresh(files(&self.disk.path(Disk::RUNS), "json"), |name, _| {
            Some(RunSummary::from(&self.get(&Id::parse(name)?)?))
        });
        let mut runs: Vec<_> = summaries.iter().map(|(_, run)| run.clone()).collect();
        runs.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        runs
    }

    pub fn get(&self, id: &Id) -> Option<Run> {
        let run: Run = self.disk.read_json(&self.path(id))?;
        // Un fichier renommé ou copié à la main porte le nom qu'on lui a donné.
        Some(Run { id: id.to_string(), ..run })
    }

    pub fn save(&self, run: &Run) -> io::Result<()> {
        self.disk.write_json(&self.path(&Id::parse(&run.id).ok_or(io::ErrorKind::InvalidFilename)?), run)
    }

    pub fn remove(&self, id: &Id) -> io::Result<()> {
        std::fs::remove_file(self.path(id))
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.disk.path(Disk::RUNS).join(format!("{id}.json"))
    }
}
