//! Un labo d'essai dans un dossier jetable, et le faux jeu qu'on y attache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_core::behavior::{BehaviorReport, Reactions, Reference, SessionSummary};
use aimlabs_core::bench::{BenchConfig, BenchResult, Headline, HeadlineUnit, SituationsConfig, SituationsResult};
use aimlabs_core::control::{GameCommand, GameSnapshot, Stats};
use aimlabs_core::run::{Run, RunConditions, RunPlayer};
use aimlabs_core::settings::{Rules, Settings, Stage};
use aimlabs_lab::api::{AgentInfo, ModelInfo, WeaponInfo};
use aimlabs_lab::{Analysis, Catalog, Game, Lab, LabOptions, Reply, VisionFrame};
use tempfile::TempDir;

use crate::client::Client;

/// Un labo servi sur un port libre. `client` lui parle comme le ferait la page.
pub struct World {
    pub lab: Arc<Lab>,
    pub client: Client,
    pub scratch: Arc<TempDir>,
    pub analyses: Arc<AtomicUsize>,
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
        let analyses = Arc::new(AtomicUsize::new(0));
        let lab = Lab::open(options(scratch.path(), analyses.clone())).unwrap();
        let served = lab.serve().unwrap();
        Self { lab: Arc::new(lab), client: Client::local(served.port), scratch, analyses }
    }

    pub fn attach(&self) -> Arc<FakeGame> {
        FakeGame::attach(&self.lab)
    }

    pub fn data(&self, name: &str) -> PathBuf {
        self.scratch.path().join("data").join(name)
    }

    /// Décrit un programme de visée dont la commande est un script.
    #[cfg(unix)]
    pub fn bot(&self, id: &str, script: &str) {
        write_bot(self.scratch.path(), id, &["sh", "-c", script]);
    }
}

pub fn options(scratch: &Path, analyses: Arc<AtomicUsize>) -> LabOptions {
    LabOptions {
        data_dir: scratch.join("data"),
        bots_dir: scratch.join("bots"),
        port: 0,
        catalog: Catalog {
            agents: vec![AgentInfo { slug: "jett".into(), name: "Jett".into() }],
            weapons: vec![WeaponInfo {
                slug: "vandal".into(),
                name: "Vandal".into(),
                automatic: true,
                shots_per_second: 9.75,
            }],
        },
        builtin_models: vec![ModelInfo {
            id: "livre-avec-le-jeu".into(),
            created_at: 1_797_000_000,
            builtin: true,
            parameters: 1.5,
            steps: 100_000,
            evaluation: Vec::new(),
        }],
        trainer: vec!["sh".into(), scratch.join("train.sh").into()],
        analysis: Box::new(CountShots { analyses }),
    }
}

pub fn write_bot(scratch: &Path, id: &str, run: &[&str]) {
    let dir = scratch.join("bots").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let run = serde_json::to_string(run).unwrap();
    std::fs::write(dir.join("bot.toml"), format!("name = 'Le {id}'\ndescription = 'Pour essayer.'\nrun = {run}\n"))
        .unwrap();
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
        view: [1920, 1080],
        vertical_fov: 70.5,
        gpu: "Carte d'essai".into(),
        fps: 240.0,
        stats: Stats::default(),
        bot: None,
        bench: None,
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
        player: RunPlayer::Bot { name: "Tireur".into(), version: "1".into(), params: BTreeMap::new(), remote: false },
        conditions: RunConditions {
            game_version: "0.1.0".into(),
            rules: Rules::default(),
            view: [1920, 1080],
            gpu: "Carte d'essai".into(),
            fps: 240.0,
            latency: None,
        },
        bench: BenchConfig::Situations(SituationsConfig::default()),
        result: BenchResult::Situations(SituationsResult::default()),
        headline: Headline { value: hit, unit: HeadlineUnit::Share },
        interrupted: false,
    }
}

/// Une partie, telle que le faux jeu l'enregistre : un octet par tir. Un « ! » la rend illisible.
pub fn recording(shots: usize) -> Vec<u8> {
    vec![b'x'; shots]
}

/// Une analyse qui compte les tirs : la note est leur nombre, plus cent s'il y a une référence.
struct CountShots {
    analyses: Arc<AtomicUsize>,
}

impl Analysis for CountShots {
    fn report(
        &self,
        id: &str,
        started_at: u64,
        recording: &[u8],
        reference: &Reference,
    ) -> Result<BehaviorReport, String> {
        self.analyses.fetch_add(1, Ordering::Relaxed);
        if recording.contains(&b'!') {
            return Err("un tir impossible".into());
        }
        let session = SessionSummary {
            id: id.into(),
            started_at,
            seconds: 60.0,
            stage: Stage::Arena,
            weapon: "vandal".into(),
            bot: None,
            shots: recording.len() as u32,
            hits: 0,
            score: Some(recording.len() as f32 + if reference.windows > 0 { 100.0 } else { 0.0 }),
            in_reference: reference.sessions.iter().any(|session| session == id),
        };
        Ok(BehaviorReport { session, reactions: Reactions::default(), measures: Vec::new(), likeness: None })
    }

    fn reference(&self, sessions: Vec<(String, Vec<u8>)>) -> Result<Reference, String> {
        let windows = sessions.iter().map(|(_, recording)| recording.len() as u32).sum();
        let sessions = sessions.into_iter().map(|(id, _)| id).collect();
        if windows < 10 {
            Err("Trop peu de tirs.".into())
        } else {
            Ok(Reference { sessions, windows, ..Default::default() })
        }
    }
}
