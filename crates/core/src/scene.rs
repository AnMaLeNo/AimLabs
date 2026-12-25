//! Ce que le joueur a devant lui : le sol, des murs, des cibles. Ici se décide ce qu'un rayon rencontre et ce qui se voit.

use std::sync::Arc;

use glam::{Quat, Vec2, Vec3};

use crate::bot::{ImageGeometry, Truth, TruthTarget};
use crate::hit::{FULL_HEALTH, Zone};
use crate::motion::Motion;
use crate::shape::Shape;
use crate::view::View;

/// Portée d'une balle, en mètres.
pub(crate) const RANGE: f32 = 500.0;

/// Durées de la chute d'une cible abattue, en secondes : elle bascule, attend, puis s'enfonce.
const TILT: f64 = 0.35;
const LIE: f64 = 1.0;
const SINK: f64 = 2.0;
const SINK_DEPTH: f32 = 0.6;

/// Un mur : une boîte alignée sur les axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub center: Vec3,
    pub size: Vec3,
}

/// Un personnage qu'on peut toucher.
#[derive(Debug, Clone)]
pub struct Target {
    pub agent: String,
    /// Ses pieds.
    pub position: Vec3,
    /// En radians ; à zéro elle est tournée vers +Z, donc vers le départ du joueur.
    pub yaw: f32,
    /// Fausse, elle ne se voit pas et ne se touche pas.
    pub shown: bool,
    pub alive: bool,
    pub health: i32,
    /// Bascule en arrière d'une cible abattue, en radians : 0 debout, π/2 couchée.
    pub tilt: f32,
    /// Enfoncement d'une cible abattue dans le sol, en mètres.
    pub sink: f32,
    pub last_hit: Option<LastHit>,
    pub(crate) shape: Arc<Shape>,
    pub(crate) motion: Motion,
    /// Elle reste tournée vers le départ du joueur ; sinon elle regarde droit devant elle.
    pub(crate) faces_start: bool,
    /// Une cible d'épreuve ne meurt pas : chaque essai voit la même chose.
    pub(crate) mortal: bool,
    pub(crate) down: Option<Down>,
}

/// La dernière balle reçue par une cible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastHit {
    pub at: f64,
    pub zone: Zone,
    pub point: Vec3,
}

/// Une cible abattue : depuis quand, et quand elle se relève.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Down {
    pub since: f64,
    pub until: f64,
}

/// Ce qu'une balle a rencontré.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Target {
        index: usize,
        zone: Zone,
    },
    /// Un mur ou le sol ; `normal` en sort.
    Scenery {
        normal: Vec3,
    },
    Nothing,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Scene {
    pub walls: Vec<Wall>,
    pub targets: Vec<Target>,
}

impl Target {
    pub(crate) fn new(agent: &str, shape: Arc<Shape>, motion: Motion) -> Self {
        Self {
            agent: agent.to_owned(),
            position: Vec3::ZERO,
            yaw: 0.0,
            shown: true,
            alive: true,
            health: FULL_HEALTH,
            tilt: 0.0,
            sink: 0.0,
            last_hit: None,
            shape,
            motion,
            faces_start: true,
            mortal: true,
            down: None,
        }
    }

    /// La met où elle est à cet instant. Abattue, elle reste où elle est tombée ; relevée, elle est là où son trajet
    /// l'aurait menée.
    pub(crate) fn place(&mut self, now: f64) {
        self.position = self.motion.at(self.down.map_or(now, |down| down.since));
        self.yaw = if self.faces_start { (-self.position.x).atan2(-self.position.z) } else { 0.0 };
        if let Some(down) = self.down {
            let fallen = ((now - down.since) / TILT).clamp(0.0, 1.0) as f32;
            self.tilt = fallen * fallen * std::f32::consts::FRAC_PI_2;
            self.sink = ((now - down.since - LIE) / SINK).clamp(0.0, 1.0) as f32 * SINK_DEPTH;
        }
    }

    pub(crate) fn stand_up(&mut self) {
        self.down = None;
        self.alive = true;
        self.health = FULL_HEALTH;
        self.tilt = 0.0;
        self.sink = 0.0;
        self.last_hit = None;
    }

    /// Un point de sa forme, dans le monde.
    pub(crate) fn to_world(&self, point: Vec3) -> Vec3 {
        self.position + Quat::from_rotation_y(self.yaw) * point
    }

    pub(crate) fn touchable(&self) -> bool {
        self.shown && self.alive
    }

    pub(crate) fn ray(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Zone)> {
        let to_local = Quat::from_rotation_y(-self.yaw);
        self.shape.ray(to_local * (origin - self.position), to_local * direction)
    }
}

impl Wall {
    fn half(&self) -> Vec3 {
        self.size / 2.0
    }

    /// Distance d'entrée d'un rayon dans la boîte et normale de la face touchée.
    fn ray(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Vec3)> {
        let near_side = -direction.signum() * self.half();
        let enter = (self.center + near_side - origin) / direction;
        let leave = (self.center - near_side - origin) / direction;
        let axis = enter.max_position();
        let distance = enter[axis];
        (distance >= 0.0 && distance <= leave.min_element())
            .then(|| (distance, Vec3::AXES[axis] * -direction[axis].signum()))
    }
}

impl Scene {
    pub fn place(&mut self, now: f64) {
        for target in &mut self.targets {
            target.place(now);
        }
    }

    /// La cible sous le réticule et la partie du corps, si rien n'est devant.
    pub fn under(&self, view: View) -> Option<(usize, Zone)> {
        match self.trace(view.eye, view.forward()).1 {
            Hit::Target { index, zone } => Some((index, zone)),
            _ => None,
        }
    }

    /// Le premier obstacle d'un rayon : sa distance et ce que c'est.
    pub fn trace(&self, origin: Vec3, direction: Vec3) -> (f32, Hit) {
        let mut nearest = RANGE;
        let mut hit = Hit::Nothing;
        if direction.y < 0.0 {
            let ground = -origin.y / direction.y;
            if ground < nearest {
                (nearest, hit) = (ground, Hit::Scenery { normal: Vec3::Y });
            }
        }
        for wall in &self.walls {
            if let Some((distance, normal)) = wall.ray(origin, direction).filter(|(distance, _)| *distance < nearest) {
                (nearest, hit) = (distance, Hit::Scenery { normal });
            }
        }
        for (index, target) in self.targets.iter().enumerate().filter(|(_, target)| target.touchable()) {
            if let Some((distance, zone)) = target.ray(origin, direction).filter(|(distance, _)| *distance < nearest) {
                (nearest, hit) = (distance, Hit::Target { index, zone });
            }
        }
        (nearest, hit)
    }

    /// Rien ne cache ce point de cette cible à cet œil. Son propre corps ne compte pas : de face comme de dos, une cible
    /// à découvert est tout entière en vue.
    fn clear(&self, eye: Vec3, point: Vec3, own: usize) -> bool {
        let way = point - eye;
        self.walls.iter().all(|wall| wall.ray(eye, way).is_none_or(|(part, _)| part >= 1.0))
            && self
                .targets
                .iter()
                .enumerate()
                .filter(|(index, other)| *index != own && other.touchable() && may_hide(other, eye, way))
                .all(|(_, other)| other.ray(eye, way).is_none_or(|(part, _)| part >= 1.0))
    }

    /// Un seul mur cache toute la cible. L'ombre d'une boîte est convexe : si les coins de celle qui contient le corps y
    /// sont, le corps y est.
    fn behind_one_wall(&self, target: &Target, eye: Vec3) -> bool {
        self.walls.iter().any(|wall| {
            target.shape.corners().iter().all(|corner| {
                let way = target.to_world(*corner) - eye;
                wall.ray(eye, way).is_some_and(|(part, _)| part < 1.0)
            })
        })
    }

    /// Part de cette cible que rien ne cache, de 0 à 1.
    pub fn visible_share(&self, index: usize, eye: Vec3) -> f32 {
        let target = &self.targets[index];
        if self.behind_one_wall(target, eye) {
            return 0.0;
        }
        let points = target.shape.surface();
        let clear = points.iter().filter(|point| self.clear(eye, target.to_world(**point), index)).count();
        clear as f32 / points.len().max(1) as f32
    }

    /// Un point au moins de cette cible est à l'écran et en vue. `screen` : la tangente des demi-champs, en largeur et en
    /// hauteur.
    pub fn in_sight(&self, index: usize, view: View, screen: Vec2) -> bool {
        let target = &self.targets[index];
        let to_camera = view.rotation().inverse();
        target.touchable()
            && !self.behind_one_wall(target, view.eye)
            && target.shape.outline().iter().chain(target.shape.surface()).any(|point| {
                let point = target.to_world(*point);
                let seen = to_camera * (point - view.eye);
                seen.z < 0.0
                    && seen.x.abs() <= -seen.z * screen.x
                    && seen.y.abs() <= -seen.z * screen.y
                    && self.clear(view.eye, point, index)
            })
    }
}

impl Scene {
    /// Où sont les cibles sur cette image.
    pub fn truth(&self, view: View, image: ImageGeometry) -> Truth {
        let targets =
            self.targets.iter().enumerate().filter(|(_, target)| target.touchable()).filter_map(|(index, target)| {
                let body = target.on_image(target.shape.outline(), view, image)?;
                let [x, y, width, height] = body;
                let inside = x < image.width as f32 && y < image.height as f32 && x + width > 0.0 && y + height > 0.0;
                inside.then(|| TruthTarget {
                    body,
                    head: target.on_image(target.shape.head_outline(), view, image).unwrap_or_default(),
                    distance: target.position.with_y(view.eye.y).distance(view.eye),
                    visible: self.visible_share(index, view.eye),
                })
            });
        Truth { on_target: self.under(view).map(|(_, zone)| zone), targets: targets.collect() }
    }
}

impl Target {
    /// Le rectangle (x, y, largeur, hauteur) qui contient ces points de sa forme. Rien s'ils sont derrière la caméra.
    fn on_image(&self, points: &[Vec3], view: View, image: ImageGeometry) -> Option<[f32; 4]> {
        let to_camera = view.rotation().inverse();
        let seen = points
            .iter()
            .map(|point| to_camera * (self.to_world(*point) - view.eye))
            .filter(|point| point.z < 0.0)
            .map(|point| image.project(point));
        let (low, high) =
            seen.fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(low, high), point| (low.min(point), high.max(point)));
        (low.x <= high.x).then_some([low.x, low.y, high.x - low.x, high.y - low.y])
    }
}

/// Un test grossier : cette cible est assez près de la ligne pour la couper.
fn may_hide(other: &Target, eye: Vec3, way: Vec3) -> bool {
    let to_other = (other.position - eye).with_y(0.0);
    let flat = way.with_y(0.0);
    let along = (to_other.dot(flat) / flat.length_squared()).clamp(0.0, 1.0);
    let reach = other.shape.reach();
    to_other.distance_squared(flat * along) <= reach * reach
}
