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
use glam::Vec3;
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
    let wall = Wall { center: Vec3::new(0.0, 2.6, -11.0), size: Vec3::new(3.0, 2.2, 0.3) };
    let scenes = [
        ("pres", vec![person("jett", 0.1, 5.0, 0.4)], vec![]),
        ("loin", vec![person("sage", -0.2, 58.0, -0.3)], vec![]),
        ("cache", vec![person("brimstone", 0.2, 12.0, 0.2)], vec![wall]),
        ("deux", vec![person("reyna", 0.0, 9.0, 0.1), person("cypher", 0.45, 10.0, -0.2)], vec![]),
    ];
    let eye = Vec3::new(0.0, 1.65, 0.0);
    let mut studio = Studio::open(Catalog::open(ASSETS)?, SIDE)?;
    for (name, figures, walls) in scenes {
        // Le réticule à hauteur de poitrine, un peu à côté.
        let (yaw, pitch) = angles_of(figures[0].position + Vec3::new(0.15, 1.4, 0.0) - eye);
        let (now, focal, look) = (0.0, focal(1440), Look::default());
        let scene = StudioScene { now, eye, yaw, pitch, focal, figures, walls, hands: None, look };
        let image = studio.render(std::slice::from_ref(&scene))?.remove(0);
        for (number, figure) in scene.figures.iter().enumerate() {
            let pixels: Vec<usize> =
                (0..image.zones.len()).filter(|pixel| image.at(*pixel) == Some((Zone::Head, number))).collect();
            let middle = |axis: &dyn Fn(usize) -> usize| {
                pixels.iter().map(|pixel| axis(*pixel) as f32 + 0.5).sum::<f32>() / pixels.len() as f32
            };
            let (x, y) = (middle(&|pixel| pixel % SIDE as usize), middle(&|pixel| pixel / SIDE as usize));
            println!("{name}, {} : tête en [{x:.1}, {y:.1}], {} pixels", figure.agent, pixels.len());
        }
        let picture = RgbImage::from_raw(SIDE, SIDE, image.rgb).ok_or("une image d'une autre taille")?;
        picture.save(format!("{PICTURES}/{name}.png"))?;
    }
    Ok(())
}
