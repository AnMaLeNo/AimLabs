//! Une planche des personnages, de face, de côté et de dos, chaque triangle peint selon sa zone : la tête en rouge, les
//! bras en bleu, le corps en gris. C'est à l'œil qu'on voit une cape prise pour une tête, ou un bras oublié.
//!
//! ```sh
//! cargo run --release -p aimlabs-assets --example zones -- assets/ka planche.png [jett sage …]
//! ```

use std::error::Error;

use aimlabs_assets::{AgentShape, Catalog};
use aimlabs_core::hit::Zone;
use font8x8::legacy::BASIC_LEGACY;
use glam::{Vec2, Vec3};
use image::{Rgb, RgbImage};

/// Hauteur montrée, un peu plus que le plus grand personnage, en mètres.
const TALL: f32 = 2.35;
const WIDE: f32 = 1.5;
const BACKGROUND: Rgb<u8> = Rgb([24, 26, 30]);
const LABEL_HEIGHT: u32 = 24;

/// D'où on regarde : la droite de l'image, puis la direction qui va vers l'œil.
const VIEWS: [(Vec3, Vec3); 3] = [(Vec3::X, Vec3::Z), (Vec3::NEG_Z, Vec3::X), (Vec3::NEG_X, Vec3::NEG_Z)];

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let catalog = Catalog::open(arguments.next().ok_or("Où sont les modèles ? (par exemple assets/ka)")?)?;
    let output = arguments.next().ok_or("Dans quel fichier écrire la planche ?")?;
    let chosen: Vec<String> = arguments.collect();
    let agents: Vec<&String> = catalog.agents.keys().filter(|id| chosen.is_empty() || chosen.contains(id)).collect();

    let columns = if agents.len() > 4 { 5 } else { agents.len().max(1) as u32 };
    let scale = if agents.len() > 4 { 160.0 } else { 420.0 };
    let view = [(WIDE * scale) as u32, (TALL * scale) as u32];
    let cell = [view[0] * VIEWS.len() as u32, view[1] + LABEL_HEIGHT];
    let rows = (agents.len() as u32).div_ceil(columns);
    let mut sheet = RgbImage::from_pixel(cell[0] * columns, cell[1] * rows, BACKGROUND);

    for (index, id) in agents.into_iter().enumerate() {
        let shape = catalog.shape(id)?;
        let corner = [index as u32 % columns * cell[0], index as u32 / columns * cell[1]];
        write_label(&mut sheet, [corner[0] + 8, corner[1] + 8], id);
        for (number, &(right, toward)) in VIEWS.iter().enumerate() {
            let picture = draw(&shape, right, toward, view, scale);
            let x = corner[0] + number as u32 * view[0];
            image::imageops::replace(&mut sheet, &picture, x.into(), (corner[1] + LABEL_HEIGHT).into());
        }
    }
    sheet.save(output)?;
    Ok(())
}

fn draw(shape: &AgentShape, right: Vec3, toward: Vec3, [width, height]: [u32; 2], scale: f32) -> RgbImage {
    let mut picture = RgbImage::from_pixel(width, height, BACKGROUND);
    let mut depths = vec![f32::NEG_INFINITY; (width * height) as usize];
    let ground = height as f32 - 0.08 * scale;
    let project = |point: Vec3| Vec2::new(width as f32 / 2.0 + point.dot(right) * scale, ground - point.y * scale);
    for (triangle, zone) in shape.triangles.iter().zip(&shape.zones) {
        let corners = triangle.map(|index| shape.positions[index as usize]);
        let [a, b, c] = corners.map(project);
        let area = (b - a).perp_dot(c - a);
        if area == 0.0 {
            continue;
        }
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
        let light = 0.35 + 0.65 * normal.dot((toward + Vec3::Y * 0.5).normalize()).abs();
        let color = Rgb(paint(*zone).map(|channel| (channel * light * 255.0) as u8));
        let (low, high) = (a.min(b).min(c).max(Vec2::ZERO), a.max(b).max(c));
        for y in low.y as u32..=(high.y as u32).min(height - 1) {
            for x in low.x as u32..=(high.x as u32).min(width - 1) {
                let point = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let weights = [(c - b).perp_dot(point - b), (a - c).perp_dot(point - c), (b - a).perp_dot(point - a)];
                let weights = weights.map(|weight| weight / area);
                if weights.iter().any(|&weight| weight < 0.0) {
                    continue;
                }
                let depth: f32 = weights.iter().zip(corners).map(|(weight, corner)| weight * corner.dot(toward)).sum();
                let nearest = &mut depths[(y * width + x) as usize];
                if depth > *nearest {
                    *nearest = depth;
                    picture.put_pixel(x, y, color);
                }
            }
        }
    }
    picture
}

fn paint(zone: Zone) -> [f32; 3] {
    match zone {
        Zone::Head => [1.0, 0.32, 0.25],
        Zone::Arm => [0.35, 0.65, 1.0],
        Zone::Body => [0.78, 0.76, 0.72],
    }
}

fn write_label(sheet: &mut RgbImage, [left, top]: [u32; 2], text: &str) {
    for (index, character) in text.bytes().enumerate() {
        for (y, row) in BASIC_LEGACY[usize::from(character) % BASIC_LEGACY.len()].iter().enumerate() {
            for x in (0..8).filter(|x| row >> x & 1 == 1) {
                sheet.put_pixel(left + index as u32 * 8 + x, top + y as u32, Rgb([235, 235, 235]));
            }
        }
    }
}
