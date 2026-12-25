//! Redessine les images des tests du détecteur, et dit où sont les têtes. À relancer quand l'aspect du jeu change.
//!
//! ```sh
//! cargo run --release -p aimlabs-training --example pictures
//! ```

use std::error::Error;

use aimlabs_assets::Catalog;
use aimlabs_core::hit::Zone;
use aimlabs_core::sim::Wall;
use aimlabs_core::view::{angles_of, focal};
use aimlabs_scene::{Figure, Look, Pose, Studio, StudioScene};
use glam::{Vec2, Vec3};
use image::RgbImage;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");
const PICTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../detector/tests/images");
const SIDE: u32 = 384;

fn main() -> Result<(), Box<dyn Error>> {
    let person = |agent: &str, x: f32, distance: f32, yaw: f32| Figure {
        agent: agent.into(),
        position: Vec3::new(x, 0.0, -distance),
        yaw,
        shown: true,
        pose: Pose::Neutral,
        tilt: 0.0,
        sink: 0.0,
        since_hit: None,
    };
    // Un mur de l'arène, dont ne dépasse qu'un bras.
    let wall = Wall { center: Vec3::new(-0.6, 1.3, -11.0), size: Vec3::new(3.0, 2.6, 0.3) };
    let scenes = [
        ("pres", vec![person("jett", 0.1, 5.0, 0.4)], vec![]),
        ("loin", vec![person("sage", -0.2, 58.0, -0.3)], vec![]),
        ("cache", vec![person("brimstone", 0.65, 12.0, 0.2)], vec![wall]),
        ("deux", vec![person("reyna", 0.0, 9.0, 0.1), person("cypher", 0.45, 10.0, -0.2)], vec![]),
    ];
    let eye = Vec3::new(0.0, 1.65, 0.0);
    let mut studio = Studio::open(Catalog::open(ASSETS)?, SIDE)?;
    for (name, figures, walls) in scenes {
        // Le réticule à hauteur de poitrine, un peu à côté.
        let (yaw, pitch) = angles_of(figures[0].position + Vec3::new(0.15, 1.4, 0.0) - eye);
        let (now, focal, center, look) = (0.0, focal(1440), Vec2::ZERO, Look::default());
        let scene = StudioScene { now, eye, yaw, pitch, focal, center, figures, walls, hands: None, strikes: 0, look };
        let image = studio.render(std::slice::from_ref(&scene))?.remove(0);
        for (number, figure) in scene.figures.iter().enumerate() {
            let pixels = (0..image.zones.len()).filter(|pixel| image.at(*pixel) == Some((Zone::Head, number)));
            let places: Vec<[f32; 2]> =
                pixels.map(|pixel| [pixel % SIDE as usize, pixel / SIDE as usize].map(|at| at as f32 + 0.5)).collect();
            if places.is_empty() {
                println!("{name}, {} : la tête est cachée", figure.agent);
                continue;
            }
            let [x, y] = [0, 1].map(|axis| places.iter().map(|place| place[axis]).sum::<f32>() / places.len() as f32);
            println!("{name}, {} : une tête de {} pixels, en [{x:.1}, {y:.1}]", figure.agent, places.len());
        }
        let picture = RgbImage::from_raw(SIDE, SIDE, image.rgb).ok_or("une image d'une autre taille")?;
        picture.save(format!("{PICTURES}/{name}.png"))?;
    }
    Ok(())
}
