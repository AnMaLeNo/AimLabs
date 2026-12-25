//! Le décor derrière tout : le ciel, et le sol quadrillé avec l'ombre de ceux qui s'y tiennent.

use glam::{Vec2, Vec3};
use rand::RngExt;
use rand_pcg::Pcg32;

/// Côté d'une dalle du sol, en mètres.
const TILE: f32 = 2.0;
/// Où la brume a mangé les deux tiers des couleurs, en mètres.
const HAZE: f32 = 800.0;

pub struct Scenery {
    pub zenith: Vec3,
    pub horizon: Vec3,
    tiles: [Vec3; 2],
    line: Vec3,
    line_strength: f32,
    /// Vers le soleil.
    pub sun: Vec3,
    pub sunlight: Vec3,
}

/// Quelqu'un debout sur le sol, vu du dessus.
pub struct Standing {
    pub at: Vec2,
    pub height: f32,
}

impl Scenery {
    /// Celui du jeu, un peu changé d'une image à l'autre.
    pub fn draw(rng: &mut Pcg32) -> Self {
        let mut near = |[r, g, b]: [f32; 3], spread: f32| {
            let light = 1.0 + rng.random_range(-spread..spread);
            let tint = Vec3::from_array(std::array::from_fn(|_| 1.0 + rng.random_range(-spread..spread) / 2.0));
            Vec3::new(r, g, b).powf(2.2) * light * tint
        };
        let (zenith, horizon) = (near([0.10, 0.22, 0.52], 0.4), near([0.50, 0.60, 0.76], 0.3));
        let tiles = [near([0.20, 0.21, 0.22], 0.4), near([0.16, 0.17, 0.18], 0.4)];
        let line = near([0.42, 0.45, 0.50], 0.3);
        let sunlight = near([1.0, 0.98, 0.95], 0.3) * 2.4;
        let (turn, rise): (f32, f32) = (rng.random_range(0.0..std::f32::consts::TAU), rng.random_range(0.5..1.2));
        Self {
            zenith,
            horizon,
            tiles,
            line,
            line_strength: 0.55,
            sun: Vec3::new(turn.sin() * rise.cos(), rise.sin(), turn.cos() * rise.cos()),
            sunlight,
        }
    }

    /// La lumière que reçoit une surface tournée vers `normal`.
    pub fn light(&self, normal: Vec3) -> Vec3 {
        let sky = self.horizon.lerp(self.zenith, 0.5 + 0.5 * normal.y) * 0.9 + Vec3::splat(0.12);
        sky + self.sunlight * normal.dot(self.sun).max(0.0)
    }

    pub fn haze(&self, color: Vec3, distance: f32) -> Vec3 {
        color.lerp(self.horizon, distance / (distance + HAZE))
    }

    /// Ce qu'on voit depuis `eye` dans cette direction. `pixel` : l'angle que couvre un pixel.
    pub fn behind(&self, eye: Vec3, direction: Vec3, pixel: f32, standing: &[Standing]) -> Vec3 {
        let direction = direction.normalize();
        let sky = self.horizon.lerp(self.zenith, direction.y.max(0.0).sqrt());
        // Le bord du sol est adouci sur un pixel.
        let ground = (0.5 - direction.y / pixel).clamp(0.0, 1.0);
        if ground == 0.0 { sky } else { sky.lerp(self.ground(eye, direction, pixel, standing), ground) }
    }

    fn ground(&self, eye: Vec3, direction: Vec3, pixel: f32, standing: &[Standing]) -> Vec3 {
        let distance = eye.y / -direction.y.min(-1e-4);
        let at = Vec2::new(eye.x + direction.x * distance, eye.z + direction.z * distance);
        let place = at / TILE;
        // Ce que couvre un pixel sur le sol, plus long que large quand on le voit rasant.
        let along = Vec2::new(direction.x, direction.z).normalize_or_zero();
        let (long, wide) = (pixel * distance * distance / eye.y / TILE, pixel * distance / TILE);
        let covered = Vec2::new(
            (along.x * long).hypot(along.y * wide).max(1e-4),
            (along.y * long).hypot(along.x * wide).max(1e-4),
        );
        let blurred = covered.max_element().min(1.0);
        let odd = (place.x.floor() + place.y.floor()).rem_euclid(2.0);
        let tile = self.tiles[0].lerp(self.tiles[1], odd + (0.5 - odd) * blurred);
        let edge = (place - place.floor()).min(Vec2::ONE - (place - place.floor())) / (covered * 1.5);
        let line = (1.0 - edge.min_element()).max(0.0) * (1.0 - blurred) + 0.1 * blurred;
        let mut shade: f32 = 1.0;
        for person in standing {
            let away = at - person.at;
            let shadow = -Vec2::new(self.sun.x, self.sun.z) / self.sun.y;
            let reach = shadow.length() * person.height;
            let way = shadow.normalize_or_zero();
            let (ahead, aside) = (away.dot(way), away.perp_dot(way));
            let dark =
                if ahead > 0.0 { (aside / 0.3).hypot((ahead / reach.max(0.3)).powi(4)) } else { away.length() / 0.3 };
            shade = shade.min(0.35 + 0.65 * (dark - 0.5).clamp(0.0, 1.0));
        }
        let color = tile.lerp(self.line, line * self.line_strength) * self.light(Vec3::Y) * shade;
        self.haze(color, distance)
    }
}
