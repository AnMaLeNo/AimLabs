//! Combien d'images d'entraînement le studio donne par seconde.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example bench_studio -- [côté] [images]
//! ```

use std::time::Instant;

use aimlabs_assets::Catalog;
use aimlabs_core::sim::Wall;
use aimlabs_scene::{Figure, Look, Pose, Studio, StudioScene};
use glam::{Vec2, Vec3};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

fn main() {
    let mut arguments = std::env::args().skip(1).map(|text| text.parse().expect("un nombre"));
    let (side, count) = (arguments.next().unwrap_or(256), arguments.next().unwrap_or(8192));
    let catalog = Catalog::open(ASSETS).expect("le catalogue du dépôt");
    let agents: Vec<String> = catalog.agents.keys().cloned().collect();
    let start = Instant::now();
    let mut studio = Studio::open(catalog, side).expect("un studio");

    // Un à trois personnages entre 3 et 40 m, un mur une fois sur deux.
    let scene = |index: usize, idle: bool| {
        let spread = |step: f32| (index as f32 * step).fract();
        let figures = (0..=index % 3).map(|rank| Figure {
            agent: agents[(index * 7 + rank * 11) % agents.len()].clone(),
            position: Vec3::new(spread(0.618) * 4.0 - 2.0 + rank as f32, 0.0, -3.0 - 37.0 * spread(0.377)),
            yaw: spread(0.271) * std::f32::consts::TAU,
            shown: true,
            pose: if idle { Pose::Idle } else { Pose::Neutral },
            tilt: 0.0,
            sink: 0.0,
            since_hit: None,
        });
        let wall = Wall { center: Vec3::new(1.0, 1.3, -3.0 - 20.0 * spread(0.5)), size: Vec3::new(3.0, 2.6, 0.3) };
        StudioScene {
            now: spread(0.733).into(),
            eye: Vec3::new(0.0, 1.65, 0.0),
            yaw: 0.0,
            pitch: -0.05,
            focal: 700.0,
            center: Vec2::ZERO,
            figures: figures.collect(),
            walls: vec![wall; index % 2],
            hands: None,
            strikes: 0,
            look: Look::default(),
        }
    };
    let all: Vec<StudioScene> = (0..256).map(|index| scene(index, false)).collect();
    studio.render(&all).expect("des images");
    println!("ouverture et {} personnages : {:.2?}", agents.len(), start.elapsed());

    for (name, idle) in [("pose neutre", false), ("en mouvement", true)] {
        let scenes: Vec<StudioScene> = (0..512).map(|index| scene(index, idle)).collect();
        studio.render(&scenes).expect("des images");
        let start = Instant::now();
        let mut done = 0;
        while done < count as usize {
            done += studio.render(&scenes).expect("des images").len();
        }
        println!("{side}², {name} : {:.0} images/s", done as f64 / start.elapsed().as_secs_f64());
    }
}
