//! Les lettres : celles de l'interface web, dessinées une fois pour toutes à la taille de l'écran dans une seule image.

use std::collections::HashMap;

use ab_glyph::{Font as _, FontRef, PxScale, PxScaleFont, ScaleFont as _, VariableFont as _, point};

/// Archivo, un peu étroite comme dans l'interface, réduite aux lettres du français. Son épaisseur se règle.
const ARCHIVO: &[u8] = include_bytes!("../../fonts/archivo.ttf");

/// Les écritures du jeu : taille en pixels de base, épaisseur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Text,
    Strong,
    Title,
}

impl Style {
    const ALL: [Self; 3] = [Self::Text, Self::Strong, Self::Title];

    fn size(self) -> f32 {
        match self {
            Self::Text | Self::Strong => 13.0,
            Self::Title => 19.0,
        }
    }

    fn weight(self) -> f32 {
        match self {
            Self::Text => 440.0,
            Self::Strong | Self::Title => 620.0,
        }
    }
}

/// Une lettre dans l'image des lettres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Letter {
    /// Son coin et sa taille dans l'image, en pixels.
    pub at: [u32; 2],
    pub size: [u32; 2],
    /// De la plume, sur la ligne de base, à son coin supérieur gauche.
    pub offset: [f32; 2],
    pub advance: f32,
}

/// L'image des lettres : un octet par pixel, l'encre.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub size: [u32; 2],
    pub ink: Vec<u8>,
}

pub struct Letters {
    pub sheet: Sheet,
    known: HashMap<(Style, char), Letter>,
}

const SHEET_WIDTH: u32 = 1024;

impl Letters {
    /// `scale` : pixels de l'écran par pixel de base.
    pub fn new(scale: f32) -> Self {
        let mut letters = Self { sheet: Sheet { size: [SHEET_WIDTH, 0], ink: Vec::new() }, known: HashMap::new() };
        let mut shelf = Shelf::default();
        for style in Style::ALL {
            letters.draw(style, scale, &mut shelf);
        }
        letters
    }

    /// `None` : la police ne l'a pas.
    pub fn letter(&self, style: Style, letter: char) -> Option<Letter> {
        self.known.get(&(style, letter)).copied()
    }

    fn draw(&mut self, style: Style, scale: f32, shelf: &mut Shelf) {
        let mut font = FontRef::try_from_slice(ARCHIVO).expect("la police est dans le programme");
        font.set_variation(b"wght", style.weight());
        // `PxScale` compte la hauteur de la ligne, pas celle du corps.
        let per_em = font.height_unscaled() / font.units_per_em().unwrap_or(1000.0);
        let font = font.as_scaled(PxScale::from(style.size() * scale * per_em));
        // Les chiffres ont tous la largeur du plus large : un nombre qui change ne fait pas bouger ce qui le suit.
        let digit = ('0'..='9').map(|digit| advance(&font, digit)).fold(0.0, f32::max);
        for (id, letter) in font.font.codepoint_ids() {
            let mut drawn = Letter { advance: advance(&font, letter), ..Letter::default() };
            let mut pen = 0.0;
            if letter.is_ascii_digit() {
                pen = (digit - drawn.advance) / 2.0;
                drawn.advance = digit;
            }
            if let Some(outline) = font.outline_glyph(id.with_scale_and_position(font.scale, point(pen, 0.0))) {
                let bounds = outline.px_bounds();
                drawn.size = [bounds.width() as u32, bounds.height() as u32];
                drawn.offset = [bounds.min.x, bounds.min.y];
                drawn.at = shelf.place(drawn.size);
                self.sheet.size[1] = self.sheet.size[1].max(shelf.bottom());
                self.sheet.ink.resize((SHEET_WIDTH * self.sheet.size[1]) as usize, 0);
                outline.draw(|x, y, ink| {
                    let [left, top] = drawn.at;
                    let index = ((top + y) * SHEET_WIDTH + left + x) as usize;
                    self.sheet.ink[index] = (ink * 255.0).round() as u8;
                });
            }
            self.known.insert((style, letter), drawn);
        }
    }
}

fn advance(font: &PxScaleFont<impl ab_glyph::Font>, letter: char) -> f32 {
    font.h_advance(font.glyph_id(letter))
}

/// Range les lettres sur des étagères, de gauche à droite.
#[derive(Default)]
struct Shelf {
    left: u32,
    top: u32,
    height: u32,
}

impl Shelf {
    fn place(&mut self, [width, height]: [u32; 2]) -> [u32; 2] {
        if self.left + width > SHEET_WIDTH {
            (self.left, self.top, self.height) = (0, self.bottom(), 0);
        }
        let at = [self.left, self.top];
        // Un pixel vide entre deux lettres.
        self.left += width + 1;
        self.height = self.height.max(height + 1);
        at
    }

    fn bottom(&self) -> u32 {
        self.top + self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_the_game_writes_is_drawn() {
        let letters = Letters::new(1.0);
        for letter in "Échap pour arrêter : l'épreuve « œuvre », 4,3 ms, 12 % à 10 m/s… ° ’ × → №".chars()
        {
            let known = letters.letter(Style::Text, letter);
            // Les deux derniers n'y sont pas.
            assert_eq!(known.is_some(), !"→№".contains(letter), "{letter:?}");
        }
        let accent = letters.letter(Style::Strong, 'É').unwrap();
        let plain = letters.letter(Style::Strong, 'E').unwrap();
        assert!(accent.size[1] > plain.size[1]);
    }

    #[test]
    fn digits_all_take_the_same_room() {
        let letters = Letters::new(1.5);
        let advance = |digit| letters.letter(Style::Text, digit).unwrap().advance;
        assert!(('1'..='9').all(|digit| advance(digit) == advance('0')));
    }

    #[test]
    fn a_heavier_style_has_more_ink() {
        let letters = Letters::new(2.0);
        let ink = |style| {
            let Letter { at, size, .. } = letters.letter(style, 'l').unwrap();
            let rows = at[1]..at[1] + size[1];
            let row = |y: u32| &letters.sheet.ink[(y * SHEET_WIDTH + at[0]) as usize..][..size[0] as usize];
            rows.flat_map(|y| row(y).iter()).map(|ink| u32::from(*ink)).sum::<u32>()
        };
        assert!(ink(Style::Strong) > ink(Style::Text) * 11 / 10);
    }

    #[test]
    fn letters_do_not_overlap() {
        let letters = Letters::new(1.0);
        let boxes: Vec<_> = letters.known.values().filter(|letter| letter.size[0] > 0).collect();
        for (index, a) in boxes.iter().enumerate() {
            for b in &boxes[index + 1..] {
                let apart = (0..2)
                    .any(|axis| a.at[axis] + a.size[axis] <= b.at[axis] || b.at[axis] + b.size[axis] <= a.at[axis]);
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }
}
