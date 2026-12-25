//! Les variations d'une image : ce qui change d'une partie à l'autre sans changer ce qu'on y voit.
//!
//! Le modèle ne sert qu'à ce jeu : rien ici ne cherche à le faire marcher ailleurs.

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

use super::sample::Sample;
use super::view::View;

/// Un carré pris au hasard dans un échantillon.
pub(super) fn draw_view<'a>(sample: &'a Sample, side: usize, rng: &mut Pcg32) -> View<'a> {
    let slack = sample.side - side;
    View {
        sample,
        left: rng.random_range(0..=slack),
        top: rng.random_range(0..=slack),
        side,
        mirrored: rng.random_bool(0.5),
    }
}

/// Ce que l'écran et le réseau font à une image.
#[derive(Debug, Clone)]
pub(super) struct Look {
    contrast: f32,
    /// Ajouté à chaque couleur, sur 255.
    brightness: f32,
    /// La part de chaque voisin dans un pixel.
    blur: f32,
    /// L'écart type du bruit, sur 255.
    noise: f32,
    /// La qualité du JPEG, et s'il garde toute la couleur.
    jpeg: Option<(u8, bool)>,
    grain: u64,
}

/// Écrit dans `image` les pixels de ce carré.
pub(super) fn cut(view: View, image: &mut [u8]) {
    let View { sample, left, top, side, mirrored } = view;
    for (y, row) in image.chunks_exact_mut(3 * side).enumerate() {
        let start = 3 * ((top + y) * sample.side + left);
        let source = &sample.rgb[start..start + 3 * side];
        if mirrored {
            let pixels = row.as_chunks_mut::<3>().0.iter_mut();
            pixels.zip(source.as_chunks::<3>().0.iter().rev()).for_each(|(to, from)| *to = *from);
        } else {
            row.copy_from_slice(source);
        }
    }
}

impl Look {
    pub fn draw(rng: &mut Pcg32) -> Self {
        let mut sometimes = |chance: f64, from: f32, to: f32| {
            let drawn = rng.random_range(from..to);
            if rng.random_bool(chance) { drawn } else { 0.0 }
        };
        Self {
            contrast: 1.0 + sometimes(0.7, -0.2, 0.2),
            brightness: sometimes(0.7, -25.0, 25.0),
            blur: sometimes(0.25, 0.0, 0.15),
            noise: sometimes(0.4, 0.0, 5.0),
            jpeg: rng.random_bool(0.3).then(|| (rng.random_range(50..=95), rng.random_bool(0.5))),
            grain: rng.random(),
        }
    }

    pub fn apply(&self, image: &mut [u8], side: usize) {
        // Le contraste s'écarte du gris moyen.
        let shade = |value: u8| (f32::from(value) - 128.0) * self.contrast + 128.0 + self.brightness;
        let shades: [f32; 256] = std::array::from_fn(|value| shade(value as u8));
        let mut colors: Vec<f32> = image.iter().map(|value| shades[usize::from(*value)]).collect();
        if self.blur > 0.0 {
            colors = blurred(&colors, side, self.blur);
        }
        if self.noise > 0.0 {
            let mut rng = Pcg32::seed_from_u64(self.grain);
            // La somme de deux tirages uniformes ressemble assez à une gaussienne ; son écart type est 1 / √6.
            let reach = self.noise * 6.0_f32.sqrt();
            colors.iter_mut().for_each(|color| {
                let drawn: u32 = rng.random();
                let sum = (drawn & 0xFFFF) as f32 + (drawn >> 16) as f32;
                *color += reach * (sum / 65536.0 - 1.0);
            });
        }
        image.iter_mut().zip(&colors).for_each(|(to, color)| *to = (color + 0.5) as u8);
        if let Some((quality, full_color)) = self.jpeg {
            compress(image, side, quality, full_color);
        }
    }
}

/// Chaque pixel reçoit la part `share` de chacun de ses quatre voisins.
fn blurred(colors: &[f32], side: usize, share: f32) -> Vec<f32> {
    let row = 3 * side;
    let mut mixed = colors.to_vec();
    for y in 1..side - 1 {
        for index in y * row + 3..(y + 1) * row - 3 {
            let around = colors[index - 3] + colors[index + 3] + colors[index - row] + colors[index + row];
            mixed[index] = colors[index] + share * (around - 4.0 * colors[index]);
        }
    }
    mixed
}

/// Fait passer l'image par un JPEG, comme quand elle traverse le réseau.
fn compress(image: &mut [u8], side: usize, quality: u8, full_color: bool) {
    let mut file = Vec::with_capacity(image.len() / 4);
    let mut encoder = Encoder::new(&mut file, quality);
    encoder.set_sampling_factor(if full_color { SamplingFactor::R_4_4_4 } else { SamplingFactor::R_4_2_0 });
    encoder
        .encode(image, side as u16, side as u16, ColorType::Rgb)
        .expect("un carré de moins de 65 536 pixels s'encode");
    let decoded = JpegDecoder::new(ZCursor::new(file)).decode().expect("on relit ce qu'on vient d'écrire");
    image.copy_from_slice(&decoded);
}
