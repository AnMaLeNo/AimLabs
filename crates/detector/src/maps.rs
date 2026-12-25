//! Ce que le réseau dit de chaque case de l'image : des plans de `grid` × `grid` nombres, l'un après l'autre.

use half::f16;

use crate::seen::{Rect, Span};

/// Côté d'une case, en pixels.
pub(crate) const CELL: usize = 4;
/// Points d'une case où le réseau dit ce qu'il y a, dans chaque sens. Le premier est au coin de la case : le réticule, au
/// milieu de l'image, en est toujours un.
pub(crate) const POINTS: usize = 4;
/// Écart entre deux points, en pixels.
pub(crate) const PITCH: usize = CELL / POINTS;

const PER_CELL: usize = POINTS * POINTS;
/// « Il y a quelqu'un ici », un plan par point de la case.
pub(crate) const PERSON: usize = 0;
/// « C'est une tête. »
pub(crate) const HEAD: usize = PERSON + PER_CELL;
/// « Le repère de quelqu'un est dans cette case » : le milieu de ce qu'on voit de sa tête, ou de son corps sinon.
pub(crate) const ANCHOR: usize = HEAD + PER_CELL;
/// « Ce repère est une tête. »
pub(crate) const HEADED: usize = ANCHOR + 1;
/// Du milieu de la case au repère, à droite puis en bas, en pixels.
pub(crate) const PLACE: usize = HEADED + 1;
/// Les demi-axes de la tête, en logarithmes de pixels.
pub(crate) const AXES: usize = PLACE + 2;
/// Pour une case où il y a quelqu'un : où est son repère, comme `PLACE` mais de loin, en [`VOTE_UNIT`].
pub(crate) const VOTE: usize = AXES + 2;
pub(crate) const PLANES: usize = VOTE + 2;

/// Les votes vont jusqu'à toute la largeur de l'image : en pixels, ils écraseraient le reste à l'apprentissage.
pub(crate) const VOTE_UNIT: f32 = 32.0;

/// Une case où il n'y a personne.
pub(crate) const NOBODY: u8 = u8::MAX;

/// La sortie du réseau pour une image, là où le moteur l'a laissée.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Maps<'a> {
    values: Values<'a>,
    /// Cases par ligne, et lignes.
    pub grid: usize,
    /// D'une ligne à la suivante, en nombres.
    stride: usize,
}

/// Le Neural Engine répond sur seize bits, les autres sur trente-deux. Tout convertir prendrait la moitié du temps du
/// réseau, pour des nombres dont on ne lit presque aucun.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Values<'a> {
    #[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "le moteur d'un Mac"))]
    Halves(&'a [f16]),
    Floats(&'a [f32]),
}

impl<'a> Maps<'a> {
    pub fn new(values: Values<'a>, grid: usize, stride: usize) -> Self {
        let count = match values {
            Values::Halves(values) => values.len(),
            Values::Floats(values) => values.len(),
        };
        assert!(count >= PLANES * grid * stride, "la sortie du réseau n'a pas la taille attendue");
        Self { values, grid, stride }
    }

    /// Des nombres serrés les uns contre les autres.
    pub fn packed(values: &'a [f32], grid: usize) -> Self {
        Self::new(Values::Floats(values), grid, grid)
    }

    /// Le nombre du plan `plane` pour la case de colonne `x` et de ligne `y`.
    pub fn at(&self, plane: usize, x: usize, y: usize) -> f32 {
        let index = (plane * self.grid + y) * self.stride + x;
        match self.values {
            Values::Halves(values) => values[index].to_f32(),
            Values::Floats(values) => values[index],
        }
    }

    /// La valeur du masque `mask` ([`PERSON`] ou [`HEAD`]) au point de colonne `x` et de ligne `y`, comptés en points.
    pub fn point(&self, mask: usize, x: usize, y: usize) -> f32 {
        self.at(mask + y % POINTS * POINTS + x % POINTS, x / POINTS, y / POINTS)
    }

    /// Copie un plan dans `plane_values`, case par case.
    pub fn copy(&self, plane: usize, plane_values: &mut Vec<f32>) {
        plane_values.clear();
        for y in 0..self.grid {
            let start = (plane * self.grid + y) * self.stride;
            match self.values {
                Values::Halves(values) => {
                    plane_values.extend(values[start..][..self.grid].iter().map(|value| value.to_f32()));
                }
                Values::Floats(values) => plane_values.extend_from_slice(&values[start..][..self.grid]),
            }
        }
    }

    /// Pour chaque case, si le masque `mask` est positif en l'un de ses points.
    pub fn touched(&self, mask: usize, cells: &mut Vec<bool>) {
        cells.clear();
        cells.resize(self.grid * self.grid, false);
        for plane in mask..mask + PER_CELL {
            for (y, cells) in cells.chunks_exact_mut(self.grid).enumerate() {
                let start = (plane * self.grid + y) * self.stride;
                // Un nombre à virgule est positif quand ses bits, lus comme un entier, le sont : cela se compare par
                // paquets, même là où le processeur ne sait pas calculer sur seize bits.
                match self.values {
                    Values::Halves(values) => {
                        let row = values[start..][..self.grid].iter();
                        cells.iter_mut().zip(row).for_each(|(cell, value)| *cell |= value.to_bits().cast_signed() > 0);
                    }
                    Values::Floats(values) => {
                        let row = values[start..][..self.grid].iter();
                        cells.iter_mut().zip(row).for_each(|(cell, value)| *cell |= *value > 0.0);
                    }
                }
            }
        }
    }

    /// « Quelqu'un » et « une tête », au réticule.
    pub fn center(&self) -> [f32; 2] {
        let middle = self.grid * POINTS / 2;
        [PERSON, HEAD].map(|mask| self.point(mask, middle, middle))
    }

    /// L'étendue sur la ligne `y`, en pixels, de la personne `number`, qui tient dans `body`.
    pub fn row(&self, owners: &[u8], number: u8, body: Rect, y: f32) -> Option<Span> {
        let points = self.grid * POINTS;
        let line = y / PITCH as f32;
        if !(0.0..points as f32).contains(&line) {
            return None;
        }
        // Entre deux lignes de points, on lit entre leurs deux valeurs.
        let above = line as usize;
        let (below, share) = ((above + 1).min(points - 1), line.fract());
        let nearest = if share < 0.5 { above } else { below };
        let owned = |x: usize| owners[nearest / POINTS * self.grid + x / POINTS] == number;
        let value = |x: usize| self.point(PERSON, x, above) * (1.0 - share) + self.point(PERSON, x, below) * share;
        let on = |x: &usize| owned(*x) && value(*x) > 0.0;
        let first = (body.x / PITCH as f32).floor().max(0.0) as usize;
        let last = (((body.x + body.width) / PITCH as f32).ceil() as usize).min(points - 1);
        let (left, right) = ((first..=last).find(on)?, (first..=last).rev().find(on)?);
        let left = if left == 0 { 0.0 } else { left as f32 - edge(value(left), value(left - 1)) };
        let right =
            if right + 1 == points { points as f32 } else { right as f32 + edge(value(right), value(right + 1)) };
        Some(Span { left: left * PITCH as f32, right: right * PITCH as f32 })
    }
}

/// À quelle part du chemin est le bord, entre un point du corps et son voisin qui n'en est pas : là où la valeur s'annule,
/// ou à mi-chemin si c'est le corps de quelqu'un d'autre qui commence.
fn edge(inside: f32, outside: f32) -> f32 {
    if outside <= 0.0 { inside / (inside - outside) } else { 0.5 }
}
