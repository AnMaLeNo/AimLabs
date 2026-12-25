//! Une scène tirée au hasard, et son image.

use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use aimlabs_detector::train::{Mark, Sample};
use glam::{EulerRot, Quat, Vec2, Vec3};
use rand::seq::IndexedRandom;
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;

use super::cast::Figure;
use super::raster::{Canvas, Grid};
use super::scenery::{Scenery, Standing};

/// La hauteur des yeux du joueur, en mètres.
const EYE: Vec3 = Vec3::new(0.0, 1.65, 0.0);
/// La focale d'un écran 1440p, en pixels : 720 / tan(37,5°).
const FOCAL: f32 = 938.3;
/// Rien n'est dessiné plus près, en mètres.
const NEAREST: f32 = 0.05;

/// Quelles scènes tirer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Setting {
    /// Tout ce qui peut arriver.
    Anything,
    /// Quelqu'un d'entier entre ces deux distances, la tête près du réticule.
    Whole { from: f32, to: f32 },
    /// De même, en partie caché par un mur.
    Hidden { from: f32, to: f32 },
}

pub struct Scene<'a> {
    people: Vec<Placed<'a>>,
    walls: Vec<Wall>,
    scenery: Scenery,
    /// Du monde à la caméra (X à droite, Y en haut, −Z devant).
    to_camera: Quat,
    exposure: f32,
    noise: u64,
}

struct Placed<'a> {
    figure: &'a Figure,
    feet: Vec3,
    turn: Quat,
}

struct Wall {
    center: Vec3,
    half: Vec3,
    turn: Quat,
    color: Vec3,
}

impl<'a> Scene<'a> {
    pub fn draw(cast: &'a [Figure], setting: Setting, number: u64, side: usize) -> Self {
        let mut rng = Pcg32::seed_from_u64(number ^ 0x5CE1_E0F0_0D5E_ED00);
        let rng = &mut rng;
        let mut scene = Self {
            people: Vec::new(),
            walls: Vec::new(),
            scenery: Scenery::draw(rng),
            to_camera: Quat::IDENTITY,
            exposure: rng.random_range(0.75..1.35),
            noise: number,
        };
        let (from, to) = match setting {
            Setting::Anything => (2.5, 120.0),
            Setting::Whole { from, to } | Setting::Hidden { from, to } => (from, to),
        };
        let azimuth = rng.random_range(0.0..TAU);
        let distance = log_between(rng, from, to);
        let jump = if rng.random_bool(0.1) { rng.random_range(0.0..1.0) } else { 0.0 };
        let first = scene.add(cast, rng, azimuth, distance, jump);
        let (head, height) = (first.feet + first.turn * first.figure.head, first.figure.height);
        let feet = first.feet;

        // Où tombe la cible dans l'image : la tête autour du réticule, ou n'importe quoi n'importe où.
        let pixels = FOCAL / distance;
        let around = |rng: &mut Pcg32, reach: f32| {
            let (angle, away) = (rng.random_range(0.0..TAU), reach * rng.random_range(0.0..1.0_f32).sqrt());
            Vec2::new(angle.cos(), angle.sin()) * away
        };
        let free = setting != Setting::Anything;
        let (point, offset) = if free || rng.random_bool(0.4) {
            (head, around(rng, (0.3 * pixels).max(3.0)))
        } else if rng.random_bool(0.5) {
            (feet + Vec3::Y * rng.random_range(0.0..height), around(rng, (0.4 * pixels).max(4.0)))
        } else {
            let half = side as f32 / 2.0;
            let anywhere = Vec2::new(rng.random_range(-half..half), rng.random_range(-half..half));
            (feet + Vec3::Y * rng.random_range(0.0..height), anywhere)
        };
        let way = point - EYE;
        let yaw = (-way.x).atan2(-way.z) + (offset.x / FOCAL).atan();
        let pitch = way.y.atan2(way.x.hypot(way.z)) + (offset.y / FOCAL).atan();
        scene.to_camera = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0).inverse();

        match setting {
            Setting::Whole { .. } => {}
            Setting::Hidden { .. } => scene.hide(rng, azimuth, distance, height),
            Setting::Anything => {
                if rng.random_bool(0.07) {
                    scene.people.clear();
                }
                for _ in 0..[0, 0, 0, 0, 1, 1, 2, 4].choose(rng).copied().unwrap_or(0) {
                    if rng.random_bool(0.6) {
                        let beside = rng.random_range(-1.5..1.5) / distance;
                        let depth = (distance + rng.random_range(-3.0..3.0)).max(2.5);
                        scene.add(cast, rng, azimuth + beside, depth, 0.0);
                    } else {
                        let beside = rng.random_range(-0.5..0.5) * side as f32 / FOCAL;
                        let depth = log_between(rng, 2.5, 120.0);
                        scene.add(cast, rng, -yaw + beside, depth, 0.0);
                    }
                }
                if rng.random_bool(0.35) {
                    scene.hide(rng, azimuth, distance, height);
                }
                for _ in 0..rng.random_range(0..3) {
                    let beside = rng.random_range(-0.6..0.6) * side as f32 / FOCAL;
                    let depth = log_between(rng, (0.7 * distance).max(4.0), 200.0);
                    let size =
                        Vec3::new(rng.random_range(0.3..6.0), rng.random_range(0.5..5.0), rng.random_range(0.2..3.0));
                    let turn = rng.random_range(0.0..TAU);
                    scene.wall(rng, place(-yaw + beside, depth), size, turn);
                }
            }
        }
        scene
    }

    fn add(&mut self, cast: &'a [Figure], rng: &mut Pcg32, azimuth: f32, distance: f32, jump: f32) -> &Placed<'a> {
        // Une fois sur deux, à peu près de face.
        let away = if rng.random_bool(0.5) { rng.random_range(-0.7..0.7) } else { rng.random_range(-PI..PI) };
        let figure = &cast[rng.random_range(0..cast.len())];
        let feet = place(azimuth, distance) + Vec3::Y * jump;
        self.people.push(Placed { figure, feet, turn: Quat::from_rotation_y(away - azimuth) });
        &self.people[self.people.len() - 1]
    }

    /// Pose un mur devant quelqu'un : un muret, l'angle d'un mur, ou un pilier.
    fn hide(&mut self, rng: &mut Pcg32, azimuth: f32, distance: f32, height: f32) {
        let depth = (distance * rng.random_range(0.35..0.95)).max(1.5);
        let share = depth / distance;
        match rng.random_range(0..5) {
            0 | 1 => {
                let hidden = height * rng.random_range(0.25..0.95);
                let top = (EYE.y + (hidden - EYE.y) * share).max(0.1);
                let size = Vec3::new(rng.random_range(1.5..6.0), top, 0.3);
                self.wall(rng, place(azimuth, depth), size, -azimuth);
            }
            2 | 3 => {
                let side = if rng.random_bool(0.5) { 1.0 } else { -1.0 };
                let edge = rng.random_range(-0.35..0.35) * share;
                let width = rng.random_range(1.0..4.0);
                let beside = side * (edge + width / 2.0);
                let size = Vec3::new(width, rng.random_range(2.3..4.0), 0.3);
                self.wall(rng, place(azimuth, depth) + aside(azimuth) * beside, size, -azimuth);
            }
            _ => {
                let size = Vec3::new(rng.random_range(0.05..0.4), 4.0, 0.2);
                let beside = rng.random_range(-0.4..0.4) * share;
                self.wall(rng, place(azimuth, depth) + aside(azimuth) * beside, size, -azimuth);
            }
        }
    }

    /// Un mur posé au sol.
    fn wall(&mut self, rng: &mut Pcg32, foot: Vec3, size: Vec3, turn: f32) {
        let grey = rng.random_range(0.03..0.6);
        let color = Vec3::from_array(std::array::from_fn(|_| grey * rng.random_range(0.75..1.25)));
        let center = foot + Vec3::Y * size.y / 2.0;
        self.walls.push(Wall { center, half: size / 2.0, turn: Quat::from_rotation_y(turn), color });
    }

    pub fn render(&self, side: usize, thin: usize) -> Sample {
        // Quatre points par pixel, un par ligne et par colonne : l'anticrénelage ×4 des cartes graphiques.
        let smooth = Grid { side, columns: 1, rows: 4, left: [0.375, 0.875, 0.125, 0.625], top: 0.125 };
        let mut colors = Canvas::<Vec3>::new(smooth);
        // Ce que montre l'image se demande aux coins des pixels, là où est le réticule.
        let density = Sample::DENSITY;
        let mut marks = Canvas::<Mark>::new(Grid { side, columns: density, rows: density, left: [0.0; 4], top: 0.0 });
        for (index, person) in self.people.iter().enumerate() {
            self.person(person, side, |corners, head, color| {
                colors.triangle(corners, color);
                marks.triangle(corners, || if head { Mark::head(index as u8) } else { Mark::body(index as u8) });
            });
        }
        for wall in &self.walls {
            self.block(wall, side, |corners, color| {
                colors.triangle(corners, || color);
                marks.triangle(corners, || Mark::NOTHING);
            });
        }
        let standing: Vec<Standing> = self
            .people
            .iter()
            .map(|person| Standing { at: Vec2::new(person.feet.x, person.feet.z), height: person.figure.height })
            .collect();
        let to_world = self.to_camera.inverse();
        let middle = side as f32 / 2.0;
        // Un grain à peine visible, comme en laisse le tramage d'un jeu.
        let mut rng = Pcg32::seed_from_u64(self.noise);
        let mut rgb = Vec::with_capacity(3 * side * side);
        for y in 0..side {
            for x in 0..side {
                let (mut sum, mut bare) = (Vec3::ZERO, 0);
                for row in 0..4 {
                    match colors.at((4 * y + row) * side + x) {
                        Some(color) => sum += color,
                        None => bare += 1,
                    }
                }
                if bare > 0 {
                    let direction = Vec3::new(x as f32 + 0.5 - middle, middle - y as f32 - 0.5, -FOCAL);
                    sum += self.scenery.behind(EYE, to_world * direction, 1.0 / FOCAL, &standing) * bare as f32;
                }
                let grain: u32 = rng.random();
                let color = (sum * (self.exposure / 4.0)).to_array();
                for (channel, grain) in color.into_iter().zip(grain.to_le_bytes()) {
                    rgb.push((encoded(channel) + f32::from(grain) / 256.0).min(255.0) as u8);
                }
            }
        }
        let distances = self.people.iter().map(|person| person.feet.with_y(EYE.y).distance(EYE)).collect();
        let mut marks = marks.into_painted();
        if thin > 1 {
            let points = side * density;
            let from = |at: usize| ((at + thin / 2) / thin * thin).min((points - 1) / thin * thin);
            marks = (0..points * points).map(|at| marks[from(at / points) * points + from(at % points)]).collect();
        }
        Sample::new(side, rgb, &marks, distances)
    }

    /// La place dans l'image d'un point donné dans le repère de la caméra, et l'inverse de sa profondeur.
    fn project(point: Vec3, side: usize) -> Vec3 {
        let nearness = 1.0 / -point.z;
        let middle = side as f32 / 2.0;
        Vec3::new(middle + FOCAL * point.x * nearness, middle - FOCAL * point.y * nearness, nearness)
    }

    /// Donne à `draw` chaque triangle de quelqu'un : ses coins, s'il est de sa tête, et sa couleur.
    fn person(&self, person: &Placed, side: usize, mut draw: impl FnMut([Vec3; 3], bool, &dyn Fn() -> Vec3)) {
        let turn = self.to_camera * person.turn;
        let feet = self.to_camera * (person.feet - EYE);
        let middle = feet + turn * Vec3::Y;
        let reach = side as f32 * 0.75 + FOCAL * 1.6 / -middle.z.min(-0.5);
        let seen = Self::project(middle, side);
        if middle.z > -1.0 || (seen.truncate() - side as f32 / 2.0).length() > reach {
            return;
        }
        // De loin, ses détails sont plus fins que les points.
        let distance = person.feet.distance(EYE);
        let coarse = person.figure.coarse.as_deref().filter(|_| distance > 25.0);
        let figure = coarse.unwrap_or(person.figure);
        let points: Vec<Vec3> =
            figure.positions.iter().map(|point| Self::project(turn * *point + feet, side)).collect();
        for (triangle, head) in figure.triangles.iter().zip(&figure.heads) {
            let corners = triangle.map(|corner| corner as usize);
            let color = || {
                let paint = corners.map(|corner| figure.colors[corner]).into_iter().sum::<Vec3>() / 3.0;
                let normal = person.turn * figure.normals[corners[0]];
                self.scenery.haze(paint * self.scenery.light(normal), distance)
            };
            draw(corners.map(|corner| points[corner]), *head, &color);
        }
    }

    /// Donne à `draw` les triangles d'un mur, et leur couleur.
    fn block(&self, wall: &Wall, side: usize, mut draw: impl FnMut([Vec3; 3], Vec3)) {
        for axis in 0..3 {
            for sign in [-1.0, 1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = sign;
                let (mut u, mut v) = (Vec3::ZERO, Vec3::ZERO);
                u[(axis + 1) % 3] = 1.0;
                v[(axis + 2) % 3] = sign;
                let corners = [-u - v, u - v, u + v, -u + v].map(|corner| {
                    let local = (corner + normal) * wall.half;
                    self.to_camera * (wall.center + wall.turn * local - EYE)
                });
                let color = wall.color * self.scenery.light(wall.turn * normal);
                let color = self.scenery.haze(color, wall.center.distance(EYE));
                let face = clip(&corners).into_iter().map(|corner| Self::project(corner, side)).collect::<Vec<_>>();
                for index in 2..face.len() {
                    draw([face[0], face[index - 1], face[index]], color);
                }
            }
        }
    }
}

/// Une lumière sur l'échelle d'un écran, de 0 à 255.
fn encoded(light: f32) -> f32 {
    static CURVE: LazyLock<Vec<f32>> =
        LazyLock::new(|| (0..=4096).map(|step| 255.0 * (step as f32 / 4096.0).powf(1.0 / 2.2)).collect());
    CURVE[(light.clamp(0.0, 1.0) * 4096.0) as usize]
}

/// Un point du sol à tant de mètres, dans la direction `azimuth` : zéro vers −Z, croissant vers +X.
fn place(azimuth: f32, distance: f32) -> Vec3 {
    Vec3::new(azimuth.sin(), 0.0, -azimuth.cos()) * distance
}

/// La droite de qui regarde dans la direction `azimuth`.
fn aside(azimuth: f32) -> Vec3 {
    Vec3::new(azimuth.cos(), 0.0, azimuth.sin())
}

fn log_between(rng: &mut Pcg32, from: f32, to: f32) -> f32 {
    rng.random_range(from.ln()..to.ln()).exp()
}

/// La partie d'une face qui est devant la caméra.
fn clip(corners: &[Vec3; 4]) -> Vec<Vec3> {
    let mut kept = Vec::with_capacity(5);
    for (index, corner) in corners.iter().enumerate() {
        let next = corners[(index + 1) % 4];
        if corner.z <= -NEAREST {
            kept.push(*corner);
        }
        if (corner.z <= -NEAREST) != (next.z <= -NEAREST) {
            kept.push(corner.lerp(next, (-NEAREST - corner.z) / (next.z - corner.z)));
        }
    }
    kept
}
