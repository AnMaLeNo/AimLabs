//! Ce que les programmes de mesure ont en commun : des captures du jeu, une cadence, des centiles.
#![allow(dead_code, reason = "chaque programme n'en prend qu'une partie")]

use std::io::Cursor;
use std::time::{Duration, Instant};

/// Des captures du jeu : le carré de 384 pixels au milieu d'un écran de 1080 lignes, à trois distances de la cible, dont
/// une avec l'arme à l'écran.
const SHOTS: [&[u8]; 3] =
    [include_bytes!("../images/5m.png"), include_bytes!("../images/20m.png"), include_bytes!("../images/10m-arme.png")];
pub const SHOT_SIDE: usize = 384;

/// Le milieu de chaque capture, en RVB.
pub fn shots(side: usize) -> Vec<Vec<u8>> {
    let edge = (SHOT_SIDE - side) / 2;
    SHOTS
        .map(|png| {
            let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut pixels).unwrap();
            let rows = pixels.as_chunks::<{ 3 * SHOT_SIDE }>().0.iter().skip(edge).take(side);
            rows.flat_map(|row| &row[3 * edge..][..3 * side]).copied().collect()
        })
        .to_vec()
}

/// La valeur d'une option de la ligne de commande.
pub fn option<T: std::str::FromStr>(name: &str, default: T) -> T {
    let mut arguments = std::env::args().skip_while(|argument| argument != name).skip(1);
    arguments.next().and_then(|value| value.parse().ok()).unwrap_or(default)
}

/// Dort jusqu'à cet instant, puis finit en attente active : c'est le pont qu'on mesure, pas le réveil du jeu simulé.
pub fn sleep_until(instant: Instant) {
    while let Some(left) = instant.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
        if left > Duration::from_micros(300) {
            std::thread::sleep(left - Duration::from_micros(200));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// La valeur que cette part des mesures ne dépasse pas.
pub fn quantile(values: &[f64], share: f64) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    let index = ((values.len() as f64 * share) as usize).min(values.len().saturating_sub(1));
    values.get(index).copied().unwrap_or(f64::NAN)
}
