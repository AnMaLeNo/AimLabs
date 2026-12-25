//! Le temps que prend un regard, moteur par moteur et taille par taille.
//!
//! ```sh
//! cargo run --release -p aimlabs-detector --example latency -- [--engine cuda] [--model petit] [--side 256] [--every 2000]
//! ```
//!
//! `--every` : une image toutes les tant de microsecondes, attendue sans dormir ; `--sleep` : en dormant. Sans rien : les
//! images se suivent.

use std::error::Error;
use std::time::{Duration, Instant};

use aimlabs_detector::{Detector, Engine, Model};
use image::RgbImage;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().collect();
    let value = |name: &str| arguments.iter().position(|a| a == name).and_then(|at| arguments.get(at + 1));
    let engine: Engine = value("--engine").map_or(Ok(Engine::Auto), |name| name.parse())?;
    let count: usize = value("--count").map_or(Ok(3000), |count| count.parse())?;
    let every = Duration::from_micros(value("--every").map_or(Ok(0), |pause| pause.parse())?);
    let sleep = arguments.iter().any(|a| a == "--sleep");
    let models = value("--model").map_or(Model::BUILTIN.map(str::to_owned).to_vec(), |name| vec![name.clone()]);
    let sides = value("--side").map_or(Ok(vec![256, 384, 480]), |side| side.parse().map(|side| vec![side]))?;

    let picture = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images/deux.png"))?.to_rgb8();
    for name in &models {
        for side in &sides {
            let model = if name.contains('.') { Model::open(name)? } else { Model::builtin(name)? };
            // Le milieu de l'image, ou l'image entière au milieu d'un plus grand carré.
            let mut square = RgbImage::new(*side, *side);
            let corner = (i64::from(*side) - i64::from(picture.width())) / 2;
            image::imageops::replace(&mut square, &picture, corner, corner);
            let rgb = square.into_raw();

            let start = Instant::now();
            let mut detector = Detector::open(model, engine)?;
            detector.look(&rgb, *side)?;
            let ready = start.elapsed();
            let mut times = Vec::with_capacity(count);
            let mut people = 0;
            let mut next = Instant::now();
            for turn in 0..count + 300 {
                next += every;
                if sleep {
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
                while !every.is_zero() && Instant::now() < next {
                    std::hint::spin_loop();
                }
                let start = Instant::now();
                people = detector.look(&rgb, *side)?.people.len();
                if turn >= 300 {
                    times.push(start.elapsed().as_secs_f64() * 1e3);
                }
            }
            times.sort_unstable_by(f64::total_cmp);
            let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
            println!(
                "{:13} {name:6} {side} : médiane {:.3} ms, 90 % {:.3}, 99 % {:.3}, au mieux {:.3} ({people} personnes, prêt en {:.2} s)",
                detector.engine().to_string(),
                at(0.5),
                at(0.9),
                at(0.99),
                times[0],
                ready.as_secs_f32()
            );
        }
    }
    Ok(())
}
