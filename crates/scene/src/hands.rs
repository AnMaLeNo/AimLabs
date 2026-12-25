//! Les bras et l'arme du joueur : quel geste ils font, et comment ils tiennent dans son champ de vision.

use std::sync::Arc;

use aimlabs_assets::catalog::first_person::{CAMERA_ROTATION, FIELD_OF_VIEW};
use glam::{Affine3A, Mat4, Vec3};

use crate::library::{Arms, HeldWeapon, WeaponGesture};
use crate::model::Model;
use crate::model::rig::Binding;
use crate::picture::Gesture;
use crate::render::frame::Camera;

/// Les bras sont dessinés dix fois plus près de l'œil, et dix fois plus petits : à l'écran rien ne change, mais le bout d'un
/// fusil n'entre jamais dans un mur que le joueur touche.
const SHRINK: f32 = 0.1;

/// Ce que subissent les bras dans le repère de la vue pour paraître filmés avec leur propre champ. `half_height` : la
/// tangente du demi-champ vertical de la vue.
pub(crate) fn stretch(half_height: f32) -> Mat4 {
    Mat4::from_scale(Vec3::new(widening(half_height), widening(half_height), 1.0) * SHRINK)
}

/// De combien un point des bras s'écarte du milieu de l'image en passant de leur champ à celui de la vue.
fn widening(half_height: f32) -> f32 {
    half_height / (FIELD_OF_VIEW.to_radians() / 2.0).tan()
}

/// Des bras et une arme, leurs squelettes accordés.
pub(crate) struct Grip {
    arms: Arc<Arms>,
    weapon: Arc<HeldWeapon>,
    /// Pour chaque geste de l'arme, les os de ces bras que visent ses pistes.
    bindings: Vec<Binding>,
}

/// Les mains à un instant, dans le repère du monde.
pub(crate) struct Pose {
    /// Les bras puis l'arme : leurs os, leur place, et si leurs pièces de rechange se voient.
    pub models: [(Arc<Model>, Vec<Affine3A>, Affine3A, bool); 2],
    /// Le bout du canon, là où il paraît être dans le champ de la vue.
    pub muzzle: Option<Vec3>,
}

impl Grip {
    pub fn new(arms: Arc<Arms>, weapon: Arc<HeldWeapon>) -> Self {
        let bindings = weapon.gestures().map(|gesture| arms.model.rig.bind(&gesture.arms)).collect();
        Self { arms, weapon, bindings }
    }

    /// Les mains `since` secondes après le début de ce geste.
    pub fn pose(&self, gesture: Gesture, since: f32, strikes: usize, camera: &Camera) -> Pose {
        let Self { arms, weapon, bindings } = self;
        let (index, seconds) = weapon.playing(gesture, since, strikes);
        let gesture = weapon.gesture(index);

        let rig = &arms.model.rig;
        let pose = rig.pose(Some((&gesture.arms, &bindings[index])), seconds * gesture.motion.arms.speed);
        let arms_joints = rig.carry(&pose).collect();
        // L'œil est sur l'os de la caméra : c'est lui qui place les bras dans le monde.
        let eye = Affine3A::from_rotation_translation(camera.rotation, camera.eye);
        let arms_placement = eye * (pose.0[arms.eye] * Affine3A::from_quat(CAMERA_ROTATION)).inverse();
        let weapon_placement = arms_placement * pose.0[arms.grip] * Affine3A::from_quat(weapon.rotation);

        let rig = &weapon.model.rig;
        let clip = &gesture.weapon;
        let pose = rig.pose(Some((&clip.clip, &clip.binding)), seconds * gesture.motion.weapon.speed);
        let muzzle = weapon.muzzle.map(|muzzle| {
            let seen = eye.inverse().transform_point3((weapon_placement * pose.0[muzzle]).translation.into());
            let wide = widening(camera.half_field.y);
            eye.transform_point3(seen * Vec3::new(wide, wide, 1.0))
        });
        let weapon_joints = rig.carry(&pose).collect();
        let models = [
            (arms.model.clone(), arms_joints, arms_placement, false),
            (weapon.model.clone(), weapon_joints, weapon_placement, gesture.motion.spares),
        ];
        Pose { models, muzzle }
    }
}

impl HeldWeapon {
    fn gesture(&self, index: usize) -> &WeaponGesture {
        self.gestures().nth(index).unwrap_or(&self.idle)
    }

    /// Le numéro du geste en cours et depuis combien de secondes il l'est, `since` secondes après le début de `gesture`. Un
    /// geste fini, ou que cette arme n'a pas, laisse place à l'attente.
    fn playing(&self, gesture: Gesture, since: f32, strikes: usize) -> (usize, f32) {
        let index = self.index(gesture, strikes);
        let lasts = if index == 0 { 0.0 } else { self.gesture(index).motion.seconds };
        if since < lasts {
            return (index, since);
        }
        let lap = self.idle.motion.seconds;
        (0, if lap > 0.0 { (since - lasts) % lap } else { 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec2};

    use super::*;

    /// Étirés dans le champ de la vue, les bras tombent sur l'écran là où leur propre champ les aurait mis.
    #[test]
    fn stretched_arms_look_as_if_filmed_with_their_own_lens() {
        let view = |degrees: f32| {
            let half_height = (degrees / 2.0).to_radians().tan();
            Camera { eye: Vec3::ZERO, rotation: Quat::IDENTITY, half_field: Vec2::new(16.0 / 9.0, 1.0) * half_height }
        };
        let (wide, own) = (view(75.0), view(FIELD_OF_VIEW));
        for point in [Vec3::new(0.12, -0.2, -0.45), Vec3::new(-0.3, 0.1, -0.9), Vec3::new(0.0, 0.0, -1.3)] {
            let expected = own.clip_from_view().project_point3(point);
            let stretched = stretch(wide.half_field.y).transform_point3(point);
            let seen = wide.clip_from_view().project_point3(stretched);
            assert!(seen.truncate().distance(expected.truncate()) < 1e-5, "{point} : {seen} au lieu de {expected}");
            assert!(-stretched.z < 0.2, "assez près de l'œil pour ne jamais entrer dans un mur : {stretched}");
        }
    }
}
