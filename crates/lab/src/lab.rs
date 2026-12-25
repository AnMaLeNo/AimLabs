//! Le labo lui-même : ce que le jeu et la ligne de commande en voient, et ce que ses morceaux partagent.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aimlabs_core::behavior::RecordingChunk;
use aimlabs_core::run::{Run, RunSummary};
use aimlabs_core::settings::Settings;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::spawn_blocking;

use crate::api::{AgentInfo, BotProgram, LabInfo, LogSource, ModelInfo, WeaponInfo};
use crate::audience::Audience;
use crate::bots::{BotWatch, Bots};
use crate::claim::Claim;
use crate::detector::{Detector, Trainer};
use crate::disk::Disk;
use crate::error::ApiError;
use crate::game::{Game, Seat};
use crate::id::Id;
use crate::journal::Journal;
use crate::runs::Runs;
use crate::server::{self, Door};
use crate::sessions::Sessions;
use crate::vision::Vision;
use crate::writer::{Job, Writer};
use crate::{live, lock, process, vision};

pub const DEFAULT_PORT: u16 = 4646;

pub struct LabOptions {
    /// Où garder les réglages, les résultats, les parties et les modèles. Créé s'il n'existe pas.
    pub data_dir: PathBuf,
    /// Les bots : un dossier chacun, avec son `bot.toml`, ou un seul fichier `<nom>.toml` pour un programme rangé ailleurs.
    /// Leurs commandes, et celle de l'entraînement, sont lancées depuis le dossier qui contient celui-ci.
    pub bots_dir: PathBuf,
    /// Le port de l'interface, [`DEFAULT_PORT`] d'habitude. S'il est pris, un autre le remplace. Zéro : n'importe
    /// lequel.
    pub port: u16,
    pub catalog: Catalog,
    /// Les modèles du détecteur livrés avec le jeu.
    pub builtin_models: Vec<ModelInfo>,
    pub trainer: Trainer,
}

/// Ce que l'interface propose de choisir.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub agents: Vec<AgentInfo>,
    pub weapons: Vec<WeaponInfo>,
}

#[derive(Debug, thiserror::Error)]
pub enum LabError {
    #[error("le dossier {} ne peut pas garder les données du jeu : {source}", path.display())]
    DataDir { path: PathBuf, source: io::Error },
    #[error("le labo n'a pas pu démarrer : {0}")]
    Start(io::Error),
    #[error("l'interface n'a pas pu être servie : {0}")]
    Serve(io::Error),
}

/// Où l'interface répond.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    /// Celui qui était demandé, ou un autre s'il était pris.
    pub port: u16,
    /// Pour un navigateur de cette machine.
    pub url: String,
    /// Pour la fenêtre du jeu : la page sait alors qu'elle est dedans.
    pub embedded_url: String,
}

/// Le labo ouvert. L'abandonner arrête ce qu'il a lancé et finit d'écrire ce qu'on lui a confié ; un programme qui refuse
/// de mourir fait attendre trois secondes.
pub struct Lab {
    shared: Arc<Shared>,
    port: u16,
    door: Mutex<Option<Door>>,
    log: mpsc::UnboundedSender<String>,
    /// Présents jusqu'à la fermeture.
    writer: Option<Writer>,
    runtime: Option<Runtime>,
}

/// Ce que les morceaux du labo partagent.
pub struct Shared {
    pub catalog: Catalog,
    pub disk: Arc<Disk>,
    pub journal: Arc<Journal>,
    pub settings: watch::Sender<Settings>,
    /// Où ouvrir l'interface depuis une autre machine, code compris.
    pub remote_urls: watch::Sender<Vec<String>>,
    /// Le code qui ouvre l'interface aux autres machines vient d'être remplacé sur le disque.
    pub code_changed: Notify,
    pub game: Seat,
    pub bots: Arc<Bots>,
    pub detector: Arc<Detector>,
    pub runs: Runs,
    pub sessions: Sessions,
    pub vision: Vision,
    /// Ceux qui suivent le direct.
    pub audience: Arc<Audience>,
}

impl Lab {
    pub const SETTINGS: &str = "settings.json";

    pub fn open(options: LabOptions) -> Result<Self, LabError> {
        let LabOptions { data_dir, bots_dir, port, catalog, builtin_models, trainer } = options;
        let journal = Arc::<Journal>::default();
        let disk = Disk::open(data_dir.clone(), journal.clone())
            .map_err(|source| LabError::DataDir { path: data_dir, source })?;
        let disk = Arc::new(disk);
        let settings: Settings =
            disk.read_precious(Self::SETTINGS, "Les réglages étaient illisibles : ceux d'origine les remplacent.");
        let bots_dir = std::path::absolute(bots_dir).map_err(LabError::Start)?;
        let (bots, supervisor) = Bots::new(bots_dir.clone(), disk.path(Disk::MODELS), journal.clone());
        // Rendu aussitôt : c'est le jeu, s'il y en a un, qui le gardera.
        let alone = Claim::take(&disk).is_some();
        let shared = Arc::new(Shared {
            catalog,
            settings: watch::Sender::new(settings),
            remote_urls: watch::Sender::default(),
            code_changed: Notify::new(),
            game: Seat::empty(),
            bots,
            detector: Detector::new(disk.clone(), bots_dir, builtin_models, trainer),
            runs: Runs::new(disk.clone()),
            sessions: Sessions::new(disk.clone(), alone),
            vision: Vision::default(),
            audience: Arc::default(),
            disk,
            journal,
        });

        // Deux fils suffisent à répondre ; ce qui attend le disque ou compresse une image a les siens.
        let runtime = Builder::new_multi_thread().worker_threads(2).thread_name("labo").enable_all().build();
        let runtime = runtime.map_err(LabError::Start)?;
        runtime.spawn(supervisor.run());
        runtime.spawn(live::follow_game(shared.clone()));
        runtime.spawn(live::follow_folders(shared.clone()));
        runtime.spawn(live::follow_sessions(shared.clone()));
        runtime.spawn(vision::follow(shared.clone()));
        let (log, mut lines) = mpsc::unbounded_channel::<String>();
        let journal = shared.journal.clone();
        runtime.spawn(async move {
            while let Some(line) = lines.recv().await {
                journal.write(LogSource::Output, &process::readable(line.as_bytes()));
            }
        });
        // La liste des résultats est prête avant qu'on la demande.
        let lab = shared.clone();
        runtime.spawn_blocking(move || _ = lab.runs.list());
        let writer = Writer::start(shared.clone(), runtime.handle().clone()).map_err(LabError::Start)?;
        Ok(Self { shared, port, door: Mutex::default(), log, writer: Some(writer), runtime: Some(runtime) })
    }

    /// Sert l'interface sur cette machine, et sur le réseau quand le réglage `remote_lab` le permet. À appeler une fois.
    pub fn serve(&self) -> Result<Served, LabError> {
        let runtime = self.runtime();
        let _context = runtime.enter();
        let door = server::open_local(&self.shared, self.port).map_err(LabError::Serve)?;
        let port = door.port;
        let url = format!("http://127.0.0.1:{port}");
        if self.port != 0 && self.port != port {
            let elsewhere = format!("Le port {} est déjà pris : cette interface est sur {url}.", self.port);
            self.shared.journal.notice(&elsewhere);
        }
        runtime.spawn(server::follow_network(self.shared.clone(), port));
        *lock(&self.door) = Some(door);
        Ok(Served { port, embedded_url: format!("{url}{}", server::EMBEDDED), url })
    }

    /// Un jeu est ouvert : l'interface le montre et lui parle.
    pub fn attach_game(&self, game: Arc<dyn Game>) {
        self.shared.game.fill(Some(game));
        self.write(Job::GameCame { served: lock(&self.door).is_some() });
    }

    /// Le jeu se ferme : le bot lancé d'ici s'arrête, l'interface ne montre plus que ce qui est gardé.
    pub fn detach_game(&self) {
        self.shared.game.fill(None);
        self.write(Job::GameLeft);
        drop(self.shared.bots.order_stop());
    }

    /// Les réglages en vigueur : au lancement, ceux de la dernière fois.
    pub fn settings(&self) -> Settings {
        self.shared.settings.borrow().clone()
    }

    /// À appeler à chaque changement de réglage, avant de répondre à la demande qui l'a causé : le labo les garde, et
    /// c'est par là qu'il apprend si l'interface s'ouvre au réseau. De deux jeux ouverts sur les mêmes données, seul le
    /// premier garde les siens ; l'autre le dit dans son interface.
    pub fn save_settings(&self, settings: Settings) {
        self.shared.settings.send_replace(settings);
        self.write(Job::Settings);
    }

    /// Garde un résultat et l'annonce à ceux qui regardent. Rend le nom qu'il aura, celui de `run` étant ignoré. Si le
    /// disque le refuse, il se lit quand même, et le labo réessaie de l'écrire tant qu'il est ouvert.
    pub fn save_run(&self, mut run: Run) -> String {
        run.id = Id::new(run.started_at).to_string();
        let id = run.id.clone();
        self.write(Job::Run(Box::new(run)));
        id
    }

    /// Les résultats gardés, les plus récents d'abord. Lit le disque.
    pub fn runs(&self) -> Vec<RunSummary> {
        self.shared.runs.list()
    }

    /// Un résultat entier. Lit le disque.
    pub fn run(&self, id: &str) -> Option<Run> {
        self.shared.runs.get(&Id::parse(id)?)
    }

    /// Ajoute à la partie qui s'enregistre ce que rend `Sim::take_recording`. Celle que le jeu quitte sans la finir, en se
    /// fermant ou en plantant, est gardée jusqu'à son dernier morceau.
    pub fn record(&self, chunk: RecordingChunk) {
        self.write(Job::Recording(chunk));
    }

    /// Ajoute une ligne au journal : ce qu'un bot a dit par le pont.
    pub fn log(&self, line: impl Into<String>) {
        // Ne peut échouer qu'à la fermeture, où plus personne ne lit.
        let _ = self.log.send(line.into());
    }

    /// Les bots qu'on peut lancer. Lit le disque.
    pub fn bots(&self) -> Vec<BotProgram> {
        self.shared.bots.refresh();
        self.shared.bots.subscribe().borrow().clone()
    }

    pub fn watch_bot(&self, id: &str) -> BotWatch {
        self.shared.bots.watch(id)
    }

    /// Lance un bot comme le ferait l'interface, et attend qu'il soit lancé : à ne pas appeler depuis la boucle du jeu.
    /// L'erreur est une phrase à montrer.
    pub fn start_bot(&self, id: &str) -> Result<(), String> {
        self.runtime().block_on(self.shared.start_bot(id)).map_err(|error| error.message)
    }

    fn write(&self, job: Job) {
        if let Some(writer) = &self.writer {
            writer.give(job);
        }
    }

    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("les fils du labo vivent autant que lui")
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let Some(runtime) = self.runtime.take() else { return };
        let door = lock(&self.door).take();
        runtime.block_on(async {
            let doors = async {
                if let Some(door) = door {
                    door.close().await;
                }
            };
            tokio::join!(doors, self.shared.bots.stop(), self.shared.detector.stop());
        });
        drop(self.writer.take());
        // Un programme lancé entre-temps meurt avec la tâche qui le suit.
        runtime.shutdown_timeout(Duration::from_secs(1));
    }
}

impl Shared {
    /// `embedded` : la page qui le demande est dans la fenêtre du jeu.
    pub fn info(&self, embedded: bool) -> LabInfo {
        LabInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            embedded,
            agents: self.catalog.agents.clone(),
            weapons: self.catalog.weapons.clone(),
            data_dir: self.disk.root().display().to_string(),
            bots_dir: self.bots.dir().display().to_string(),
            remote_urls: self.remote_urls.borrow().clone(),
        }
    }

    /// Exécute à part ce qui attend le disque ou calcule un moment : les fils du labo ont d'autres pages à servir.
    pub async fn aside<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let lab = self.clone();
        let done = spawn_blocking(move || work(&lab)).await;
        done.map_err(|error| ApiError::internal(format!("Le labo a échoué, c'est un défaut du programme : {error}")))
    }

    pub async fn refresh_folders(self: &Arc<Self>) {
        let refreshed = self.aside(|lab| {
            lab.bots.refresh();
            lab.detector.refresh();
        });
        if let Err(error) = refreshed.await {
            tracing::error!("{}", error.message);
        }
    }

    pub async fn start_bot(self: &Arc<Self>, id: &str) -> Result<(), ApiError> {
        let game = self.game.get();
        let game = game.ok_or_else(|| ApiError::conflict("Aucun jeu n'est ouvert : le bot n'aurait rien à voir."))?;
        let asked = id.to_owned();
        let address = self.aside(move |lab| {
            // Il vient peut-être d'être ajouté.
            lab.bots.refresh();
            lab.bots.check(&asked).map(|()| game.bot_address())
        });
        self.bots.start(id, address.await??).await
    }
}
