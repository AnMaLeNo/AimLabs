//! Le corps du joueur : sa marche, son regard, le recul de son arme.
//!
//! Chaque durée s'intègre par sa solution exacte (vitesse qui rejoint celle voulue, chute libre) : le résultat ne dépend
//! pas de la façon dont le temps est découpé.

use glam::{DVec2, DVec3, Vec2, Vec3};

use crate::scene::Wall;
use crate::sim::Held;
use crate::view::View;

const WALK_SPEED: f64 = 6.0;
const SPRINT_SPEED: f64 = 9.5;
/// Part de l'écart à la vitesse voulue comblée par seconde, au sol et en l'air.
const GROUND_GRIP: f64 = 12.0;
const AIR_GRIP: f64 = 2.5;
const JUMP_SPEED: f64 = 5.0;
const GRAVITY: f64 = 9.8;
const RADIUS: f64 = 0.35;
pub(crate) const EYE_HEIGHT: f32 = 1.65;

const STEEPEST: f64 = 89.0_f64.to_radians();
const RECOIL: f64 = 0.35_f64.to_radians();
/// Radians de recul rattrapés par seconde.
const RECOVERY: f64 = 6.0_f64.to_radians();

/// Ce que le joueur peut bouger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Stance {
    #[default]
    Free,
    /// Il reste au départ et tourne la vue.
    Standing,
    /// La vue elle-même est figée : ni la souris, ni un programme, ni le recul ne la bougent.
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Player {
    pub stance: Stance,
    /// Les touches de déplacement tenues.
    pub keys: Held,
    /// Rotation en cours, en radians par seconde : lacet, tangage.
    pub turning: DVec2,
    feet: DVec3,
    velocity: DVec3,
    yaw: f64,
    /// Sans le recul.
    pitch: f64,
    /// Ce que le recul a levé et que la main n'a pas encore rattrapé.
    recoil: f64,
}

impl Player {
    pub fn view(&self) -> View {
        let pitch = (self.pitch + self.recoil).clamp(-STEEPEST, STEEPEST);
        View::new(self.feet.as_vec3() + Vec3::Y * EYE_HEIGHT, self.yaw as f32, pitch as f32)
    }

    /// Où vise la main, sans le recul de l'arme, en degrés : lacet, tangage.
    pub fn aim_degrees(&self) -> [f32; 2] {
        [self.yaw.to_degrees() as f32, self.pitch.to_degrees() as f32]
    }

    /// Tourne tout de suite, en radians : lacet, tangage.
    pub fn turn(&mut self, by: DVec2) {
        if self.stance != Stance::Locked {
            self.yaw = wrapped(self.yaw + by.x);
            self.pitch = (self.pitch + by.y).clamp(-STEEPEST, STEEPEST);
        }
    }

    /// Met le réticule dans cette direction ; le recul en cours continue de se rattraper.
    pub fn look(&mut self, yaw: f64, pitch: f64) {
        self.turn(DVec2::new(wrapped(yaw - self.yaw), pitch - self.pitch - self.recoil));
    }

    /// Ramène au départ, la vue dans cette direction, sans élan ni recul.
    pub fn start(&mut self, stance: Stance, yaw: f64, pitch: f64) {
        *self = Self { stance, yaw, pitch, keys: self.keys, turning: self.turning, ..Self::default() };
    }

    pub fn kick(&mut self) {
        if self.stance != Stance::Locked {
            self.recoil += RECOIL;
        }
    }

    pub fn jump(&mut self) {
        if self.stance == Stance::Free && !self.airborne() {
            self.velocity.y = JUMP_SPEED;
        }
    }

    fn airborne(&self) -> bool {
        self.feet.y > 0.0 || self.velocity.y > 0.0
    }

    pub fn advance(&mut self, seconds: f64, walls: &[Wall]) {
        let before = self.yaw;
        self.turn(self.turning * seconds);
        self.recoil = (self.recoil - RECOVERY * seconds).max(0.0);
        if self.stance == Stance::Free {
            self.walk(before + self.turning.x * seconds / 2.0, seconds);
            for wall in walls {
                self.stay_out_of(wall);
            }
        }
    }

    fn walk(&mut self, yaw: f64, seconds: f64) {
        let wanted = self.wanted_velocity(yaw);
        let mut left = seconds;
        while left > 0.0 {
            let airborne = self.airborne();
            if !airborne {
                (self.feet.y, self.velocity.y) = (0.0, 0.0);
            }
            let up = self.velocity.y;
            let landing = (up + (up * up + 2.0 * GRAVITY * self.feet.y).sqrt()) / GRAVITY;
            let span = if airborne { landing.min(left) } else { left };

            let grip = if airborne { AIR_GRIP } else { GROUND_GRIP };
            let fading = (-grip * span).exp();
            let excess = self.velocity.with_y(0.0) - wanted;
            self.feet += wanted * span + excess * (1.0 - fading) / grip;
            self.velocity = (wanted + excess * fading).with_y(up);
            if airborne {
                self.feet.y += up * span - GRAVITY * span * span / 2.0;
                self.velocity.y = if span < landing { up - GRAVITY * span } else { 0.0 };
            }
            left -= span;
        }
    }

    fn wanted_velocity(&self, yaw: f64) -> DVec3 {
        let axis = |plus: bool, minus: bool| f64::from(i8::from(plus) - i8::from(minus));
        let keys = &self.keys;
        let asked = DVec3::new(axis(keys.right, keys.left), 0.0, axis(keys.back, keys.forward));
        let sprinting = keys.sprint && asked.z < 0.0;
        glam::DQuat::from_rotation_y(yaw)
            * asked.normalize_or_zero()
            * if sprinting { SPRINT_SPEED } else { WALK_SPEED }
    }

    /// Un mur est plus haut qu'un saut : seul compte son rectangle au sol.
    fn stay_out_of(&mut self, wall: &Wall) {
        let half = wall.size.as_dvec3() / 2.0;
        let from_center = (self.feet - wall.center.as_dvec3()).with_y(0.0);
        let nearest = from_center.clamp(-half, half).with_y(0.0);
        let gap = from_center - nearest;
        let (outward, depth) = if gap == DVec3::ZERO {
            // Au milieu du mur : on sort par la face la plus proche.
            let through = half - from_center.abs();
            let axis = if through.x < through.z { DVec3::X } else { DVec3::Z };
            (axis * from_center.dot(axis).signum(), through.dot(axis) + RADIUS)
        } else {
            (gap.normalize(), RADIUS - gap.length())
        };
        if depth > 0.0 {
            self.feet += outward * depth;
            self.velocity -= outward * self.velocity.dot(outward).min(0.0);
        }
    }
}

/// Des points de souris (vers la droite, vers le bas) à une rotation (lacet, tangage), en radians.
pub(crate) fn counts_to_turn(counts: Vec2, degrees_per_count: f32) -> DVec2 {
    -counts.as_dvec2() * f64::from(degrees_per_count).to_radians()
}

/// L'angle ramené entre −π et π.
pub(crate) fn wrapped(angle: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    angle - turn * (angle / turn).round()
}
