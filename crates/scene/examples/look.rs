//! Une image de la scène, pour la regarder.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example look -- image.png [largeur hauteur]
//! ```

#[path = "support/mod.rs"]
mod support;

use aimlabs_core::sim::Wall;
use aimlabs_scene::{Figure, Picture, Pose};
use bevy::math::UVec2;
use glam::Vec3;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let side = |index: usize, default| arguments.get(index).and_then(|side| side.parse().ok()).unwrap_or(default);
    let mut camera = support::Camera::new(Default::default(), UVec2::new(side(1, 1280), side(2, 720)));
    let figure = |x: f32, z: f32, since_hit| Figure {
        agent: "jett".into(),
        position: Vec3::new(x, 0.0, z),
        yaw: 0.0,
        shown: true,
        pose: Pose::Neutral,
        tilt: 0.0,
        sink: 0.0,
        since_hit,
    };
    let picture = Picture {
        walls: vec![Wall { center: Vec3::new(3.0, 1.3, -8.0), size: Vec3::new(3.0, 2.6, 0.3) }],
        figures: vec![figure(0.0, -4.0, None), figure(-2.0, -10.0, Some(0.05)), figure(1.0, -30.0, None)],
        ..Picture::default()
    };
    let image = camera.shoot(&picture);
    image.save(arguments.first().map_or("image.png", String::as_str)).expect("un fichier où écrire");
}
