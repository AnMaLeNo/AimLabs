//! Le fil qui écrit sur le disque ce que le jeu confie au labo, dans l'ordre, sans jamais le faire attendre. Ce que le
//! disque refuse ne se perd pas en silence : la personne l'apprend, et ce fil réessaie.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{Builder, JoinHandle, sleep};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aimlabs_core::behavior::RecordingChunk;
use aimlabs_core::run::Run;
use tokio::runtime::Handle;

use crate::claim::Claim;
use crate::disk::{Disk, replace};
use crate::error::reason;
use crate::lab::{Lab, Shared};
use crate::sessions::Ongoing;

/// Un curseur qu'on tire change les réglages à chaque image : ils ne sont écrits qu'une fois ce temps passé.
const SETTINGS_PAUSE: Duration = Duration::from_millis(300);
/// Le temps laissé à un disque qui refuse, avant de réessayer.
const RETRY_PAUSE: Duration = Duration::from_secs(5);

pub enum Job {
    /// Un jeu est ouvert. `served` : ce labo a une interface, où le prévenir.
    GameCame {
        served: bool,
    },
    /// Les réglages ont changé : les derniers sont dans [`Shared::settings`].
    Settings,
    Run(Box<Run>),
    Recording(RecordingChunk),
    /// Le jeu est parti : il ne finira pas les parties commencées.
    GameLeft,
}

/// L'abandonner attend que tout soit écrit.
pub struct Writer {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(lab: Arc<Shared>, runtime: Handle) -> io::Result<Self> {
        let (jobs, inbox) = channel();
        let thread =
            Builder::new().name("labo-disque".into()).spawn(move || Scribe::new(&lab, &runtime).work(&inbox))?;
        Ok(Self { jobs: Some(jobs), thread: Some(thread) })
    }

    pub fn give(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Le fil ne s'arrête qu'avec nous.
            let _ = jobs.send(job);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Ce que le disque peut refuser.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kept {
    Settings,
    Runs,
    Recordings,
}

impl Kept {
    fn refused(self, disk: &Disk, why: &str) -> String {
        let (what, then) = match self {
            Self::Settings => {
                ("Les réglages", "Ils valent jusqu'à la fermeture du jeu, et seront écrits dès que possible.")
            }
            Self::Runs => {
                ("Les résultats", "Ils se lisent ici tant que le jeu est ouvert, et seront écrits dès que possible.")
            }
            Self::Recordings => ("Les parties", "Ce qui était déjà écrit est gardé."),
        };
        format!("{what} ne s'enregistrent plus dans {} : {why}. {then}", disk.root().display())
    }

    fn accepted(self) -> &'static str {
        match self {
            Self::Settings => "Les réglages s'enregistrent de nouveau.",
            Self::Runs => "Les résultats qui attendaient sont enregistrés.",
            Self::Recordings => "Les parties s'enregistrent de nouveau.",
        }
    }
}

struct Scribe<'a> {
    lab: &'a Arc<Shared>,
    runtime: &'a Handle,
    /// Absent : un autre jeu se sert du même dossier, ou l'on n'a encore rien eu à y écrire.
    claim: Option<Claim>,
    /// La personne sait déjà qu'un autre jeu garde ses réglages à la place des nôtres.
    warned: bool,
    /// Quand écrire les réglages, et les résultats que le disque a refusés.
    settings_due: Option<Instant>,
    runs_due: Option<Instant>,
    /// Ce que le disque refuse en ce moment. La personne le sait déjà.
    refused: BTreeSet<Kept>,
    /// Les parties qui s'enregistrent, par numéro. `None` : le disque l'a refusée, la suite est ignorée.
    ongoing: BTreeMap<u32, Option<Ongoing>>,
}

impl<'a> Scribe<'a> {
    fn new(lab: &'a Arc<Shared>, runtime: &'a Handle) -> Self {
        Self {
            lab,
            runtime,
            claim: None,
            warned: false,
            settings_due: None,
            runs_due: None,
            refused: BTreeSet::new(),
            ongoing: BTreeMap::new(),
        }
    }

    fn work(mut self, inbox: &Receiver<Job>) {
        loop {
            let due = [self.settings_due, self.runs_due].into_iter().flatten().min();
            let job = match due {
                Some(due) => inbox.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match job {
                Ok(job) => self.obey(job),
                Err(RecvTimeoutError::Timeout) => self.catch_up(),
                Err(RecvTimeoutError::Disconnected) => return self.close(),
            }
        }
    }

    fn obey(&mut self, job: Job) {
        match job {
            Job::GameCame { served } => {
                // Un labo qui s'ouvre prend le dossier un instant, le temps de ranger : ce n'est pas un autre jeu.
                let ours = (0..10).any(|_| {
                    self.claims() || {
                        sleep(Duration::from_millis(20));
                        false
                    }
                });
                if !ours && served {
                    self.warn_of_the_other();
                }
            }
            Job::Settings => _ = self.settings_due.get_or_insert_with(|| Instant::now() + SETTINGS_PAUSE),
            Job::Run(run) => {
                let written = self.lab.runs.save(*run);
                self.write_waiting_runs(written);
            }
            Job::Recording(chunk) => self.record(&chunk),
            Job::GameLeft => self.finish_all(),
        }
    }

    /// Écrit ce dont l'heure est venue.
    fn catch_up(&mut self) {
        let now = Instant::now();
        if self.settings_due.is_some_and(|due| due <= now) {
            self.write_settings();
        }
        if self.runs_due.is_some_and(|due| due <= now) {
            self.write_waiting_runs(Ok(()));
        }
    }

    /// `last` : ce qu'a donné l'écriture du dernier. Rien ne sert d'essayer les autres si le disque vient de le refuser.
    fn write_waiting_runs(&mut self, last: io::Result<()>) {
        let written = last.and_then(|()| self.lab.runs.write_waiting());
        self.runs_due = written.is_err().then(|| Instant::now() + RETRY_PAUSE);
        self.report(Kept::Runs, written);
    }

    fn write_settings(&mut self) {
        self.settings_due = None;
        if !self.claims() {
            return self.warn_of_the_other();
        }
        let settings = self.lab.settings.borrow().clone();
        let written = self.lab.disk.write_json(&self.lab.disk.path(Lab::SETTINGS), &settings);
        self.settings_due = written.is_err().then(|| Instant::now() + RETRY_PAUSE);
        self.report(Kept::Settings, written);
    }

    /// Le dossier est-il à nous ? L'autre jeu a pu se fermer depuis la dernière fois.
    fn claims(&mut self) -> bool {
        if self.claim.is_none() {
            self.claim = Claim::take(&self.lab.disk);
        }
        self.claim.is_some()
    }

    fn warn_of_the_other(&mut self) {
        if !std::mem::replace(&mut self.warned, true) {
            self.lab.journal.notice(
                "Un autre AimLabs est ouvert avec les mêmes données : tant qu'il l'est, les réglages changés ici ne sont \
                 pas gardés. Pour ouvrir deux jeux, donne au second son propre dossier avec --data.",
            );
        }
    }

    /// Dit ce que le disque refuse, puis qu'il l'accepte de nouveau : une fois chacun.
    fn report(&mut self, kept: Kept, written: io::Result<()>) {
        match written {
            Ok(()) if self.refused.remove(&kept) => self.lab.journal.notice(kept.accepted()),
            Err(error) if self.refused.insert(kept) => {
                self.lab.journal.notice(&kept.refused(&self.lab.disk, &reason(&error)));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------------------------------ les parties

    fn record(&mut self, chunk: &RecordingChunk) {
        let RecordingChunk { session, ref bytes, last } = *chunk;
        if !self.ongoing.contains_key(&session) {
            // Un labo qui s'ouvrirait à côté sait ainsi qu'elle n'est pas abandonnée.
            self.claims();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            let (ongoing, begun) = match self.lab.sessions.begin(now) {
                Ok(ongoing) => (Some(ongoing), Ok(())),
                Err(error) => (None, Err(error)),
            };
            self.ongoing.insert(session, ongoing);
            self.report(Kept::Recordings, begun);
        }
        let ongoing = self.ongoing.get_mut(&session).and_then(Option::as_mut);
        if let Some(Err(error)) = ongoing.map(|ongoing| ongoing.append(bytes)) {
            self.report(Kept::Recordings, Err(error));
            self.finish(session);
            self.ongoing.insert(session, None);
        }
        if last {
            self.finish(session);
        }
    }

    fn finish(&mut self, session: u32) {
        let Some(ongoing) = self.ongoing.remove(&session).flatten() else { return };
        let id = ongoing.id.clone();
        match self.lab.sessions.finish(ongoing) {
            // Personne à prévenir : elle sera jugée quand on lira la liste.
            Ok(()) if self.lab.audience.is_empty() => {}
            Ok(()) => {
                // Pas dans ce fil : il attendrait que toutes les autres soient jugées, et retiendrait ce qui la suit.
                let lab = self.lab.clone();
                self.runtime.spawn_blocking(move || lab.sessions.announce(&id));
            }
            Err(error) => self.report(Kept::Recordings, Err(error)),
        }
    }

    fn finish_all(&mut self) {
        while let Some(session) = self.ongoing.keys().next().copied() {
            self.finish(session);
        }
    }

    // ------------------------------------------------------------------------------------------ la fermeture

    fn close(mut self) {
        if self.settings_due.is_some() {
            self.write_settings();
        }
        self.finish_all();
        if self.lab.runs.write_waiting().is_err() {
            self.lab.runs.take_waiting().iter().for_each(|run| self.put_elsewhere(run));
        }
    }

    /// Le dossier des données refuse ce résultat jusqu'au bout : plutôt ailleurs que nulle part.
    fn put_elsewhere(&self, run: &Run) {
        let (id, runs) = (&run.id, self.lab.disk.path(Disk::RUNS));
        let place = std::env::temp_dir().join(format!("aimlabs-{id}.json"));
        let written = serde_json::to_vec(run).map_err(io::Error::from).and_then(|bytes| replace(&place, &bytes, true));
        self.lab.journal.note(&match written {
            Ok(()) => format!(
                "Le résultat {id} n'a pas pu être enregistré. Il est dans {} : pour le retrouver, copie-le dans {}, sous \
                 le nom {id}.json.",
                place.display(),
                runs.display()
            ),
            Err(error) => format!("Le résultat {id} est perdu : {}.", reason(&error)),
        });
    }
}
