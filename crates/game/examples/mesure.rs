//! Lance le jeu et dit ce qu'il vaut : images par seconde, temps de chaque image, latence jusqu'à une commande appliquée.
//!
//! ```sh
//! cargo run --release -p aimlabs-game --example mesure -- --offscreen 2560x1440 --seconds 10 --echo
//! ```
//!
//! `--echo` connecte un programme qui répond à chaque image sans réfléchir : ce qui reste est le jeu et le pont. Sans
//! `--offscreen`, le jeu s'ouvre dans sa fenêtre. Sans `--seconds`, il tourne jusqu'à ce qu'on le quitte.
//!
//! `--trial crossing|seen|situations|aim` passe une épreuve puis quitte ; `--oracle` la fait passer par le jeu. Un programme
//! lancé à part s'y connecte ; `--fire Débutant` lui permet de tirer.

use std::error::Error;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use aimlabs_assets::Catalog as Models;
use aimlabs_bridge::{Bot, Vision};
use aimlabs_core::bench::{
    AimConfig, AimHeight, BenchConfig, CrossingConfig, CrossingSpeeds, CrossingSuccess, SituationsConfig,
};
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Stage;
use aimlabs_game::{FrameTimes, GameOptions, Surface, Trial, run};
use aimlabs_lab::{Catalog, DEFAULT_PORT, Lab, LabOptions};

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
        trainer: Vec::new(),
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
    if let Some(bot) = arguments.get("--fire") {
        let params = settings.bot_params.entry(bot.to_owned()).or_default();
        params.insert("fire".into(), ParamValue::Toggle(true));
    }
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
            speeds: CrossingSpeeds::Limit { passes: 12, slowest: 0.5, fastest: 100.0 },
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
    if arguments.has("--echo") {
        let side = arguments.number("--side", 384.0) as u32;
        thread::spawn(move || echo(bot_port, side));
    }
    let seconds = arguments.number("--seconds", f64::INFINITY);
    let warmup = arguments.number("--warmup", 1.0);
    let seen = Arc::new(Mutex::new(Vec::<FrameTimes>::new()));
    let sees = seen.clone();
    let watch = Box::new(move |times: FrameTimes| {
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
            trial: bench.map(|bench| Trial { bench, oracle: arguments.has("--oracle") }),
            watch: Some(watch),
        },
    )?;
    if let Some(run) = run {
        println!("résultat {} : {:?}, {:?}, {:.1} s", run.id, run.player, run.headline, run.seconds);
        println!("conditions : {:?}", run.conditions);
    }
    report(&seen.lock().expect("le jeu est fermé"));
    Ok(())
}

/// Répond à chaque image par un signalement, et dit de temps en temps ce que le jeu mesure de lui.
fn echo(port: u16, side: u32) -> aimlabs_bridge::Result<()> {
    let mut game =
        Bot::new("Écho").version("1").sees(Vision::square(side)).game(&format!("127.0.0.1:{port}")).connect()?;
    while let Some(frame) = game.next_frame()? {
        game.mark(&frame)?;
    }
    Ok(())
}

fn report(frames: &[FrameTimes]) {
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
    println!("d'une image à la suivante   {}", spans(&|pair| pair[1].started_at - pair[0].started_at));
    println!("début → confiée au GPU      {}", spans(&|pair| pair[0].submitted_at - pair[0].started_at));
    println!("début → octets lisibles     {}", spans(&|pair| pair[0].done_at - pair[0].started_at));
}
