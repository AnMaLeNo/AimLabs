//! Un corps fait de tubes : pas un beau personnage, mais des proportions justes, des bras écartés du torse et des jambes
//! écartées l'une de l'autre, comme ceux du jeu.

use std::f32::consts::{PI, TAU};

use glam::Vec3;

use super::Shape;
use crate::hit::Zone;

/// Une section horizontale : son milieu, son demi-axe en largeur et celui en profondeur.
type Ring = (Vec3, f32, f32);

/// `detail` multiplie le nombre de tranches dans les deux sens.
pub(super) fn build(detail: usize) -> Shape {
    let mut body = Body { detail, positions: Vec::new(), triangles: Vec::new(), zones: Vec::new() };
    let at = Vec3::new;

    let head: Vec<Ring> = (0..=10)
        .map(|step| step as f32 / 10.0 * PI)
        .map(|angle| (at(0.0, 1.68 - 0.12 * angle.cos(), 0.01), 0.08 * angle.sin(), 0.1 * angle.sin()))
        .collect();
    body.tube(Zone::Head, &head);
    body.tube(
        Zone::Body,
        &[
            (at(0.0, 0.84, 0.0), 0.13, 0.1),
            (at(0.0, 0.94, 0.0), 0.17, 0.12),
            (at(0.0, 1.1, 0.0), 0.145, 0.1),
            (at(0.0, 1.3, 0.0), 0.17, 0.12),
            (at(0.0, 1.42, 0.0), 0.16, 0.1),
            (at(0.0, 1.5, 0.0), 0.07, 0.07),
            (at(0.0, 1.58, 0.0), 0.055, 0.06),
        ],
    );
    for side in [-1.0, 1.0] {
        body.tube(
            Zone::Arm,
            &[
                (at(side * 0.36, 0.78, 0.04), 0.03, 0.05),
                (at(side * 0.345, 0.88, 0.03), 0.03, 0.035),
                (at(side * 0.3, 1.14, 0.0), 0.04, 0.045),
                (at(side * 0.2, 1.4, 0.0), 0.055, 0.06),
                (at(side * 0.17, 1.45, 0.0), 0.04, 0.05),
            ],
        );
        body.tube(
            Zone::Body,
            &[
                (at(side * 0.14, 0.0, 0.05), 0.045, 0.12),
                (at(side * 0.14, 0.06, 0.03), 0.045, 0.1),
                (at(side * 0.14, 0.11, 0.0), 0.04, 0.045),
                (at(side * 0.12, 0.5, 0.0), 0.06, 0.065),
                (at(side * 0.09, 0.9, 0.0), 0.085, 0.09),
            ],
        );
    }
    Shape::new(&body.positions, &body.triangles, &body.zones)
}

struct Body {
    detail: usize,
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    zones: Vec<Zone>,
}

impl Body {
    /// Un tube fermé aux deux bouts, de la section la plus basse à la plus haute.
    fn tube(&mut self, zone: Zone, rings: &[Ring]) {
        let sides = 16 * self.detail;
        let slices: Vec<Ring> = rings
            .windows(2)
            .flat_map(|pair| (0..self.detail).map(|step| between(pair[0], pair[1], step as f32 / self.detail as f32)))
            .chain(rings.last().copied())
            .collect();
        let first = self.positions.len() as u32;
        for (centre, wide, deep) in &slices {
            self.positions.extend((0..sides).map(|side| {
                let (sin, cos) = (side as f32 / sides as f32 * TAU).sin_cos();
                centre + Vec3::new(wide * cos, 0.0, deep * sin)
            }));
        }
        let ends = self.positions.len() as u32;
        self.positions.extend([slices[0].0, slices[slices.len() - 1].0]);

        let sides = sides as u32;
        let before = self.triangles.len();
        for slice in 0..slices.len() as u32 - 1 {
            for side in 0..sides {
                let low = first + slice * sides;
                let next = (side + 1) % sides;
                self.triangles.push([low + side, low + next, low + sides + side]);
                self.triangles.push([low + next, low + sides + next, low + sides + side]);
            }
        }
        let top = ends - sides;
        for side in 0..sides {
            let next = (side + 1) % sides;
            self.triangles.push([ends, first + side, first + next]);
            self.triangles.push([ends + 1, top + next, top + side]);
        }
        self.zones.resize(self.zones.len() + self.triangles.len() - before, zone);
    }
}

fn between(a: Ring, b: Ring, part: f32) -> Ring {
    (a.0.lerp(b.0, part), a.1 + (b.1 - a.1) * part, a.2 + (b.2 - a.2) * part)
}
