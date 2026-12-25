//! Ce dont le détecteur apprend : une planche de leçons, chaque image au-dessus de ce qu'elle montre, et le temps qu'il
//! faut pour en faire.
//!
//! ```sh
//! cargo run --release -p aimlabs-training --example lessons -- planche.png [première leçon] [exam]
//! ```

use std::error::Error;
use std::time::Instant;

use aimlabs_detector::train::{Mark, Sample};
use aimlabs_training::{LINES, Place, Workshop};
use image::{Rgb, RgbImage};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");
const SIDE: u32 = 256;
const COLUMNS: u32 = 8;
const ROWS: u32 = 5;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let output = arguments.next().ok_or("Où écrire la planche ?")?;
    let first: u64 = arguments.next().map_or(Ok(0), |number| number.parse())?;
    let mut workshop = Workshop::open(ASSETS, SIDE)?;
    let count = COLUMNS * ROWS;
    let samples = if arguments.next().is_some() {
        let mut samples = workshop.exam(Place::Range, LINES, count as usize / 10)?;
        samples.extend(workshop.exam(Place::Arena, LINES, count as usize / 10)?);
        samples
    } else {
        workshop.lessons(first..first + u64::from(count))?
    };

    let mut sheet = RgbImage::new(COLUMNS * SIDE, 2 * ROWS * SIDE);
    for (index, sample) in (0..).zip(&samples) {
        let (left, top) = (index % COLUMNS * SIDE, 2 * (index / COLUMNS) * SIDE);
        draw(sample, |x, y, picture, truth| {
            sheet.put_pixel(left + x, top + y, picture);
            sheet.put_pixel(left + x, top + SIDE + y, truth);
        });
    }
    sheet.save(output)?;

    // Les premières attendent que chaque personnage et chaque arme se chargent.
    let mut lots = (0..).map(|lot| 1000 + 64 * lot..1064 + 64 * lot);
    for lot in lots.by_ref().take(20) {
        workshop.lessons(lot)?;
    }
    let (start, count) = (Instant::now(), 100);
    for lot in lots.take(count) {
        workshop.lessons(lot)?;
    }
    println!("{:.0} leçons par seconde", (64 * count) as f32 / start.elapsed().as_secs_f32());
    Ok(())
}

/// Chaque pixel de l'image, et la couleur de ce qu'il montre : une tête en rouge, un corps en vert, les mains du joueur en
/// bleu, le décor assombri.
fn draw(sample: &Sample, mut put: impl FnMut(u32, u32, Rgb<u8>, Rgb<u8>)) {
    for (index, pixel) in (0..).zip(sample.rgb().as_chunks::<3>().0) {
        let (x, y) = (index % SIDE, index / SIDE);
        let mark = sample.mark(x as usize, y as usize);
        let truth = match mark.person() {
            None if mark == Mark::HANDS => [40, 90, 220],
            None => pixel.map(|channel| channel / 3),
            Some(person) if mark.is_head() => [255, 60 * (person % 4) as u8, 0],
            Some(person) => [40, 255 - 50 * (person % 4) as u8, 80 * (person % 4) as u8],
        };
        put(x, y, Rgb(*pixel), Rgb(truth));
    }
}
