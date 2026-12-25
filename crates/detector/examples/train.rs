//! Apprend un modèle sur les images de synthèse de `toy`, de bout en bout, et dit ce qu'il vaut.
//!
//! ```sh
//! cargo run --release -p aimlabs-detector --features train --example train -- petit.safetensors [--size grand] [--steps 20000]
//! ```
//!
//! Interrompu, il reprend où il en était : l'apprentissage en cours est gardé à côté du modèle.

mod toy;

use std::collections::VecDeque;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::Instant;

use aimlabs_detector::train::{RANGES, Recipe, Sample, Trainer};
use aimlabs_detector::{Engine, EvaluationRow, Size};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;
use rayon::prelude::*;
use toy::{Setting, Toy};

type Outcome<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

/// Images gardées en réserve, et images neuves à chaque lot : chacune sert plusieurs fois, vue autrement.
const RESERVE: usize = 4096;
const FRESH: usize = 16;
/// Ce que montre un échantillon de plus que le carré du réseau, en pixels.
const MARGIN: u32 = 64;
/// Images d'évaluation par tranche de distance.
const JUDGED: usize = 400;

fn main() -> Outcome {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| arguments.iter().position(|a| a == name).and_then(|at| arguments.get(at + 1));
    let output = PathBuf::from(arguments.first().ok_or("Où écrire le modèle ?")?);
    let unfinished = output.with_extension("apprentissage");
    let name = output.file_stem().unwrap_or_default().to_string_lossy();
    let toy = Toy::open("assets/ka")?;

    let mut trainer = if unfinished.exists() {
        println!("Reprise de {}.", unfinished.display());
        Trainer::resume(&unfinished, Engine::Auto)?
    } else {
        let size = if value("--size").is_some_and(|size| size == "grand") { Size::Large } else { Size::Small };
        let steps = value("--steps").map_or(Ok(20_000), |steps| steps.parse())?;
        Trainer::new(Recipe { steps, ..Recipe::new(name, size) }, None, Engine::Auto)?
    };

    let recipe = trainer.recipe().clone();
    let first = trainer.next_step().unwrap_or(recipe.steps);
    let (sender, receiver) = sync_channel(4);
    let start = Instant::now();
    std::thread::scope(|scope| -> Outcome {
        // Ce fil dessine et prépare les lots pendant que la carte graphique apprend des précédents.
        scope.spawn(|| {
            let mut supply = Supply::new(&toy, recipe.side + MARGIN, first);
            for step in first..recipe.steps {
                if sender.send(recipe.prepare(step, &supply.batch(step, recipe.batch))).is_err() {
                    return;
                }
            }
        });
        for batch in receiver.iter().take((recipe.steps - first) as usize) {
            trainer.learn(batch);
            let step = trainer.next_step().unwrap_or(recipe.steps);
            if step.is_multiple_of(500) || step == recipe.steps {
                let pace = f64::from(step - first) / start.elapsed().as_secs_f64();
                println!("{step:6} : écart {:.3}, {pace:.1} lots par seconde", trainer.loss());
                trainer.save(&unfinished)?;
            }
        }
        Ok(())
    })?;

    for (title, setting) in [("en partie cachés", hidden as fn([f32; 2]) -> Setting), ("entiers", whole)] {
        println!("Personnages {title} :");
        print(trainer.evaluate(&examination(&toy, setting, recipe.side as usize)));
    }
    trainer.model().save(&output)?;
    remove(&unfinished)?;
    println!("Modèle écrit dans {}.", output.display());
    Ok(())
}

/// Les images dont on apprend : une fenêtre qui glisse sur une suite sans fin, toujours la même. Un apprentissage repris
/// retrouve donc exactement celles qu'il aurait eues.
struct Supply<'a> {
    toy: &'a Toy,
    side: u32,
    reserve: VecDeque<Arc<Sample>>,
}

impl<'a> Supply<'a> {
    fn new(toy: &'a Toy, side: u32, step: u32) -> Self {
        let mut supply = Self { toy, side, reserve: VecDeque::new() };
        supply.draw(step as usize * FRESH, RESERVE);
        supply
    }

    fn draw(&mut self, from: usize, count: usize) {
        let numbers = (from..from + count).into_par_iter();
        let drawn =
            numbers.map(|number| Arc::new(self.toy.sample(Setting::Anything, number as u64, self.side as usize)));
        self.reserve.extend(drawn.collect::<Vec<_>>());
    }

    fn batch(&mut self, step: u32, count: usize) -> Vec<Arc<Sample>> {
        let mut rng = Pcg32::new(u64::from(step), 1);
        let chosen = (0..count).map(|_| self.reserve[rng.random_range(0..RESERVE)].clone()).collect();
        self.reserve.drain(..FRESH);
        self.draw(step as usize * FRESH + RESERVE, FRESH);
        chosen
    }
}

fn whole([from, to]: [f32; 2]) -> Setting {
    Setting::Whole { from, to }
}

fn hidden([from, to]: [f32; 2]) -> Setting {
    Setting::Hidden { from, to }
}

/// Des images que l'apprentissage n'a jamais vues, autant pour chaque distance.
fn examination(toy: &Toy, setting: fn([f32; 2]) -> Setting, side: usize) -> Vec<Sample> {
    let numbers = (0..JUDGED * RANGES.len()).into_par_iter();
    numbers.map(|number| toy.sample(setting(RANGES[number % RANGES.len()]), u64::MAX - number as u64, side)).collect()
}

fn print(rows: &[EvaluationRow]) {
    println!("              trouvés  centre de la tête   réticule sur la tête    réticule sur le corps");
    for row in rows {
        println!(
            "  {:2.0} à {:2.0} m  {:6.1} %        {:5.2} px      vu {:5.1} %, à tort {:4.1} %  vu {:5.1} %, à tort {:4.1} %",
            row.from_metres,
            row.to_metres,
            100.0 * row.found,
            row.head_error,
            100.0 * row.head_recall,
            100.0 * row.head_false,
            100.0 * row.body_recall,
            100.0 * row.body_false
        );
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    if path.exists() { std::fs::remove_file(path) } else { Ok(()) }
}
