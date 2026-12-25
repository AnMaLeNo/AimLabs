//! Une planche des images de synthèse, chacune au-dessus de ce qu'elle montre : les corps en vert, les têtes en rouge.
//!
//! ```sh
//! cargo run --release -p aimlabs-detector --features train --example sheet -- planche.png
//! ```

mod toy;

use std::error::Error;

use image::{Rgb, RgbImage};
use rayon::prelude::*;
use toy::{Setting, Toy};

const SIDE: usize = 256;
const COLUMNS: usize = 8;
const ROWS: [Setting; 4] = [
    Setting::Anything,
    Setting::Anything,
    Setting::Whole { from: 3.0, to: 90.0 },
    Setting::Hidden { from: 3.0, to: 90.0 },
];

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let output = std::env::args().nth(1).ok_or("Où écrire la planche ?")?;
    let toy = Toy::open("assets/ka")?;
    let numbers = (0..ROWS.len() * COLUMNS).into_par_iter();
    let samples: Vec<_> = numbers.map(|number| toy.sample(ROWS[number / COLUMNS], number as u64, SIDE)).collect();
    let sheet = RgbImage::from_fn((COLUMNS * SIDE) as u32, (2 * ROWS.len() * SIDE) as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let sample = &samples[y / (2 * SIDE) * COLUMNS + x / SIDE];
        let (x, y, below) = (x % SIDE, y % SIDE, y / SIDE % 2 == 1);
        let at = 3 * (y * SIDE + x);
        let pixel = [sample.rgb()[at], sample.rgb()[at + 1], sample.rgb()[at + 2]];
        let mark = sample.mark(x, y);
        Rgb(match mark.person() {
            _ if !below => pixel,
            None => pixel.map(|channel| channel / 3),
            Some(person) if mark.is_head() => [255, 60 * (person % 4) as u8, 0],
            Some(person) => [40, 255 - 50 * (person % 4) as u8, 80 * (person % 4) as u8],
        })
    });
    sheet.save(output)?;
    Ok(())
}
