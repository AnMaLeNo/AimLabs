//! Ce que le détecteur voit sur une image : le carré du milieu, et par-dessus les corps, les têtes et leur contour.
//!
//! ```sh
//! cargo run --release -p aimlabs-detector --example look -- capture.png vu.png [--model petit] [--engine auto] [--side 384]
//! ```

use std::error::Error;

use aimlabs_detector::{Detector, Engine, Model, Seen, Span};
use image::{Rgb, RgbImage};

/// Chaque pixel de l'image en donne tant sur le dessin, dans chaque sens.
const ZOOM: u32 = 3;
const BODY: Rgb<u8> = Rgb([90, 220, 120]);
const HEAD: Rgb<u8> = Rgb([255, 90, 60]);
const RETICLE: Rgb<u8> = Rgb([255, 255, 255]);

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| arguments.iter().position(|a| a == name).and_then(|at| arguments.get(at + 1));
    let [input, output, ..] = &arguments[..] else { return Err("Quelle image, et où écrire le dessin ?".into()) };
    let picture = image::open(input)?.to_rgb8();

    let model = value("--model").map_or("petit", String::as_str);
    let model = if model.contains('.') { Model::open(model)? } else { Model::builtin(model)? };
    let engine: Engine = value("--engine").map_or(Ok(Engine::Auto), |name| name.parse())?;
    let mut detector = Detector::open(model, engine)?;

    let most = picture.width().min(picture.height()) / 32 * 32;
    let side = value("--side").map_or(Ok(detector.card().side), |side| side.parse())?.min(most);
    let (left, top) = ((picture.width() - side) / 2, (picture.height() - side) / 2);
    let square = image::imageops::crop_imm(&picture, left, top, side, side).to_image();
    let engine = detector.engine();
    let seen = detector.look(&square, side)?;

    println!("{engine}, carré de {side} : {} personne(s)", seen.people.len());
    for person in seen.people {
        let [x, y] = person.aim();
        let head =
            person.head.map(|head| format!("tête de {:.1} × {:.1}", 2.0 * head.half_width, 2.0 * head.half_height));
        println!(
            "  {:3.0} %, à viser en ({x:.1} ; {y:.1}), {}, corps de {:.1} × {:.1}",
            100.0 * person.confidence,
            head.as_deref().unwrap_or("tête cachée"),
            person.body.width,
            person.body.height
        );
    }
    let center = seen.center();
    println!("  sous le réticule : quelqu'un {:.0} %, une tête {:.0} %", 100.0 * center.person, 100.0 * center.head);
    draw(&square, &seen).save(output)?;
    Ok(())
}

fn draw(square: &RgbImage, seen: &Seen) -> RgbImage {
    let side = square.width();
    let mut drawing = image::imageops::resize(square, ZOOM * side, ZOOM * side, image::imageops::FilterType::Nearest);
    let mut dot = |x: f32, y: f32, color| {
        let (x, y) = ((x * ZOOM as f32) as i64, (y * ZOOM as f32) as i64);
        if (0..i64::from(ZOOM * side)).contains(&x) && (0..i64::from(ZOOM * side)).contains(&y) {
            drawing.put_pixel(x as u32, y as u32, color);
        }
    };
    let steps =
        |from: f32, to: f32| (0..=((to - from) * ZOOM as f32) as u32).map(move |step| from + step as f32 / ZOOM as f32);
    for person in seen.people {
        // Le contour, ligne par ligne, puis le rectangle et la tête.
        for y in steps(person.body.y, person.body.y + person.body.height) {
            if let Some(Span { left, right }) = seen.row(person, y) {
                dot(left, y, BODY);
                dot(right, y, BODY);
            }
        }
        if let Some(head) = person.head {
            for angle in (0..720).map(|step| step as f32 * std::f32::consts::TAU / 720.0) {
                dot(head.x + head.half_width * angle.cos(), head.y + head.half_height * angle.sin(), HEAD);
            }
            dot(head.x, head.y, HEAD);
        }
    }
    let middle = side as f32 / 2.0;
    for step in [-4.0, -3.0, -2.0, 2.0, 3.0, 4.0] {
        dot(middle + step, middle, RETICLE);
        dot(middle, middle + step, RETICLE);
    }
    drawing
}
