//! Ce que coûte un pas de la simulation : `cargo run --release -p aimlabs-core --example step_cost`.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::time::Instant;

use aimlabs_core::bench::{BenchConfig, BenchPlayer, SituationsConfig};
use aimlabs_core::bot::ImageGeometry;
use aimlabs_core::control::GameCommand;
use aimlabs_core::hit::Zone;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{ArenaSettings, Settings, Stage};
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{Held, Pressed, Sim, Step};
use glam::{Vec2, Vec3};

const SECONDS: f64 = 30.0;

fn main() {
    let started = Instant::now();
    let dense = Arc::new(dense_body());
    println!(
        "forme de {} triangles, préparée en {:.1} ms",
        5 * 2 * SIDES * SLICES,
        started.elapsed().as_secs_f64() * 1e3
    );

    println!("\n{:<44}{:>10}{:>10}{:>10}   (microsecondes par pas)", "", "240 pas/s", "1000", "4000");
    for (shape, name) in [(Arc::new(Shape::mannequin()), "mannequin"), (dense, "30 000 triangles")] {
        let roster = || {
            let agents = (0..29).map(|number| (format!("agent-{number}"), shape.clone())).collect();
            Roster { agents, ..Roster::default() }
        };
        for (stage, what) in
            [(Stage::Range, "stand"), (Stage::Arena, "arène"), (Stage::Showcase, "vitrine (29 personnages)")]
        {
            let arena = ArenaSettings { target: "agent-0".into(), seed: Some(1), ..ArenaSettings::default() };
            let mut settings = Settings { stage, arena, ..Settings::default() };
            settings.range.target = "agent-0".into();
            let costs = [240.0, 1000.0, 4000.0].map(|rate| cost(Sim::new(roster(), settings.clone()), rate));
            show(&format!("{name}, {what}"), costs);
        }
        let costs = [240.0, 1000.0, 4000.0].map(|rate| {
            let mut sim = Sim::new(roster(), Settings::default());
            let config = SituationsConfig { target: "agent-0".into(), ..SituationsConfig::default() };
            let bench = BenchConfig::Situations(config);
            sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Oracle }).expect("une épreuve jouable");
            cost(sim, rate)
        });
        show(&format!("{name}, épreuve des situations"), costs);

        let sim = Sim::new(roster(), Settings::default());
        let image = ImageGeometry { width: 384, height: 384, focal: 703.7 };
        let started = Instant::now();
        (0..10_000).for_each(|_| drop(std::hint::black_box(sim.truth(image))));
        println!(
            "{:<44}{:>10.2}",
            format!("{name}, vérité sur une image"),
            started.elapsed().as_secs_f64() * 1e6 / 1e4
        );
    }
}

fn show(name: &str, costs: [f64; 3]) {
    println!("{name:<44}{:>10.2}{:>10.2}{:>10.2}", costs[0], costs[1], costs[2]);
}

/// Microsecondes par pas, la souris bougeant sans arrêt autour de la cible.
fn cost(mut sim: Sim, rate: f64) -> f64 {
    sim.set_playing(true);
    let steps = (SECONDS * rate) as u32;
    let started = Instant::now();
    for number in 0..steps {
        let now = f64::from(number) / rate;
        let mouse = Vec2::new((now * 3.0).cos() as f32, (now * 2.0).cos() as f32) * 600.0 / rate as f32;
        let held = Held { fire: true, ..Held::default() };
        let pressed = Pressed { fire: number % 100 == 0, ..Pressed::default() };
        std::hint::black_box(sim.step(Step { now, mouse, held, pressed, commands: &[] }));
    }
    started.elapsed().as_secs_f64() * 1e6 / f64::from(steps)
}

const SIDES: usize = 60;
const SLICES: usize = 50;

/// Une tête, un torse, deux bras et deux jambes d'une seule pièce, aussi finement découpés que les personnages du jeu.
fn dense_body() -> Shape {
    let (mut positions, mut triangles, mut zones) = (Vec::new(), Vec::new(), Vec::new());
    for (center, radii, zone) in [
        (Vec3::new(0.0, 1.98, 0.0), Vec3::new(0.1, 0.15, 0.11), Zone::Head),
        (Vec3::new(0.0, 1.45, 0.0), Vec3::new(0.18, 0.42, 0.13), Zone::Body),
        (Vec3::new(-0.35, 1.4, 0.0), Vec3::new(0.08, 0.35, 0.08), Zone::Arm),
        (Vec3::new(0.35, 1.4, 0.0), Vec3::new(0.08, 0.35, 0.08), Zone::Arm),
        (Vec3::new(0.0, 0.55, 0.0), Vec3::new(0.2, 0.55, 0.12), Zone::Body),
    ] {
        let first = positions.len() as u32;
        for slice in 0..=SLICES {
            let (sin, cos) = (slice as f32 / SLICES as f32 * PI).sin_cos();
            positions.extend((0..SIDES).map(|side| {
                let (across, deep) = (side as f32 / SIDES as f32 * TAU).sin_cos();
                center + radii * Vec3::new(sin * across, -cos, sin * deep)
            }));
        }
        for slice in 0..SLICES as u32 {
            for side in 0..SIDES as u32 {
                let next = (side + 1) % SIDES as u32;
                let [low, high] = [slice, slice + 1].map(|slice| first + slice * SIDES as u32);
                triangles.extend([[low + side, low + next, high + side], [low + next, high + next, high + side]]);
                zones.extend([zone; 2]);
            }
        }
    }
    Shape::new(&positions, &triangles, &zones)
}
