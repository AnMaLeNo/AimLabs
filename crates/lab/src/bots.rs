//! Les programmes de visée que le labo sait lancer : ceux qu'un `bots/<nom>/bot.toml` décrit. Un seul tourne à la fois.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::api::{BotProgram, BotProgramState, LogSource};
use crate::disk::{Folder, Found};
use crate::error::ApiError;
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
    /// Où sont les modèles entraînés ici : un programme les trouve par `AIMLABS_MODELS`.
    models: PathBuf,
    journal: Arc<Journal>,
    state: Mutex<State>,
    shown: watch::Sender<Vec<BotProgram>>,
    orders: mpsc::UnboundedSender<Order>,
}

#[derive(Default)]
struct State {
    programs: Folder<Manifest>,
    /// Le dernier lancé : le seul qui puisse être ailleurs qu'à l'arrêt.
    current: Option<(Bot, BotProgramState)>,
}

#[derive(Debug, Clone)]
struct Bot {
    id: String,
    manifest: Manifest,
}

/// L'état d'un programme, à regarder de temps en temps pendant que le jeu tourne.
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

    /// Relit les `bot.toml` qui ont changé. Lit le disque.
    pub fn refresh(&self) {
        let manifests = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|entry| {
            let path = entry.path().join("bot.toml");
            let metadata = std::fs::metadata(&path).ok()?;
            Some(Found::new(entry.file_name().into_string().ok()?, path, &metadata))
        });
        let changed = lock(&self.state).programs.refresh(manifests.collect(), |id, path| {
            read_manifest(path)
                .map_err(|why| self.journal.notice(&format!("bots/{id}/bot.toml ne va pas : {why}")))
                .ok()
        });
        if changed {
            self.show();
        }
    }

    /// Lance un programme ; celui qui tournait s'arrête d'abord. Rend la main une fois qu'il est lancé, ou que sa
    /// compilation a commencé.
    pub async fn start(&self, id: &str, game: String) -> Result<(), ApiError> {
        let manifest = lock(&self.state).programs.get(id).cloned();
        let manifest =
            manifest.ok_or_else(|| ApiError::not_found(format!("Aucun programme ne s'appelle « {id} ».")))?;
        let (launched, answer) = oneshot::channel();
        let _ = self.orders.send(Order::Start { bot: Bot { id: id.to_owned(), manifest }, game, launched });
        match answer.await {
            Ok(answer) => answer.map_err(ApiError::conflict),
            Err(_) => Err(ApiError::conflict("Le labo se ferme.")),
        }
    }

    /// Arrête le programme qui tourne, s'il y en a un, et attend qu'il n'en reste rien.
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

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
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

    /// Mène un programme de son lancement à sa fin, et rend l'ordre suivant.
    async fn start(&mut self, bot: Bot, game: String, launched: oneshot::Sender<Result<(), String>>) -> Option<Order> {
        let bots = &self.bots;
        let name = bot.manifest.name.clone();
        let mut launched = Some(launched);
        let build = build_step(&bot.manifest.run).map(|build| (build, BotProgramState::Building));
        bots.journal.restart();
        for (command, state) in build.into_iter().chain([(bot.manifest.run.clone(), BotProgramState::Running)]) {
            let building = state == BotProgramState::Building;
            bots.say(&format!("$ {}", command.join(" ")));
            let launch = Launch {
                command: command.into_iter().map(OsString::from).collect(),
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
            let mut tree = match Tree::launch(&launch, move |from, line| journal.write(from, &line)).await {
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
            bots.set_state(&bot, state);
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

/// La compilation que `cargo run` ferait d'abord, à part : tant qu'elle dure, le programme ne tourne pas encore. La vraie
/// commande passe ensuite telle quelle, avec tout ce que cargo prépare pour elle.
fn build_step(run: &[String]) -> Option<Vec<String>> {
    let (program, arguments) = run.split_first()?;
    if Path::new(program).file_stem()? != "cargo" {
        return None;
    }
    // Après `--`, c'est au programme que cargo parle.
    let own = arguments.split(|argument| argument == "--").next()?;
    let verb = own.iter().position(|argument| argument == "run" || argument == "r")?;
    // Muette, une compilation de deux minutes passerait pour un blocage.
    let spoken = |argument: &&String| !["--quiet", "-q"].contains(&argument.as_str());
    let mut build = vec![program.clone()];
    build.extend_from_slice(&own[..verb]);
    build.push("build".into());
    build.extend(own[verb + 1..].iter().filter(spoken).cloned());
    Some(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_builds_before_it_runs() {
        let build = |run: &str| {
            let run: Vec<String> = run.split(' ').map(String::from).collect();
            build_step(&run).map(|build| build.join(" "))
        };
        assert_eq!(build("cargo run --release --quiet -p tireur").as_deref(), Some("cargo build --release -p tireur"));
        assert_eq!(build("cargo +nightly r --bin run -- run --x").as_deref(), Some("cargo +nightly build --bin run"));
        assert_eq!(build("/opt/cargo.exe run").as_deref(), Some("/opt/cargo.exe build"));
        assert_eq!(build("cargo -- run"), None);
        assert_eq!(build("cargo xtask bot"), None);
        assert_eq!(build("python3 bot.py run"), None);
    }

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
