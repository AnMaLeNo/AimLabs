//! Le fil qui écrit sur le disque ce que le jeu confie au labo, dans l'ordre, sans jamais le faire attendre.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use aimlabs_core::run::{Run, RunSummary};

use crate::id::Id;
use crate::lab::{Lab, Shared};

/// Un curseur qu'on tire change les réglages à chaque image : ils ne sont écrits qu'une fois ce temps passé.
const SETTINGS_PAUSE: Duration = Duration::from_millis(300);

pub enum Job {
    /// Les réglages ont changé : les derniers sont dans [`Shared::settings`].
    Settings,
    Run(Box<Run>),
    Session {
        id: Id,
        encode: Box<dyn FnOnce() -> Vec<u8> + Send>,
    },
}

/// L'abandonner attend que tout soit écrit.
pub struct Writer {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(lab: Arc<Shared>) -> io::Result<Self> {
        let (jobs, inbox) = channel();
        let thread = Builder::new().name("labo-disque".into()).spawn(move || work(&lab, &inbox))?;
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

fn work(lab: &Shared, inbox: &Receiver<Job>) {
    let mut settings_due: Option<Instant> = None;
    loop {
        let job = match settings_due {
            Some(due) => inbox.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match job {
            Ok(Job::Settings) => _ = settings_due.get_or_insert_with(|| Instant::now() + SETTINGS_PAUSE),
            Ok(Job::Run(run)) => match lab.runs.save(&run) {
                // Sans personne qui regarde, il n'y a personne à prévenir.
                Ok(()) => _ = lab.saved.send(RunSummary::from(&*run)),
                Err(error) => lab.journal.notice(&format!("Le résultat {} est perdu : {error}", run.id)),
            },
            Ok(Job::Session { id, encode }) => {
                if let Err(error) = lab.sessions.save(&id, &encode()) {
                    lab.journal.notice(&format!("La partie {id} est perdue : {error}"));
                }
            }
            Err(end) => {
                if settings_due.take().is_some() {
                    let settings = lab.settings.borrow().clone();
                    if let Err(error) = lab.disk.write_json(&lab.disk.path(Lab::SETTINGS), &settings) {
                        lab.journal.notice(&format!("Les réglages n'ont pas pu être enregistrés : {error}"));
                    }
                }
                if end == RecvTimeoutError::Disconnected {
                    return;
                }
            }
        }
    }
}
