//! Apprend sur les images de synthèse.
mod toy;

use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use aimlabs_detector::Size;
use aimlabs_detector::train::{Batch, Recipe, Sample, Trainer};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;
use rayon::prelude::*;
use toy::{Setting, Toy};

fn argument(name: &str, otherwise: &str) -> String {
    let all: Vec<String> = std::env::args().collect();
    all.iter().position(|a| a == name).and_then(|at| all.get(at + 1).cloned()).unwrap_or(otherwise.into())
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let number = |name: &str, otherwise: &str| argument(name, otherwise).parse::<usize>().unwrap();
    let (side, batch, steps) = (number("--side", "256"), number("--batch", "16"), number("--steps", "2000"));
    let margin = number("--margin", "64");
    let list = |name: &str, otherwise: &str| -> Vec<usize> {
        argument(name, otherwise).split(',').map(|n| n.parse().unwrap()).collect()
    };
    let channels = list("--channels", "16,24,48,96,128");
    let depth = list("--depth", "1,2,2,1");
    let last = number("--last", "24");
    rayon::ThreadPoolBuilder::new().num_threads(number("--threads", "8")).build_global()?;

    let toy = Toy::open("assets/ka")?;
    let test = |setting: fn(f32, f32) -> Setting, seed: u64| -> Vec<Sample> {
        let ranges = aimlabs_detector::train::RANGES;
        (0..200 * ranges.len())
            .into_par_iter()
            .map(|index| {
                let [from, to] = ranges[index % ranges.len()];
                toy.sample(setting(from, to), seed + index as u64, number("--test", "256"))
            })
            .collect()
    };
    let start = Instant::now();
    let whole = test(|from, to| Setting::Whole { from, to }, 1 << 40);
    let hidden = test(|from, to| Setting::Hidden { from, to }, 1 << 41);
    println!("{} images d'évaluation en {:.1} s", whole.len() + hidden.len(), start.elapsed().as_secs_f32());

    let recipe = Recipe {
        side: side as u32,
        batch,
        steps: steps as u32,
        rate: argument("--rate", "0.002").parse()?,
        ..Recipe::new("essai", Size::Small)
    };
    let mut trainer =
        Trainer::experiment(recipe.clone(), channels.try_into().unwrap(), depth.try_into().unwrap(), last);

    let (sender, receiver) = sync_channel::<Batch>(6);
    // Une réserve d'images que des fils renouvellent sans cesse : chacune sert plusieurs fois, vue autrement.
    let start = Instant::now();
    let reserve: Vec<Arc<Sample>> = (0..number("--pool", "3000"))
        .into_par_iter()
        .map(|index| Arc::new(toy.sample(Setting::Anything, index as u64, side + margin)))
        .collect();
    let size = reserve.len();
    println!("{size} images en réserve en {:.1} s", start.elapsed().as_secs_f32());
    let reserve = Mutex::new(reserve);
    let (rendered, done) = (AtomicU64::new(size as u64), AtomicBool::new(false));
    let start = Instant::now();
    std::thread::scope(|scope| {
        let (toy, reserve, rendered, done, recipe) = (&toy, &reserve, &rendered, &done, &recipe);
        for _ in 0..number("--renderers", "6") {
            scope.spawn(move || {
                while !done.load(Relaxed) {
                    let index = rendered.fetch_add(1, Relaxed);
                    let sample = Arc::new(toy.sample(Setting::Anything, index, side + margin));
                    reserve.lock().unwrap()[index as usize % size] = sample;
                }
            });
        }
        scope.spawn(move || {
            let mut rng = Pcg32::seed_from_u64(7);
            for step in 0..steps {
                let samples: Vec<Arc<Sample>> = {
                    let reserve = reserve.lock().unwrap();
                    (0..batch).map(|_| reserve[rng.random_range(0..size)].clone()).collect()
                };
                if sender.send(recipe.prepare(step as u32, &samples)).is_err() {
                    return;
                }
            }
        });
        let mut waited = 0.0;
        for step in 1..=steps {
            let before = Instant::now();
            let lot = receiver.recv().unwrap();
            waited += before.elapsed().as_secs_f32();
            trainer.learn(lot);
            // Ne pas laisser la carte prendre trop de retard sur le processeur.
            if step == 1 || step % (steps / 20).max(1) == 0 {
                println!(
                    "pas {step:6} · écart {:.4} · {:.1} s · {:.1} s d'attente des images",
                    trainer.loss(),
                    start.elapsed().as_secs_f32(),
                    waited
                );
            }
        }
        done.store(true, Relaxed);
        println!("{} images dessinées", rendered.load(Relaxed));
    });
    let start = Instant::now();
    for (name, samples) in [("entiers", &whole), ("cachés", &hidden)] {
        for at in [256, 384] {
            if at > samples[0].side() {
                continue;
            }
            println!(
                "{name} {at} : trouvés  écart (90 %)     tête : dit / à tort | à 1 %      corps : dit / à tort | à 1 % | à 3 %"
            );
            let score = trainer.score(samples, at);
            for (row, [head, body, body3, p90]) in score.rows().iter().zip(score.at_one_percent()) {
                println!(
                    "  {:3.0}–{:3.0} m  {:5.1} %  {:5.2} ({:5.2}) px   {:5.1} / {:4.2} | {:5.1}      {:5.1} / {:4.2} | {:5.1} | {:5.1}",
                    row.from_metres,
                    row.to_metres,
                    100.0 * row.found,
                    row.head_error,
                    p90,
                    100.0 * row.head_recall,
                    100.0 * row.head_false,
                    100.0 * head,
                    100.0 * row.body_recall,
                    100.0 * row.body_false,
                    100.0 * body,
                    100.0 * body3
                );
            }
        }
    }
    let save = argument("--save", "");
    if !save.is_empty() {
        trainer.evaluate(&whole);
        trainer.model().save(&save)?;
    }
    println!("évalué en {:.1} s", start.elapsed().as_secs_f32());
    Ok(())
}
