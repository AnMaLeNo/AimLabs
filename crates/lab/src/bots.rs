//! Les bots que le labo sait lancer : ceux que décrit un `bots/<nom>/bot.toml`, ou un simple `bots/<nom>.toml` quand le
//! programme est rangé ailleurs. Un seul tourne à la fois.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::api::{BotProgram, BotProgramState, LogSource};
use crate::cargo::{self, Stage};
use crate::disk::{Folder, Found, entries, files};
use crate::error::{ApiError, reason};
use crate::journal::Journal;
use crate::live::publish;
use crate::lock;
use crate::process::{self, Launch, Tree};

/// `bot.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Manifest {
    name: String,
    #[serde(default)]
    description: String,
    /// La commande et ses arguments, lancée depuis le dossier qui contient `bots/`.
    run: Vec<String>,
}

pub struct Bots {
    dir: PathBuf,
    /// Où sont les modèles entraînés ici : un bot les trouve par `AIMLABS_MODELS`.
    models: PathBuf,
    journal: Arc<Journal>,
    state: Mutex<State>,
    shown: watch::Sender<Vec<BotProgram>>,
    orders: mpsc::UnboundedSender<Order>,
}

#[derive(Default)]
struct State {
    programs: Folder<Manifest>,
    /// Ce qui ne va pas dans le dossier, et si la personne le sait déjà.
    troubles: BTreeMap<String, bool>,
    /// Le dernier lancé : le seul qui puisse être ailleurs qu'à l'arrêt.
    current: Option<(Bot, BotProgramState)>,
}

#[derive(Debug, Clone)]
struct Bot {
    id: String,
    manifest: Manifest,
}

/// L'état d'un bot, à regarder de temps en temps pendant que le jeu tourne.
pub struct BotWatch {
    id: String,
    programs: watch::Receiver<Vec<BotProgram>>,
}

impl BotWatch {
    pub fn state(&self) -> BotProgramState {
        let programs = self.programs.borrow();
        let program = programs.iter().find(|program| program.id == self.id);
        program.map_or(BotProgramState::Stopped, |program| program.state.clone())
    }
}

enum Order {
    Start { bot: Bot, game: String, launched: oneshot::Sender<Result<(), String>> },
    Stop { stopped: oneshot::Sender<()> },
}

/// Exécute les ordres, un par un.
pub struct Supervisor {
    bots: Arc<Bots>,
    orders: mpsc::UnboundedReceiver<Order>,
}

impl Bots {
    /// Des chemins absolus, puisque les programmes sont lancés d'un autre dossier que le nôtre.
    pub fn new(dir: PathBuf, models: PathBuf, journal: Arc<Journal>) -> (Arc<Self>, Supervisor) {
        let (orders, inbox) = mpsc::unbounded_channel();
        let bots =
            Arc::new(Self { dir, models, journal, state: Mutex::default(), shown: watch::Sender::default(), orders });
        (bots.clone(), Supervisor { bots, orders: inbox })
    }

    pub fn subscribe(&self) -> watch::Receiver<Vec<BotProgram>> {
        self.shown.subscribe()
    }

    pub fn watch(&self, id: &str) -> BotWatch {
        BotWatch { id: id.to_owned(), programs: self.subscribe() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Relit les descriptions qui ont changé. Lit le disque.
    pub fn refresh(&self) {
        let (Ok(folders), Ok(files)) = (entries(&self.dir), files(&self.dir, "toml")) else { return };
        let described = folders.into_iter().filter_map(|folder| {
            let path = folder.path().join("bot.toml");
            let metadata = path.metadata().ok()?;
            Some(Found::new(folder.file_name().into_string().ok()?, path, &metadata))
        });
        let mut found: Vec<_> = described.collect();
        let mut troubles = Vec::from_iter(cargo::stray_folder(&self.dir));
        for file in files {
            let id = &file.name;
            if found.iter().any(|folder| folder.name == *id) {
                troubles.push(format!("bots/{id}.toml est ignoré : bots/{id}/bot.toml porte déjà ce nom."));
            } else {
                found.push(file);
            }
        }

        let mut state = lock(&self.state);
        let State { programs, troubles: known, .. } = &mut *state;
        let changed = programs.refresh(found, |id, path| {
            let single = path.parent() == Some(&self.dir);
            let shown = if single { format!("bots/{id}.toml") } else { format!("bots/{id}/bot.toml") };
            read_manifest(path).map_err(|why| self.journal.notice(&format!("{shown} ne va pas : {why}."))).ok()
        });
        // Un ennui se dit la deuxième fois qu'on le voit : un dossier qu'on est en train de remplir n'en est pas un.
        let seen_before = |trouble: String| {
            let told = known.get(&trouble).copied();
            if told == Some(false) {
                self.journal.notice(&trouble);
            }
            (trouble, told.is_some())
        };
        *known = troubles.into_iter().map(seen_before).collect();
        drop(state);
        if changed {
            self.show();
        }
    }

    /// Pourquoi ce bot ne peut pas être lancé, si on le sait d'avance. Lit le disque.
    pub fn check(&self, id: &str) -> Result<(), ApiError> {
        let manifest = lock(&self.state).programs.get(id).cloned().ok_or_else(|| unknown(id))?;
        let by_cargo = manifest.run.first().is_some_and(|program| cargo::is_cargo(OsStr::new(program)));
        cargo::stray_folder(&self.dir).filter(|_| by_cargo).map_or(Ok(()), |stray| Err(ApiError::conflict(stray)))
    }

    /// Lance un bot ; celui qui tournait s'arrête d'abord. Rend la main une fois qu'il est lancé, ou que sa compilation a
    /// commencé.
    pub async fn start(&self, id: &str, game: String) -> Result<(), ApiError> {
        let manifest = lock(&self.state).programs.get(id).cloned().ok_or_else(|| unknown(id))?;
        let (launched, answer) = oneshot::channel();
        let _ = self.orders.send(Order::Start { bot: Bot { id: id.to_owned(), manifest }, game, launched });
        match answer.await {
            Ok(answer) => answer.map_err(ApiError::conflict),
            Err(_) => Err(ApiError::conflict("Le labo se ferme.")),
        }
    }

    /// Arrête le bot qui tourne, s'il y en a un, et attend qu'il n'en reste rien.
    pub async fn stop(&self) {
        let _ = self.order_stop().await;
    }

    /// Demande l'arrêt sans l'attendre.
    pub fn order_stop(&self) -> oneshot::Receiver<()> {
        let (stopped, answer) = oneshot::channel();
        let _ = self.orders.send(Order::Stop { stopped });
        answer
    }

    fn set_state(&self, bot: &Bot, state: BotProgramState) {
        lock(&self.state).current = Some((bot.clone(), state));
        self.show();
    }

    /// Montre la liste, si elle a changé. Le verrou se garde jusqu'au bout : de deux listes faites en même temps, la plus
    /// ancienne ne doit pas être montrée la dernière.
    fn show(&self) {
        let state = lock(&self.state);
        let current = state.current.as_ref();
        let program = |id: &str, manifest: &Manifest| BotProgram {
            id: id.to_owned(),
            name: manifest.name.clone(),
            description: manifest.description.clone(),
            state: match current {
                Some((bot, state)) if bot.id == id => state.clone(),
                _ => BotProgramState::Stopped,
            },
        };
        let mut programs: Vec<_> = state.programs.iter().map(|(id, manifest)| program(id, manifest)).collect();
        // Effacé pendant qu'il tourne, il reste dans la liste : il faut pouvoir l'arrêter.
        if let Some((bot, BotProgramState::Building | BotProgramState::Running)) = current
            && state.programs.get(&bot.id).is_none()
        {
            programs.push(program(&bot.id, &bot.manifest));
        }
        publish(&self.shown, programs);
    }

    fn say(&self, text: &str) {
        self.journal.write(LogSource::Lab, text);
    }
}

fn unknown(id: &str) -> ApiError {
    ApiError::not_found(format!("Aucun bot ne s'appelle « {id} »."))
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(path).map_err(|error| reason(&error))?;
    let manifest: Manifest = toml::from_str(&text).map_err(|error| {
        format!("{} (il faut `name`, `description` et `run = [\"commande\", \"argument\"]`)", error.message())
    })?;
    if manifest.run.is_empty() { Err("`run` est vide".into()) } else { Ok(manifest) }
}

impl Supervisor {
    pub async fn run(mut self) {
        // Un ordre qui interrompt un programme est exécuté juste après.
        let mut next = self.orders.recv().await;
        while let Some(order) = next {
            next = match order {
                Order::Stop { stopped } => {
                    let _ = stopped.send(());
                    self.orders.recv().await
                }
                Order::Start { bot, game, launched } => self.start(bot, game, launched).await,
            };
        }
    }

    /// Mène un bot de son lancement à sa fin, et rend l'ordre suivant.
    async fn start(&mut self, bot: Bot, game: String, launched: oneshot::Sender<Result<(), String>>) -> Option<Order> {
        let bots = &self.bots;
        let name = bot.manifest.name.clone();
        let mut launched = Some(launched);
        bots.journal.restart();
        for (stage, command) in cargo::stages(bot.manifest.run.iter().map(OsString::from).collect()) {
            let building = stage == Stage::Build;
            bots.say(&process::shown(&command));
            let launch = Launch {
                command,
                dir: bots.dir.parent().unwrap_or(&bots.dir).to_owned(),
                env: vec![
                    ("AIMLABS_GAME", game.clone().into()),
                    ("AIMLABS_MODELS", bots.models.clone().into()),
                    // Sans quoi Python garde ses lignes pour lui jusqu'à en avoir des kilo-octets.
                    ("PYTHONUNBUFFERED", "1".into()),
                ],
                background: building,
            };
            let journal = bots.journal.clone();
            let too_old = Arc::new(AtomicBool::new(false));
            let warned = too_old.clone();
            let hear = move |from, line: String| {
                warned.fetch_or(building && cargo::is_too_old(&line), Ordering::Relaxed);
                journal.write(from, &line);
            };
            let mut tree = match Tree::launch(&launch, hear).await {
                Ok(tree) => tree,
                Err(error) => {
                    let why = process::explain(&launch.command, &error);
                    bots.say(&why);
                    bots.set_state(&bot, BotProgramState::Failed { code: None });
                    if let Some(launched) = launched.take() {
                        let _ = launched.send(Err(why));
                    }
                    return self.orders.recv().await;
                }
            };
            bots.set_state(&bot, if building { BotProgramState::Building } else { BotProgramState::Running });
            if let Some(launched) = launched.take() {
                let _ = launched.send(Ok(()));
            }
            tokio::select! {
                code = tree.ended() => {
                    tree.stop().await;
                    match code {
                        Some(0) if building => continue,
                        Some(0) => {
                            bots.say(&format!("{name} a fini."));
                            bots.set_state(&bot, BotProgramState::Stopped);
                        }
                        code => {
                            let how = code.map_or("tué par le système".into(), |code| format!("code {code}"));
                            let what = if building { "ne se compile pas" } else { "s'est arrêté tout seul" };
                            bots.say(&format!("{name} {what} ({how})."));
                            if too_old.load(Ordering::Relaxed) {
                                bots.say(cargo::upgrade());
                            }
                            bots.set_state(&bot, BotProgramState::Failed { code });
                        }
                    }
                    return self.orders.recv().await;
                }
                order = self.orders.recv() => {
                    tree.stop().await;
                    bots.say(&format!("{name} est arrêté."));
                    bots.set_state(&bot, BotProgramState::Stopped);
                    return order;
                }
            }
        }
        self.orders.recv().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_says_what_it_lacks() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("bot.toml");
        let read = |text: &str| {
            std::fs::write(&path, text).unwrap();
            read_manifest(&path)
        };
        let good = read("name = 'Tireur'\nrun = ['cargo', 'run']").unwrap();
        assert_eq!((good.name.as_str(), good.description.as_str(), good.run.len()), ("Tireur", "", 2));
        assert!(read("name = 'Tireur'").unwrap_err().contains("run"));
        assert!(read("name = 'Tireur'\nrun = 'cargo run'").unwrap_err().contains("run = ["));
        assert!(read("name = 'Tireur'\nrun = []").unwrap_err().contains("vide"));
    }
}
