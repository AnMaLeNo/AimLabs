//! Les résultats d'épreuves : un fichier chacun, `runs/<nom>.json`, jamais modifié ensuite. Ceux que le disque refuse
//! attendent en mémoire, où ils se lisent comme les autres.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aimlabs_core::run::{Run, RunSummary};

use crate::disk::{Disk, Folder, files};
use crate::id::Id;
use crate::lock;
use crate::news::{News, Reader};

pub struct Runs {
    disk: Arc<Disk>,
    summaries: Mutex<Folder<RunSummary>>,
    /// Ceux que le disque n'a pas encore acceptés, par nom.
    waiting: Mutex<BTreeMap<String, Run>>,
    news: News<RunSummary>,
}

impl Runs {
    pub fn new(disk: Arc<Disk>) -> Self {
        Self { disk, summaries: Mutex::default(), waiting: Mutex::default(), news: News::default() }
    }

    /// Les résultats qui s'enregistreront désormais.
    pub fn saved(&self) -> Reader<RunSummary> {
        self.news.reader()
    }

    /// Les plus récents d'abord. La première fois, lit tous les fichiers ; ensuite, seulement les nouveaux.
    pub fn list(&self) -> Vec<RunSummary> {
        // Avant de lire le dossier : celui qui s'écrit entre-temps s'y retrouvera.
        let waiting: Vec<_> = lock(&self.waiting).values().map(RunSummary::from).collect();
        let mut summaries = lock(&self.summaries);
        if let Ok(files) = files(&self.disk.path(Disk::RUNS), "json") {
            summaries.refresh(files, |name, _| Some(RunSummary::from(&self.get(&Id::parse(name)?)?)));
        }
        let mut runs: Vec<_> = summaries.iter().map(|(_, run)| run.clone()).collect();
        runs.extend(waiting.into_iter().filter(|run| summaries.get(&run.id).is_none()));
        runs.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        runs
    }

    pub fn get(&self, id: &Id) -> Option<Run> {
        if let Some(run) = lock(&self.waiting).get(id.as_str()) {
            return Some(run.clone());
        }
        let run: Run = self.disk.read_json(&self.path(id))?;
        // Un fichier renommé ou copié à la main porte le nom qu'on lui a donné.
        Some(Run { id: id.to_string(), ..run })
    }

    /// Garde un résultat et l'annonce. Une erreur dit que le disque l'a refusé : il attend en mémoire.
    pub fn save(&self, run: Run) -> io::Result<()> {
        let summary = RunSummary::from(&run);
        let written = self.write(&run);
        if written.is_err() {
            lock(&self.waiting).insert(run.id.clone(), run);
        }
        self.news.announce(&summary.id.clone(), summary);
        written
    }

    /// Écrit ceux qui attendent, jusqu'au premier que le disque refuse encore.
    pub fn write_waiting(&self) -> io::Result<()> {
        // Verrouillé pendant l'écriture : supprimé à cet instant, un résultat renaîtrait sur le disque.
        let mut waiting = lock(&self.waiting);
        while let Some(first) = waiting.first_entry() {
            self.write(first.get())?;
            first.remove();
        }
        Ok(())
    }

    /// Rend ceux qui attendent encore, et les oublie.
    pub fn take_waiting(&self) -> Vec<Run> {
        std::mem::take(&mut *lock(&self.waiting)).into_values().collect()
    }

    pub fn remove(&self, id: &Id) -> io::Result<()> {
        if lock(&self.waiting).remove(id.as_str()).is_none() {
            std::fs::remove_file(self.path(id))?;
        }
        self.news.forget(id.as_str());
        Ok(())
    }

    fn write(&self, run: &Run) -> io::Result<()> {
        self.disk.write_json(&self.path(&Id::parse(&run.id).ok_or(io::ErrorKind::InvalidFilename)?), run)
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.disk.path(Disk::RUNS).join(format!("{id}.json"))
    }
}
