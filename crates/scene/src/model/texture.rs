//! Les textures d'une matière : lues, ramenées à une taille utile, rangées à quatre octets par pixel, avec leurs versions
//! réduites. Ni Bevy ni wgpu ne fabriquent ces dernières, et sans elles tout scintille de loin.

use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::LazyLock;

use aimlabs_assets::Error;
use image_webp::{DecodingError, UpsamplingMethod, WebPDecoder};

/// Un pixel en cours de travail, de 0 à [`FULL`]. Une couleur y est en lumière linéaire : elle se moyenne sans s'assombrir.
type Pixel = [u16; 4];
const FULL: u16 = u16::MAX;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

/// Une texture et ses versions réduites, de la plus grande à la plus petite, en RVBA de 8 bits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Texture {
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
    pub levels: Vec<Vec<u8>>,
}

impl Picture {
    /// Lit un fichier WebP et le réduit de moitié tant qu'un côté dépasse `limit`. `srgb` : ce sont des couleurs.
    pub fn open(path: &Path, srgb: bool, limit: usize) -> Result<Self, Error> {
        let bytes = fs::read(path).map_err(|source| Error::Io { path: path.into(), source })?;
        let bad = |error: DecodingError| Error::BadModel { path: path.into(), reason: error.to_string() };
        let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(bad)?;
        let (width, height) = decoder.dimensions();
        let (width, height) = (width as usize, height as usize);
        let channels = if decoder.has_alpha() { 4 } else { 3 };
        // Le fichier ne garde qu'une teinte pour quatre pixels : inutile de les lisser pour les fondre aussitôt en un seul.
        let shrinks = width.max(height) > limit;
        decoder.set_lossy_upsampling(if shrinks { UpsamplingMethod::Simple } else { UpsamplingMethod::Bilinear });
        let mut image = vec![0; width * height * channels];
        decoder.read_image(&mut image).map_err(bad)?;

        let light = |value: u8| if srgb { TO_LIGHT[usize::from(value)] } else { u16::from(value) * 257 };
        let opacity = |pixel: &[u8]| pixel.get(3).map_or(FULL, |&opacity| u16::from(opacity) * 257);
        let pixel = |index: usize| {
            let p = &image[index * channels..(index + 1) * channels];
            [light(p[0]), light(p[1]), light(p[2]), opacity(p)]
        };
        let mut picture = if shrinks {
            Self::reduced(width, height, pixel)
        } else {
            Self { width, height, pixels: (0..width * height).map(pixel).collect() }
        };
        while picture.width.max(picture.height) > limit {
            picture = picture.halved();
        }
        Ok(picture)
    }

    /// Une image d'un seul pixel.
    pub fn plain(pixel: Pixel) -> Self {
        Self { width: 1, height: 1, pixels: vec![pixel] }
    }

    fn halved(&self) -> Self {
        Self::reduced(self.width, self.height, |index| self.pixels[index])
    }

    /// La moitié d'une image de `width` × `height`, dont `at` donne les pixels.
    fn reduced(width: usize, height: usize, at: impl Fn(usize) -> Pixel) -> Self {
        let (step, row) = (width.min(2), height.min(2) * width);
        let (right, below) = (step - 1, row - width);
        let mut pixels = Vec::with_capacity(width / step * (height * width / row));
        for corner in (0..height * width).step_by(row).take(height * width / row) {
            for corner in (corner..corner + width).step_by(step).take(width / step) {
                let four = [corner, corner + right, corner + below, corner + right + below].map(&at);
                pixels.push(std::array::from_fn(|channel| {
                    let sum: u32 = four.iter().map(|pixel| u32::from(pixel[channel])).sum();
                    ((sum + 2) / 4) as u16
                }));
            }
        }
        Self { width: width / step, height: height * width / row, pixels }
    }

    /// Change chaque pixel d'après celui que `other` a au même endroit.
    fn combine(&mut self, other: &Self, change: impl Fn(&mut Pixel, Pixel)) {
        for (row, pixels) in self.pixels.chunks_exact_mut(self.width).enumerate() {
            let under = &other.pixels[row * other.height / self.height * other.width..];
            for (column, pixel) in pixels.iter_mut().enumerate() {
                change(pixel, under[column * other.width / self.width]);
            }
        }
    }

    /// La même image, au moins aussi grande que `other`.
    fn as_large_as(self, other: &Self) -> Self {
        if self.width * self.height >= other.width * other.height {
            return self;
        }
        let mut large = Self { pixels: vec![[0; 4]; other.pixels.len()], ..*other };
        large.combine(&self, |pixel, under| *pixel = under);
        large
    }

    fn into_texture(self, srgb: bool, pack: impl Fn(Pixel) -> [u8; 4]) -> Texture {
        let (width, height) = (self.width as u32, self.height as u32);
        let mut levels = Vec::new();
        let mut level = self;
        loop {
            let mut bytes = vec![0; 4 * level.pixels.len()];
            for (bytes, &pixel) in bytes.as_chunks_mut().0.iter_mut().zip(&level.pixels) {
                *bytes = pack(pixel);
            }
            levels.push(bytes);
            if level.pixels.len() == 1 {
                return Texture { width, height, srgb, levels };
            }
            level = level.halved();
        }
    }
}

/// La couleur d'une surface pleine, et en dernier son occlusion.
pub(crate) fn solid_color(mut color: Picture, orm: Option<&Picture>) -> Texture {
    color.combine(orm.unwrap_or(&Picture::plain([FULL; 4])), |pixel, orm| pixel[3] = orm[0]);
    color.into_texture(true, pack_color)
}

/// La couleur d'un calque, et en dernier son opacité. Un pixel transparent n'a pas de couleur à donner à ses voisins :
/// elles se mélangent selon leur opacité.
pub(crate) fn layer_color(mut color: Picture) -> Texture {
    for [red, green, blue, opacity] in &mut color.pixels {
        for light in [red, green, blue] {
            *light = (u32::from(*light) * u32::from(*opacity) / u32::from(FULL)) as u16;
        }
    }
    color.into_texture(true, |[red, green, blue, opacity]| {
        let whole = |light| (u32::from(light) * u32::from(FULL) / u32::from(opacity).max(1)).min(FULL.into()) as u16;
        pack_color([whole(red), whole(green), whole(blue), opacity])
    })
}

/// La normale en x et y, puis la rugosité et le métal.
///
/// Les cartes de normales viennent d'Unreal : leur y descend avec la texture, alors que celui du shader monte. (Vérifié sur
/// toutes celles du dépôt : lues dans l'autre sens, elles ne décrivent aucun relief possible.)
pub(crate) fn relief(normal: Option<Picture>, orm: Option<&Picture>) -> Texture {
    const FLAT: u16 = 0x8080;
    let plain = Picture::plain([FULL; 4]);
    let orm = orm.unwrap_or(&plain);
    let mut relief = normal.unwrap_or_else(|| Picture::plain([FLAT, FLAT, FULL, FULL])).as_large_as(orm);
    relief.combine(orm, |pixel, orm| *pixel = [pixel[0], FULL - pixel[1], orm[1], orm[2]]);
    relief.into_texture(false, |pixel| pixel.map(to_byte))
}

/// Une image telle quelle.
pub(crate) fn plain(picture: Picture, srgb: bool) -> Texture {
    picture.into_texture(srgb, |pixel| if srgb { pack_color(pixel) } else { pixel.map(to_byte) })
}

fn pack_color([red, green, blue, last]: Pixel) -> [u8; 4] {
    let color = |light: u16| TO_SRGB[usize::from(light)];
    [color(red), color(green), color(blue), to_byte(last)]
}

fn to_byte(value: u16) -> u8 {
    ((u32::from(value) + 128) / 257) as u8
}

/// La lumière que vaut chaque octet d'une couleur sRGB.
static TO_LIGHT: LazyLock<[u16; 256]> = LazyLock::new(|| {
    std::array::from_fn(|value| {
        let value = value as f32 / 255.0;
        let light = if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
        (light * f32::from(FULL)).round() as u16
    })
});

/// L'octet sRGB le plus proche de chaque lumière.
static TO_SRGB: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let byte = |light: u16| {
        let light = f32::from(light) / f32::from(FULL);
        let value = if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
        (value * 255.0).round() as u8
    };
    (0..=FULL).map(byte).collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_shrinks_down_to_its_average() {
        let gray = |light: u16| [light, light, light, FULL];
        let pixels = [[FULL, 0], [0, FULL]].as_flattened().repeat(2).into_iter().map(gray).collect();
        let picture = Picture { width: 4, height: 2, pixels };
        let texture = plain(picture, true);
        let sizes: Vec<usize> = texture.levels.iter().map(Vec::len).collect();
        assert_eq!(sizes, [4 * 8, 4 * 2, 4]);
        // La moitié de la lumière, pas la moitié de l'octet : 188 et non 128.
        assert_eq!(texture.levels[2], [188, 188, 188, 255]);
    }

    #[test]
    fn a_transparent_pixel_does_not_stain_its_neighbours() {
        let red = [FULL, 0, 0, FULL];
        let hidden_green = [0, FULL, 0, 0];
        let texture = layer_color(Picture { width: 2, height: 1, pixels: vec![red, hidden_green] });
        assert_eq!(texture.levels[1], [255, 0, 0, 128]);
    }

    #[test]
    fn the_relief_takes_its_finish_from_another_texture() {
        let normal = Picture { width: 1, height: 1, pixels: vec![[FULL, FULL, 0, FULL]] };
        let orm = Picture { width: 2, height: 2, pixels: vec![[1000, 2 * 257, 3 * 257, FULL]; 4] };
        let texture = relief(Some(normal), Some(&orm));
        assert_eq!((texture.width, texture.height), (2, 2), "aussi fine que la plus fine des deux");
        assert_eq!(texture.levels[1], [255, 0, 2, 3], "le vert est retourné");
    }
}
