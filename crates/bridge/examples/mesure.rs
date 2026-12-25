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

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_bridge::{Bot, BotCommand, Encoding, Picture, Server, Vision};

const SCREEN: [u32; 2] = [1920, 1080];
const FOCAL: f32 = 730.0;
const PORT: u16 = 7778;
/// Des captures du jeu : 384 pixels de côté, au milieu de l'écran.
const SHOTS: [&[u8]; 3] =
    [include_bytes!("images/5m.png"), include_bytes!("images/20m.png"), include_bytes!("images/10m-arme.png")];
const SHOT_SIDE: usize = 384;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name| {
        let at = arguments.iter().position(|argument| argument == name)?;
        Some(arguments[at + 1].as_str())
    };
    let encoding = match option("--encoding") {
        None | Some("auto") => Encoding::Auto,
        Some("raw") => Encoding::Raw,
        Some("qoi") => Encoding::Qoi,
        Some(other) => panic!("encodage inconnu : {other}"),
    };
    let side = option("--side").map_or(384, |side| side.parse().unwrap());
    let vision = Vision { encoding, ..Vision::square(side) };
    let rate = option("--rate").map_or(500.0, |rate| rate.parse().unwrap());
    let seconds = option("--seconds").map_or(5.0, |seconds| seconds.parse().unwrap());

    let start = Instant::now();
    let clock = move || start.elapsed().as_secs_f64();
    match arguments.first().map(String::as_str) {
        Some("jeu") => play(&Server::open(PORT, true, clock).unwrap(), clock, rate, seconds),
        Some("bot") => answer(Bot::new("Mesure").sees(vision), |_| {}),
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
    let shots = SHOTS.map(decode);
    println!("J'attends le programme sur {}.", server.address());
    while !server.is_connected() {
        thread::sleep(Duration::from_millis(10));
    }
    let count = (rate * seconds) as usize;
    let mut times = Vec::with_capacity(count);
    let mut trips = Vec::new();
    let begun = clock();
    for id in 0..count {
        sleep_until(&clock, begun + id as f64 / rate);
        let Some(view) = server.view(SCREEN, FOCAL) else { break };
        let shot = &shots[id / 50 % shots.len()];
        let time = clock();
        times.push(time);
        let picture = Picture {
            id: id as u64,
            time,
            captured_at: time,
            image: view.image,
            yaw: 0.0,
            pitch: 0.0,
            armed: true,
            truth: None,
        };
        server.show(picture, |pixels| crop(shot, view.image.width as usize, pixels));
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
        if let BotCommand::Mark { frame } = command.command {
            let time = times[frame as usize];
            trips.push((time, (command.at - time) * 1e3));
        }
    }
}

/// Dort, puis finit en attente active : c'est la cadence qu'on mesure, pas le réveil du système.
fn sleep_until(clock: impl Fn() -> f64, instant: f64) {
    while let left @ 0.0.. = instant - clock() {
        if left > 0.0003 {
            thread::sleep(Duration::from_secs_f64(left - 0.0002));
        } else {
            std::hint::spin_loop();
        }
    }
}

fn report(what: &str, trips: &[(f64, f64)]) {
    let quantile = |trips: &[(f64, f64)], share: f64| {
        let mut values: Vec<f64> = trips.iter().map(|(_, trip)| *trip).collect();
        values.sort_by(f64::total_cmp);
        values
            .get(((values.len() as f64 * share) as usize).min(values.len().saturating_sub(1)))
            .copied()
            .unwrap_or(f64::NAN)
    };
    let [median, ninth, last, worst] = [0.5, 0.9, 0.99, 1.0].map(|share| quantile(trips, share));
    println!("  {what:<20} médiane {median:.3}   9e décile {ninth:.3}   99e centile {last:.3}   pire {worst:.3}");
    // La latence dérive-t-elle ? Une médiane par cinquième de la mesure.
    let fifths: Vec<_> =
        trips.chunks(trips.len().div_ceil(5).max(1)).map(|part| format!("{:.3}", quantile(part, 0.5))).collect();
    println!("  {:<20} {}", "au fil du temps", fifths.join("  "));
}

fn decode(png: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    assert_eq!(pixels.len(), 3 * SHOT_SIDE * SHOT_SIDE);
    pixels
}

/// Le milieu de la capture.
fn crop(shot: &[u8], side: usize, pixels: &mut [u8]) {
    let edge = (SHOT_SIDE - side) / 2;
    for (row, line) in pixels.chunks_exact_mut(3 * side).enumerate() {
        let start = 3 * ((edge + row) * SHOT_SIDE + edge);
        line.copy_from_slice(&shot[start..start + 3 * side]);
    }
}
