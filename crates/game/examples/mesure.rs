//! Lance le jeu et dit ce qu'il vaut : images par seconde, temps de chaque image, latence jusqu'à une commande appliquée.
//!
//! ```sh
//! cargo run --release -p aimlabs-game --example mesure -- --offscreen 2560x1440 --seconds 10 --echo
//! ```
//!
//! `--echo` connecte un bot qui répond à chaque image sans réfléchir : ce qui reste est le jeu et le pont. Sans
//! `--offscreen`, le jeu s'ouvre dans sa fenêtre. Sans `--seconds`, il tourne jusqu'à ce qu'on le quitte.
//!
//! `--shoot` fait aussi tirer ce bot cinq fois par seconde, `--switch` change de terrain toutes les deux secondes : le
//! rapport dit si une image est plus lente juste après. `--csv <fichier>` garde les instants de toutes les images.
//!
//! `--trial crossing|seen|situations|aim` fait passer une épreuve au bot, puis quitte ; `--bot debutant` lance celui-là,
//! `--fire` lui permet de tirer. `--oracle` la fait passer par le jeu.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use aimlabs_assets::Catalog as Models;
use aimlabs_bridge::{Bot, Vision};
use aimlabs_core::bench::{
    AimConfig, AimHeight, BenchConfig, BenchPlayer, CrossingConfig, CrossingSpeeds, CrossingSuccess, SituationsConfig,
};
use aimlabs_core::control::GameCommand;
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Stage;
use aimlabs_game::{FrameTimes, GameOptions, Surface, Trial, run};
use aimlabs_lab::{Catalog, DEFAULT_PORT, Lab, LabOptions, Trainer};

struct Arguments(Vec<String>);

impl Arguments {
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|argument| argument == name)
    }

    fn get(&self, name: &str) -> Option<&str> {
        let index = self.0.iter().position(|argument| argument == name)?;
        self.0.get(index + 1).map(String::as_str)
    }

    fn number(&self, name: &str, default: f64) -> f64 {
        self.get(name).and_then(|value| value.parse().ok()).unwrap_or(default)
    }
}

/// Ce qui pourrait ralentir une image, à l'horloge du jeu.
#[derive(Clone, Default)]
struct Moments {
    now: Arc<AtomicU64>,
    noted: Arc<Mutex<Vec<f64>>>,
}

impl Moments {
    fn tick(&self, now: f64) {
        self.now.store(now.to_bits(), Ordering::Relaxed);
    }

    fn note(&self) {
        let now = f64::from_bits(self.now.load(Ordering::Relaxed));
        self.noted.lock().expect("personne ne panique en le tenant").push(now);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt().with_max_level(tracing_subscriber::filter::LevelFilter::WARN).init();
    let arguments = Arguments(std::env::args().skip(1).collect());
    let data_dir = arguments.get("--data").map_or_else(|| std::env::temp_dir().join("aimlabs-mesure"), PathBuf::from);
    let lab = Lab::open(LabOptions {
        data_dir,
        bots_dir: "bots".into(),
        port: arguments.number("--lab-port", DEFAULT_PORT.into()) as u16,
        catalog: Catalog::default(),
        builtin_models: Vec::new(),
        trainer: Trainer { command: Vec::new(), obstacle: || None },
    })?;
    let catalog = Models::open(arguments.get("--models").unwrap_or("assets/ka"))?;
    let interface = lab.serve()?;
    println!("interface : {}", interface.url);

    let mut settings = lab.settings();
    match arguments.get("--stage") {
        Some("arena") => settings.stage = Stage::Arena,
        Some("showcase") => settings.stage = Stage::Showcase,
        Some("range") => settings.stage = Stage::Range,
        _ => {}
    }
    settings.display.fullscreen |= arguments.has("--fullscreen");
    settings.display.vsync |= arguments.has("--vsync");
    settings.network.remote_bots |= arguments.has("--remote-bots");
    let bench = arguments.get("--trial").map(|name| match name {
        "aim" => BenchConfig::Aim(AimConfig::default()),
        "situations" => BenchConfig::Situations(SituationsConfig { trials: 1, ..SituationsConfig::default() }),
        "seen" => BenchConfig::Crossing(CrossingConfig {
            success: CrossingSuccess::Seen,
            speeds: CrossingSpeeds::Fixed { passes: 10, speed: 8.0 },
            distances: vec![10.0],
            ..CrossingConfig::default()
        }),
        _ => BenchConfig::Crossing(CrossingConfig {
            distances: vec![5.0, 10.0],
            heights: vec![if arguments.has("--head") { AimHeight::Head } else { AimHeight::Chest }],
            ..CrossingConfig::default()
        }),
    });
    let surface = match arguments.get("--offscreen") {
        Some(size) => {
            let (width, height) = size.split_once('x').ok_or("--offscreen attend une taille, comme 1920x1080")?;
            Surface::Offscreen { size: [width.parse()?, height.parse()?] }
        }
        None => Surface::Window,
    };

    let bot_port = arguments.number("--bot-port", 7777.0) as u16;
    let moments = Moments::default();
    let shoots = arguments.has("--shoot");
    if arguments.has("--echo") || shoots {
        let side = arguments.number("--side", 384.0) as u32;
        let shots = shoots.then(|| moments.clone());
        thread::spawn(move || echo(bot_port, side, shots));
    }
    if shoots || arguments.has("--switch") {
        let (url, moments) = (interface.url.clone(), moments.clone());
        thread::spawn(move || if shoots { keep_armed(&url) } else { switch(&url, &moments) });
    }
    let seconds = arguments.number("--seconds", f64::INFINITY);
    let warmup = arguments.number("--warmup", 1.0);
    let seen = Arc::new(Mutex::new(Vec::<FrameTimes>::new()));
    let (sees, ticks) = (seen.clone(), moments.clone());
    let watch = Box::new(move |times: FrameTimes| {
        ticks.tick(times.done_at);
        if times.started_at >= warmup {
            sees.lock().expect("un seul fil écrit ici").push(times);
        }
        if times.started_at > warmup + seconds { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    });
    let run = run(
        &lab,
        GameOptions {
            surface,
            settings,
            catalog,
            bot_port,
            interface: (!arguments.has("--no-interface")).then_some(interface),
            bot: arguments.get("--bot").map(str::to_owned),
            trial: bench.map(|bench| Trial {
                bench,
                player: if arguments.has("--oracle") { BenchPlayer::Oracle } else { BenchPlayer::Bot },
                params: if arguments.has("--fire") { fire() } else { BTreeMap::new() },
            }),
            watch: Some(watch),
        },
    )?;
    if let Some(run) = run {
        println!("résultat {} : {:?}, {:?}, {:.1} s", run.id, run.player, run.headline, run.seconds);
        println!("conditions : {:?}", run.conditions);
    }
    let seen = seen.lock().expect("le jeu est fermé");
    if let Some(path) = arguments.get("--csv") {
        let line = |times: &FrameTimes| {
            let FrameTimes { started_at, submitted_at, done_at, shown } = times;
            format!("{started_at:.6},{submitted_at:.6},{done_at:.6},{}\n", u8::from(*shown))
        };
        fs::write(path, seen.iter().map(line).collect::<String>())?;
    }
    report(&seen, &moments.noted.lock().expect("personne ne panique en le tenant"));
    Ok(())
}

fn fire() -> BTreeMap<String, ParamValue> {
    BTreeMap::from([("fire".to_owned(), ParamValue::Toggle(true))])
}

/// Répond à chaque image par un signalement ; tire aussi, si on lui demande de noter quand.
fn echo(port: u16, side: u32, shots: Option<Moments>) -> aimlabs_bridge::Result<()> {
    let mut game =
        Bot::new("Écho").version("1").sees(Vision::square(side)).game(&format!("127.0.0.1:{port}")).connect()?;
    let mut next_shot = 0.0;
    while let Some(frame) = game.next_frame()? {
        game.mark(&frame)?;
        if let Some(shots) = &shots
            && frame.armed()
            && frame.time() >= next_shot
        {
            next_shot = frame.time() + 0.2;
            shots.note();
            game.fire()?;
        }
    }
    Ok(())
}

/// Demande quelque chose au jeu, comme le ferait l'interface.
fn ask(url: &str, command: &GameCommand) -> io::Result<()> {
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let body = serde_json::to_string(command)?;
    let mut stream = TcpStream::connect(address)?;
    write!(
        stream,
        "POST /api/game HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.read_to_end(&mut Vec::new())?;
    Ok(())
}

fn keep_armed(url: &str) {
    while ask(url, &GameCommand::Arm(true)).is_ok() {
        thread::sleep(Duration::from_millis(500));
    }
}

fn switch(url: &str, moments: &Moments) {
    for stage in [Stage::Arena, Stage::Showcase, Stage::Range].into_iter().cycle() {
        thread::sleep(Duration::from_secs(2));
        moments.note();
        if ask(url, &GameCommand::SetStage(stage)).is_err() {
            return;
        }
    }
}

fn report(frames: &[FrameTimes], moments: &[f64]) {
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else { return };
    let span = last.started_at - first.started_at;
    println!("{:.0} images/s ({} images en {span:.1} s)", (frames.len() - 1) as f64 / span, frames.len());
    let spans = |of: &dyn Fn(&[FrameTimes]) -> f64| {
        let mut spans: Vec<f64> = frames.windows(2).map(|pair| of(pair) * 1e3).collect();
        spans.sort_by(f64::total_cmp);
        let at = |share: f64| spans[((spans.len() - 1) as f64 * share) as usize];
        format!("médiane {:6.3}   p90 {:6.3}   p99 {:6.3}   pire {:7.3} ms", at(0.5), at(0.9), at(0.99), at(1.0))
    };
    let shown: Vec<&FrameTimes> = frames.iter().filter(|times| times.shown).collect();
    if let [first, .., last] = shown[..] {
        let gaps = shown.windows(2).map(|pair| (pair[1].started_at - pair[0].started_at) * 1e3);
        let rate = (shown.len() - 1) as f64 / (last.started_at - first.started_at);
        println!(
            "{rate:.1} images montrées au joueur par seconde, {:.1} ms entre deux au pire",
            gaps.fold(0.0, f64::max)
        );
    }
    // Ce que l'écran demande à la carte graphique retombe sur l'image suivante : on les compte ensemble.
    let pair = |shown: bool| {
        let kept = |three: &&[FrameTimes]| three[0].shown == shown && (shown || !three[1].shown);
        let ahead = |three: &[FrameTimes]| (three[2].started_at - three[0].started_at) * 1e3;
        let mut spans: Vec<f64> = frames.windows(3).filter(kept).map(ahead).collect();
        spans.sort_by(f64::total_cmp);
        spans.get(spans.len() / 2).copied()
    };
    if let (Some(shown), Some(kept)) = (pair(true), pair(false)) {
        println!(
            "en montrer une coûte        {:.3} ms ({shown:.3} pour deux images, au lieu de {kept:.3})",
            shown - kept
        );
    }
    println!("d'une image à la suivante   {}", spans(&|pair| pair[1].started_at - pair[0].started_at));
    println!("début → confiée au GPU      {}", spans(&|pair| pair[0].submitted_at - pair[0].started_at));
    println!("début → octets lisibles     {}", spans(&|pair| pair[0].done_at - pair[0].started_at));
    let slowest = |after: f64| {
        let mut slowest: Vec<f64> = moments.iter().filter_map(|moment| slowest(frames, moment + after)).collect();
        slowest.sort_by(f64::total_cmp);
        let (middle, last) = (slowest.get(slowest.len() / 2)?, slowest.last()?);
        Some(format!("médiane {middle:6.3}   pire {last:7.3} ms ({} fois)", slowest.len()))
    };
    if let (Some(after), Some(later)) = (slowest(0.0), slowest(WINDOW)) {
        println!("la plus lente juste après   {after}");
        println!("la plus lente un peu après  {later}");
    }
}

/// Secondes pendant lesquelles un évènement peut ralentir une image.
const WINDOW: f64 = 0.1;

/// Le plus long passage d'une image à la suivante, en millisecondes, dans la fenêtre qui commence là.
fn slowest(frames: &[FrameTimes], from: f64) -> Option<f64> {
    let first = frames.partition_point(|times| times.started_at < from);
    let last = frames.partition_point(|times| times.started_at < from + WINDOW);
    let around = frames.get(first.saturating_sub(1)..last)?;
    around.windows(2).map(|pair| (pair[1].started_at - pair[0].started_at) * 1e3).max_by(f64::total_cmp)
}
