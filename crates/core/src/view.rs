//! La vue du joueur : où est l'œil et où il regarde.

use glam::{EulerRot, Quat, Vec3};

/// Champ vertical de la vue, en degrés. Il ne change jamais : un programme peut compter dessus.
pub const VERTICAL_FOV_DEGREES: f32 = 75.0;

/// La caméra du joueur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub eye: Vec3,
    /// En radians, positif vers la gauche ; à zéro on regarde vers −Z.
    pub yaw: f32,
    /// En radians, positif vers le haut.
    pub pitch: f32,
    /// En radians.
    pub vertical_fov: f32,
}

impl View {
    pub(crate) fn new(eye: Vec3, yaw: f32, pitch: f32) -> Self {
        Self { eye, yaw, pitch, vertical_fov: VERTICAL_FOV_DEGREES.to_radians() }
    }

    /// Du repère de la caméra (X à droite, Y en haut, −Z devant) à celui du monde.
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }

    /// Là où pointe le réticule.
    pub fn forward(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(-sin_yaw * cos_pitch, sin_pitch, -cos_yaw * cos_pitch)
    }

    /// Le lacet et le tangage qui mettraient le réticule sur ce point.
    pub fn angles_to(&self, point: Vec3) -> (f32, f32) {
        angles_of(point - self.eye)
    }
}

/// La focale, en pixels, d'une image de tout l'écran haute de tant de pixels.
pub fn focal(height: u32) -> f32 {
    height as f32 / 2.0 / (VERTICAL_FOV_DEGREES / 2.0).to_radians().tan()
}

/// Le lacet et le tangage de cette direction, en radians.
pub fn angles_of(direction: Vec3) -> (f32, f32) {
    let flat = direction.x.hypot(direction.z);
    ((-direction.x).atan2(-direction.z), direction.y.atan2(flat))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn left_and_up_are_positive() {
        let left = View::new(Vec3::ZERO, FRAC_PI_2, 0.0);
        assert!(left.forward().abs_diff_eq(Vec3::NEG_X, 1e-6));
        let up = View::new(Vec3::ZERO, 0.0, FRAC_PI_2);
        assert!(up.forward().abs_diff_eq(Vec3::Y, 1e-6));
    }

    #[test]
    fn the_rotation_and_the_forward_direction_agree() {
        let view = View::new(Vec3::new(1.0, 1.65, -2.0), 2.4, -0.7);
        assert!(view.rotation().mul_vec3(Vec3::NEG_Z).abs_diff_eq(view.forward(), 1e-6));
        let (yaw, pitch) = view.angles_to(view.eye + 7.0 * view.forward());
        assert!((yaw - view.yaw).abs() < 1e-5 && (pitch - view.pitch).abs() < 1e-5);
    }
}
