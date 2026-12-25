//! Mesure le pont avec un jeu simulé et un programme qui répond aussitôt à chaque image.
//!
//! ```sh
//! # le jeu et le programme ici, par la boucle locale
//! cargo run --release -p aimlabs-bridge --example mesure
//! # à travers le réseau : le jeu ici, le programme là-bas
//! cargo run --release -p aimlabs-bridge --example mesure -- jeu
//! cargo run --release -p aimlabs-bridge --example mesure -- bot --game 192.168.1.181:7778
//! ```
//!
//! Options du jeu : `--rate 500` (images par seconde), `--seconds 5`. Options du programme : `--side 384` (pixels),
//! `--encoding auto`, `raw` ou `qoi`.
#![expect(clippy::unwrap_used, reason = "un programme de mesure s'arrête à la première erreur")]

mod common;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_bridge::{Bot, BotCommand, Encoding, Picture, Server, Vision};

const SCREEN: [u32; 2] = [1920, 1080];
const FOCAL: f32 = 703.74;
const PORT: u16 = 7778;

fn main() {
    let encoding = match common::option("--encoding", String::from("auto")).as_str() {
        "auto" => Encoding::Auto,
        "raw" => Encoding::Raw,
        "qoi" => Encoding::Qoi,
        other => panic!("encodage inconnu : {other}"),
    };
    let vision = Vision { encoding, ..Vision::square(common::option("--side", 384)) };
    let (rate, seconds) = (common::option("--rate", 500.0), common::option("--seconds", 5.0));

    let start = Instant::now();
    let clock = move || start.elapsed().as_secs_f64();
    match std::env::args().nth(1).as_deref() {
        Some("jeu") => play(&Server::open(PORT, true, clock).unwrap(), clock, rate, seconds),
        Some("bot") => {
            let game = common::option("--game", format!("127.0.0.1:{PORT}"));
            answer(Bot::new("Mesure").sees(vision).game(&game), |_| {});
        }
        _ => {
            let server = Server::open(0, false, clock).unwrap();
            let bot = Bot::new("Mesure").sees(vision).game(&server.address().to_string());
            let trips = Arc::new(Mutex::new(Vec::new()));
            let arrivals = Arc::clone(&trips);
            // Dans le même programme, une seule horloge : l'aller se mesure seul.
            let bot = thread::spawn(move || {
                answer(bot, |time| arrivals.lock().unwrap().push((time, (clock() - time) * 1e3)));
            });
            play(&server, clock, rate, seconds);
            bot.join().unwrap();
            report("déposée → en main", &trips.lock().unwrap());
        }
    }
}

/// Le programme : il signale chaque image dès qu'il l'a.
fn answer(bot: Bot, mut arrived: impl FnMut(f64)) {
    let mut game = bot.connect().unwrap();
    while let Some(frame) = game.next_frame().unwrap() {
        arrived(frame.time());
        game.mark(&frame).unwrap();
    }
}

/// Le jeu : il dépose une image à chaque battement et note quand la réponse arrive.
fn play(server: &Server, clock: impl Fn() -> f64, rate: f64, seconds: f64) {
    let mut shots = Vec::new();
    println!("J'attends le programme sur {}.", server.address());
    while !server.is_connected() {
        thread::sleep(Duration::from_millis(10));
    }
    let count = (rate * seconds) as usize;
    let mut times = Vec::with_capacity(count);
    let mut trips = Vec::new();
    let epoch = Instant::now();
    for id in 0..count {
        common::sleep_until(epoch + Duration::from_secs_f64(id as f64 / rate));
        let Some(view) = server.view(SCREEN, FOCAL) else { break };
        if shots.is_empty() {
            shots = common::shots(view.image.width as usize);
        }
        let shot = &shots[id / 50 % shots.len()];
        let time = clock();
        times.push(time);
        let picture = Picture {
            id: id as u64 + 1,
            time,
            captured_at: time,
            image: view.image,
            yaw: 0.0,
            pitch: 0.0,
            armed: true,
            truth: None,
        };
        server.show(picture, |pixels| pixels.copy_from_slice(shot));
        listen(server, &times, &mut trips);
    }
    thread::sleep(Duration::from_millis(200));
    listen(server, &times, &mut trips);
    let answered = 100.0 * trips.len() as f64 / count as f64;
    println!("{rate} images/s pendant {seconds} s : {answered:.1} % ont reçu une réponse (millisecondes)");
    report("déposée → réponse", &trips);
    println!("  ce que l'interface en montre : {:?}", server.status().and_then(|status| status.latency));
    server.dismiss();
}

/// Les réponses arrivées : pour chacune, l'instant de son image et le temps qu'elle a mis.
fn listen(server: &Server, times: &[f64], trips: &mut Vec<(f64, f64)>) {
    for command in server.take_commands() {
        if let BotCommand::Mark { frame } | BotCommand::AimAt { frame, .. } = command.command {
            let time = times[frame as usize - 1];
            trips.push((time, (command.at - time) * 1e3));
        }
    }
}

fn report(what: &str, trips: &[(f64, f64)]) {
    let quantile =
        |trips: &[(f64, f64)], share| common::quantile(&trips.iter().map(|(_, trip)| *trip).collect::<Vec<_>>(), share);
    let [median, ninth, last, worst] = [0.5, 0.9, 0.99, 1.0].map(|share| quantile(trips, share));
    println!("  {what:<20} médiane {median:.3}   9e décile {ninth:.3}   99e centile {last:.3}   pire {worst:.3}");
    // La latence dérive-t-elle ? Une médiane par cinquième de la mesure.
    let fifths: Vec<_> =
        trips.chunks(trips.len().div_ceil(5).max(1)).map(|part| format!("{:.3}", quantile(part, 0.5))).collect();
    println!("  {:<20} {}", "au fil du temps", fifths.join("  "));
}
