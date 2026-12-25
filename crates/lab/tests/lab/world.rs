//! Un labo d'essai dans un dossier jetable, et le faux jeu qu'on y attache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_core::behavior::{Conditions, Moment, Recording, RecordingChunk, SessionSummary};
use aimlabs_core::bench::{BenchConfig, BenchResult, Headline, HeadlineUnit, SituationsConfig, SituationsResult};
use aimlabs_core::control::{GameCommand, GameSnapshot, Place, Stats};
use aimlabs_core::params::{ParamKind, ParamSpec, ParamValue};
use aimlabs_core::run::{Run, RunConditions, RunPlayer};
use aimlabs_core::settings::{Rules, Settings, Stage};
use aimlabs_core::sim::Shooter;
use aimlabs_lab::api::{AgentInfo, ModelInfo, WeaponInfo};
use aimlabs_lab::{Catalog, Game, Lab, LabOptions, Reply, Trainer, VisionFrame};
use tempfile::TempDir;

use crate::client::Client;

/// Un labo servi sur un port libre. `client` lui parle comme le ferait la page.
pub struct World {
    pub lab: Arc<Lab>,
    pub client: Client,
    pub scratch: Arc<TempDir>,
}

impl World {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// `prepare` reçoit le dossier avant que le labo ne s'ouvre.
    pub fn with(prepare: impl FnOnce(&Path)) -> Self {
        let scratch = Arc::new(tempfile::tempdir().unwrap());
        prepare(scratch.path());
        Self::open(scratch)
    }

    /// Ferme ce labo et en ouvre un autre sur le même dossier.
    pub fn reopened(self) -> Self {
        let scratch = self.scratch.clone();
        drop(self);
        Self::open(scratch)
    }

    fn open(scratch: Arc<TempDir>) -> Self {
        let options = options(scratch.path());
        Self::opened(scratch, options)
    }

    /// `options` : un labo qui n'est pas celui de tous les essais.
    pub fn opened(scratch: Arc<TempDir>, options: LabOptions) -> Self {
        #[cfg(unix)]
        allow_many_labs();
        let lab = Lab::open(options).unwrap();
        let served = lab.serve().unwrap();
        Self { lab: Arc::new(lab), client: Client::local(served.port), scratch }
    }

    pub fn attach(&self) -> Arc<FakeGame> {
        FakeGame::attach(&self.lab)
    }

    /// Les parties finies de la liste : celle qui s'enregistre y est aussi, un instant ou plus.
    pub fn sessions(&self) -> Vec<SessionSummary> {
        let list = self.client.get("/api/sessions").json::<Vec<SessionSummary>>();
        list.into_iter().filter(|session| !session.ongoing).collect()
    }

    pub fn data(&self, name: &str) -> PathBuf {
        self.scratch.path().join("data").join(name)
    }

    /// Décrit un bot dont la commande est un script.
    #[cfg(unix)]
    pub fn bot(&self, id: &str, script: &str) {
        write_bot(self.scratch.path(), id, &["sh", "-c", script]);
    }
}

pub fn options(scratch: &Path) -> LabOptions {
    LabOptions {
        data_dir: scratch.join("data"),
        bots_dir: scratch.join("bots"),
        port: 0,
        catalog: Catalog {
            agents: vec![AgentInfo { slug: "jett".into(), name: "Jett".into() }],
            weapons: vec![weapon("vandal", 9.75), weapon("escargot", 0.1)],
        },
        builtin_models: vec![ModelInfo {
            id: "livre-avec-le-jeu".into(),
            created_at: 1_797_000_000,
            builtin: true,
            parameters: 1.5,
            steps: 100_000,
            evaluation: Vec::new(),
        }],
        trainer: Trainer { command: vec!["sh".into(), scratch.join("train.sh").into()], obstacle: || None },
    }
}

fn weapon(slug: &str, shots_per_second: f32) -> WeaponInfo {
    WeaponInfo { slug: slug.into(), name: slug.to_uppercase(), automatic: true, shots_per_second, reach: None }
}

pub fn write_bot(scratch: &Path, id: &str, run: &[&str]) {
    write_bot_file(&scratch.join("bots").join(id).join("bot.toml"), id, run);
}

/// La description d'un bot, dans ce fichier-là.
pub fn write_bot_file(file: &Path, id: &str, run: &[&str]) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let run = serde_json::to_string(run).unwrap();
    std::fs::write(file, format!("name = 'Le {id}'\ndescription = 'Pour essayer.'\nrun = {run}\n")).unwrap();
}

/// macOS ne donne que 256 descripteurs à un programme, assez pour un labo mais pas pour ceux de tous les essais à la fois.
#[cfg(unix)]
fn allow_many_labs() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    if std::env::var_os(ALONE).is_none() {
        let Rlimit { current, maximum } = getrlimit(Resource::Nofile);
        let wanted = maximum.map_or(4096, |maximum| maximum.min(4096));
        if current.is_some_and(|current| current < wanted) {
            setrlimit(Resource::Nofile, Rlimit { current: Some(wanted), maximum }).unwrap();
        }
    }
}

const ALONE: &str = "AIMLABS_ESSAI_SEUL";

/// Refait cet essai dans un processus à lui : ses descripteurs et ses variables d'environnement n'y sont qu'à lui.
pub fn alone(essay: &str, environment: &[(&str, &Path)], body: impl FnOnce()) {
    if std::env::var_os(ALONE).is_some() {
        return body();
    }
    let mut again = Command::new(std::env::current_exe().unwrap());
    let again = again.args(["--exact", essay, "--nocapture"]).env(ALONE, "").envs(environment.iter().copied());
    assert!(again.status().unwrap().success());
}

/// Attend que `condition` soit vraie, ou échoue.
pub fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "toujours pas : {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------------------------------------- le faux jeu

/// Un jeu réduit à sa boucle : à chaque image elle prend les demandes, met à jour son état et le dépose.
pub struct FakeGame {
    requests: Sender<(GameCommand, Reply)>,
    snapshot: Mutex<Arc<GameSnapshot>>,
    pub vision: Mutex<Option<VisionFrame>>,
    /// Combien de fois le labo a demandé l'état et l'image.
    pub snapshots_asked: AtomicUsize,
    pub visions_asked: AtomicUsize,
    /// La plus longue image de la boucle, en microsecondes.
    pub longest_frame: AtomicUsize,
    pub stuck: AtomicBool,
    weight: AtomicUsize,
}

impl FakeGame {
    pub fn attach(lab: &Arc<Lab>) -> Arc<Self> {
        let (requests, inbox) = channel();
        let game = Arc::new(Self {
            requests,
            snapshot: Mutex::new(Arc::new(snapshot(lab.settings()))),
            vision: Mutex::default(),
            snapshots_asked: AtomicUsize::new(0),
            visions_asked: AtomicUsize::new(0),
            longest_frame: AtomicUsize::new(0),
            stuck: AtomicBool::new(false),
            weight: AtomicUsize::new(0),
        });
        lab.attach_game(game.clone());
        let (looping, lab) = (Arc::downgrade(&game), Arc::downgrade(lab));
        thread::spawn(move || {
            while let Some(game) = looping.upgrade() {
                let start = Instant::now();
                if !game.stuck.load(Ordering::Relaxed) {
                    game.frame(&inbox, &lab);
                }
                game.longest_frame.fetch_max(start.elapsed().as_micros() as usize, Ordering::Relaxed);
                drop(game);
                thread::sleep(Duration::from_millis(1));
            }
        });
        game
    }

    fn frame(&self, inbox: &Receiver<(GameCommand, Reply)>, lab: &Weak<Lab>) {
        let mut state = (**self.snapshot.lock().unwrap()).clone();
        state.stats.shots += 1;
        state.gpu = "x".repeat(self.weight.load(Ordering::Relaxed));
        for (command, reply) in inbox.try_iter() {
            match command {
                GameCommand::Quit => reply.refuse("Le faux jeu ne se ferme pas."),
                GameCommand::SetNetwork(network) => {
                    state.settings.network = network;
                    if let Some(lab) = lab.upgrade() {
                        lab.save_settings(state.settings.clone());
                    }
                    reply.accept();
                }
                GameCommand::SetStage(stage) => {
                    state.settings.stage = stage;
                    reply.accept();
                }
                _ => drop(reply),
            }
        }
        *self.snapshot.lock().unwrap() = Arc::new(state);
    }

    pub fn state(&self) -> Arc<GameSnapshot> {
        self.snapshot.lock().unwrap().clone()
    }

    /// Alourdit l'état de tant d'octets, dès l'image suivante.
    pub fn weigh(&self, bytes: usize) {
        self.weight.store(bytes, Ordering::Relaxed);
        eventually("l'état est lourd", || self.state().gpu.len() == bytes);
    }
}

impl Game for FakeGame {
    fn request(&self, command: GameCommand, reply: Reply) {
        self.requests.send((command, reply)).unwrap();
    }

    fn snapshot(&self) -> Arc<GameSnapshot> {
        self.snapshots_asked.fetch_add(1, Ordering::Relaxed);
        self.state()
    }

    fn vision(&self) -> Option<VisionFrame> {
        self.visions_asked.fetch_add(1, Ordering::Relaxed);
        self.vision.lock().unwrap().clone()
    }

    fn bot_address(&self) -> String {
        "127.0.0.1:7777".into()
    }
}

fn snapshot(settings: Settings) -> GameSnapshot {
    GameSnapshot {
        settings,
        playing: false,
        place: Place { x: 0.0, z: 0.0, yaw: 0.0 },
        view: [1920, 1080],
        vertical_fov: 70.5,
        keyboard: BTreeMap::new(),
        gpu: "Carte d'essai".into(),
        fps: 240.0,
        resting: false,
        stats: Stats::default(),
        bot: None,
        bench: None,
        stopped: None,
        recording: None,
        bot_addresses: Vec::new(),
    }
}

// ---------------------------------------------------------------------------------------------- ce qui se garde

/// Une épreuve, `hit` réussites sur `trials` essais.
pub fn run(started_at: u64, hit: f64) -> Run {
    Run {
        id: String::new(),
        started_at,
        seconds: 42.0,
        player: RunPlayer::Bot {
            name: "Tireur".into(),
            version: "1".into(),
            params: vec![ParamSpec {
                id: "confidence".into(),
                label: "Confiance minimale".into(),
                help: "En dessous, il ne tire pas.".into(),
                kind: ParamKind::Slider { min: 0.0, max: 1.0, step: 0.05, unit: String::new() },
                default: ParamValue::Number(0.5),
                key: None,
            }],
            values: BTreeMap::from([("confidence".into(), ParamValue::Number(0.35))]),
            remote: false,
        },
        conditions: RunConditions {
            game_version: "0.1.0".into(),
            rules: Rules::default(),
            view: [1920, 1080],
            gpu: "Carte d'essai".into(),
            fps: 240.0,
            region: Some([480, 480]),
            image: Some([320, 320]),
            latency: None,
        },
        bench: BenchConfig::Situations(SituationsConfig::default()),
        result: BenchResult::Situations(SituationsResult::default()),
        headline: Headline { value: hit, unit: HeadlineUnit::Share },
        interrupted: None,
    }
}

/// Une partie de tant de tirs, un par seconde, telle que `core` l'enregistre.
pub fn recording(shots: u32) -> Vec<u8> {
    let by = Shooter::Player;
    let mut events = vec![(0.0, Moment::Playing)];
    for shot in 0..shots {
        let at = f64::from(shot);
        events.push((at, Moment::Press { by, place: None }));
        events.push((at + 0.01, Moment::Shot { by, hit: None }));
        events.push((at + 0.1, Moment::Release { by }));
    }
    let weapon = "vandal".into();
    let conditions = Conditions { stage: Stage::Arena, weapon, automatic: true, bot: None, degrees_per_count: 0.07 };
    let mut bytes = Vec::new();
    Recording { conditions, events }.write(&mut bytes).unwrap();
    bytes
}

/// Une partie enregistrée d'un seul tenant.
pub fn whole(session: u32, shots: u32) -> RecordingChunk {
    RecordingChunk { session, bytes: recording(shots), last: true }
}
