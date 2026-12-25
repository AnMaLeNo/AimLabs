//! La toile : des lettres, des traits et des ronds, que la carte graphique peint d'un seul coup par-dessus la partie.

use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use super::font::{Letters, Style};

/// Une couleur en sRGB, et son opacité.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const NONE: Self = Self([0; 4]);

    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self([red, green, blue, 255])
    }

    /// La même, à travers laquelle on voit. De 0 à 1.
    pub fn faded(self, opacity: f32) -> Self {
        let Self([red, green, blue, alpha]) = self;
        Self([red, green, blue, (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8])
    }
}

/// Une forme, telle que la lit `paint.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Shape {
    /// Les pixels qu'elle peut toucher : coin supérieur gauche, taille.
    pub frame: [f32; 4],
    /// Une lettre : son coin dans l'image des lettres. Un trait : ses deux bouts. Un rond : son centre, son rayon.
    pub place: [f32; 4],
    pub color: Color,
    /// Le liseré qui la détache du fond.
    pub halo: Color,
    pub kind: u32,
    pub half_width: f32,
    pub halo_width: f32,
}

impl Shape {
    pub const LETTER: u32 = 0;
    pub const STROKE: u32 = 1;
    pub const RING: u32 = 2;
}

/// Comment tracer un trait ou un rond.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub color: Color,
    pub width: f32,
    pub halo: Color,
    pub halo_width: f32,
}

pub struct Canvas {
    pub letters: Letters,
    pub shapes: Vec<Shape>,
    /// Pixels de l'écran par pixel de base.
    pub scale: f32,
}

impl Canvas {
    pub fn new(scale: f32) -> Self {
        Self { letters: Letters::new(scale), shapes: Vec::new(), scale }
    }

    /// Une longueur en pixels de base, ramenée à un nombre entier de pixels de l'écran.
    pub fn px(&self, length: f32) -> f32 {
        (length * self.scale).round()
    }

    pub fn fill(&mut self, [x, y, width, height]: [f32; 4], color: Color) {
        let middle = y + height / 2.0;
        let ink = Ink { color, width: height, halo: Color::NONE, halo_width: 0.0 };
        self.stroke(Vec2::new(x, middle), Vec2::new(x + width, middle), ink);
    }

    /// Un trait droit, aux bouts carrés.
    pub fn stroke(&mut self, from: Vec2, to: Vec2, ink: Ink) {
        let reach = Vec2::splat(ink.width / 2.0 + ink.halo_width + 1.0);
        self.push(from.min(to) - reach, from.max(to) + reach, Shape::STROKE, [from.x, from.y, to.x, to.y], ink);
    }

    /// Un cercle de ce rayon, ou un disque large de `ink.width` si le rayon est nul.
    pub fn ring(&mut self, center: Vec2, radius: f32, ink: Ink) {
        let reach = Vec2::splat(radius + ink.width / 2.0 + ink.halo_width + 1.0);
        self.push(center - reach, center + reach, Shape::RING, [center.x, center.y, radius, 0.0], ink);
    }

    fn push(&mut self, low: Vec2, high: Vec2, kind: u32, place: [f32; 4], ink: Ink) {
        let (low, high) = (low.floor(), high.ceil());
        self.shapes.push(Shape {
            frame: [low.x, low.y, high.x - low.x, high.y - low.y],
            place,
            color: ink.color,
            halo: ink.halo,
            kind,
            half_width: ink.width / 2.0,
            halo_width: ink.halo_width,
        });
    }

    /// Écrit à partir de la plume, posée sur la ligne de base. Rend la plume à la fin.
    pub fn write(&mut self, pen: Vec2, style: Style, color: Color, text: &str) -> Vec2 {
        let mut x = pen.x;
        for letter in text.chars() {
            let Some(letter) = self.letters.letter(style, letter) else { continue };
            if letter.size[0] > 0 {
                let corner = Vec2::new(x.round() + letter.offset[0], pen.y.round() + letter.offset[1]);
                self.shapes.push(Shape {
                    frame: [corner.x, corner.y, letter.size[0] as f32, letter.size[1] as f32],
                    place: [letter.at[0] as f32, letter.at[1] as f32, 0.0, 0.0],
                    color,
                    halo: Color::NONE,
                    kind: Shape::LETTER,
                    half_width: 0.0,
                    halo_width: 0.0,
                });
            }
            x += letter.advance;
        }
        Vec2::new(x, pen.y)
    }

    pub fn width(&self, style: Style, text: &str) -> f32 {
        text.chars().filter_map(|letter| self.letters.letter(style, letter)).map(|letter| letter.advance).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_moves_the_pen_by_the_width_of_the_text() {
        let mut canvas = Canvas::new(1.0);
        let pen = canvas.write(Vec2::new(10.0, 30.0), Style::Text, Color::rgb(255, 255, 255), "Tirs 214");
        assert!((pen.x - 10.0 - canvas.width(Style::Text, "Tirs 214")).abs() < 1e-3);
        // L'espace avance sans rien peindre.
        assert_eq!(canvas.shapes.len(), 7);
        assert!(canvas.shapes.iter().all(|shape| shape.frame[0] >= 9.0 && shape.frame[1] < 30.0));
    }

    #[test]
    fn a_shape_covers_its_ink_and_its_halo() {
        let mut canvas = Canvas::new(1.0);
        let ink = Ink { color: Color::rgb(1, 2, 3), width: 2.0, halo: Color::rgb(0, 0, 0), halo_width: 1.0 };
        canvas.stroke(Vec2::new(20.0, 10.0), Vec2::new(5.0, 10.0), ink);
        let [x, y, width, height] = canvas.shapes[0].frame;
        assert!(x <= 3.0 && y <= 8.0 && x + width >= 22.0 && y + height >= 12.0);
    }
}
