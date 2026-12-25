//! Une planche des images de synthèse.
mod toy;

use std::error::Error;
use std::time::Instant;

use image::{Rgb, RgbImage};
use rayon::prelude::*;
use toy::{Setting, Toy};

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut arguments = std::env::args().skip(1);
    let output = arguments.next().ok_or("où écrire la planche ?")?;
    if output == "--export" {
        return export(&arguments.next().ok_or("dans quel dossier ?")?);
    }
    let side: usize = arguments.next().map_or(Ok(256), |side| side.parse())?;
    let start = Instant::now();
    let toy = Toy::open("assets/ka")?;
    eprintln!("personnages lus en {:.1} s", start.elapsed().as_secs_f32());
    let settings = [
        Setting::Anything,
        Setting::Anything,
        Setting::Whole { from: 3.0, to: 90.0 },
        Setting::Hidden { from: 3.0, to: 90.0 },
    ];
    let columns = 8;
    let mut sheet = RgbImage::new((columns * side) as u32, (2 * settings.len() * side) as u32);
    let start = Instant::now();
    let samples: Vec<_> = (0..settings.len() * columns)
        .into_par_iter()
        .map(|index| toy.sample(settings[index / columns], index as u64, side))
        .collect();
    eprintln!("{} images en {:.3} s", samples.len(), start.elapsed().as_secs_f32());
    for side in [256, 288] {
        let start = Instant::now();
        let bytes: usize = (0..100).map(|index| toy.sample(Setting::Anything, 1000 + index, side).rgb().len()).sum();
        eprintln!("un seul fil, {side} px : {:.2} ms par image ({bytes})", start.elapsed().as_secs_f32() * 10.0);
    }
    for (index, sample) in samples.iter().enumerate() {
        let (left, top) = (index % columns * side, 2 * (index / columns) * side);
        for y in 0..side {
            for x in 0..side {
                let at = 3 * (y * side + x);
                let pixel = [sample.rgb()[at], sample.rgb()[at + 1], sample.rgb()[at + 2]];
                sheet.put_pixel((left + x) as u32, (top + y) as u32, Rgb(pixel));
                let mark = sample.mark(x, y);
                let shade = match mark.person() {
                    None => [pixel[0] / 3, pixel[1] / 3, pixel[2] / 3],
                    Some(person) if mark.is_head() => [255, 60 * (person % 4) as u8, 0],
                    Some(person) => [40, 255 - 50 * (person % 4) as u8, 80 * (person % 4) as u8],
                };
                sheet.put_pixel((left + x) as u32, (top + side + y) as u32, Rgb(shade));
            }
        }
    }
    sheet.save(output)?;
    Ok(())
}

/// Les images d'essai du crate : quelqu'un de près, deux personnes, quelqu'un de loin, quelqu'un derrière un muret.
fn export(folder: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
    let toy = Toy::open("assets/ka")?;
    std::fs::create_dir_all(folder)?;
    let side = 384;
    for (name, setting, number) in [
        ("pres", Setting::Whole { from: 6.0, to: 7.0 }, 3),
        ("loin", Setting::Whole { from: 55.0, to: 60.0 }, 4),
        ("cache", Setting::Hidden { from: 12.0, to: 13.0 }, 5),
        ("deux", Setting::Anything, 6),
    ] {
        let sample = toy.sample(setting, number, side);
        image::save_buffer(
            format!("{folder}/{name}.png"),
            sample.rgb(),
            side as u32,
            side as u32,
            image::ColorType::Rgb8,
        )?;
    }
    Ok(())
}
