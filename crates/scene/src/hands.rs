//! Les bras et l'arme du joueur : quel geste ils font, et comment ils tiennent dans son champ de vision.

use std::sync::Arc;

use aimlabs_assets::catalog::first_person::{CAMERA_ROTATION, FIELD_OF_VIEW};
use glam::{Affine3A, Mat4, Vec3};

use crate::library::{Arms, Gesture as Clips, HeldWeapon, Library};
use crate::model::rig::Binding;
use crate::picture::{Gesture, Hands};

/// Les bras sont dessinés dix fois plus près de l'œil, et dix fois plus petits : à l'écran rien ne change, mais le bout d'un
/// fusil n'entre jamais dans un mur que le joueur touche.
const SHRINK: f32 = 0.1;

/// Ce que subissent les bras dans le repère de la vue pour paraître filmés avec leur propre champ, quel que soit celui de la
/// vue (`vertical_fov`, en radians).
pub(crate) fn stretch(vertical_fov: f32) -> Mat4 {
    Mat4::from_scale(Vec3::new(1.0, 1.0, 0.0) * widening(vertical_fov) * SHRINK + Vec3::Z * SHRINK)
}

/// De combien un point des bras s'écarte du milieu de l'image en changeant de champ.
fn widening(vertical_fov: f32) -> f32 {
    (vertical_fov / 2.0).tan() / (FIELD_OF_VIEW.to_radians() / 2.0).tan()
}

/// Ce que les mains font, d'une image à l'autre.
#[derive(Default)]
pub(crate) struct Grasp {
    /// Les bras et l'arme en main, avec l'accord entre les squelettes.
    held: Option<Pair>,
    /// Combien de coups ont été donnés, et quand le dernier a commencé : un couteau en enchaîne plusieurs différents.
    strikes: usize,
    last_strike: Option<f64>,
}

struct Pair {
    arms: Arc<Arms>,
    weapon: Arc<HeldWeapon>,
    /// Pour chaque geste de l'arme, les os de ces bras que visent ses pistes.
    bindings: Vec<Binding>,
}

/// Les mains à un instant, dans le repère du monde.
pub(crate) struct Pose {
    pub arms: Arc<Arms>,
    pub weapon: Arc<HeldWeapon>,
    pub arms_placement: Affine3A,
    pub arms_joints: Vec<Affine3A>,
    pub weapon_placement: Affine3A,
    pub weapon_joints: Vec<Affine3A>,
    /// Les pièces de rechange se voient.
    pub spares: bool,
    /// Le bout du canon, là où il paraît être dans le champ de la vue.
    pub muzzle: Option<Vec3>,
}

impl Grasp {
    /// Les mains telles que les montre une image. Rien si un des deux modèles n'est pas encore là.
    ///
    /// `eye` : le repère de la vue dans le monde.
    pub fn pose(
        &mut self,
        library: &mut Library,
        hands: &Hands,
        now: f64,
        eye: Affine3A,
        vertical_fov: f32,
    ) -> Option<Pose> {
        // Demandés tous les deux avant d'attendre l'un ou l'autre.
        let (arms, weapon) = (library.arms(&hands.agent), library.held_weapon(&hands.weapon));
        let (arms, weapon) = arms.zip(weapon)?;
        if hands.gesture == Gesture::Fire && self.last_strike != Some(hands.since) {
            self.strikes = if self.last_strike.is_some() { self.strikes + 1 } else { 0 };
            self.last_strike = Some(hands.since);
        }
        let held = match self.held.take() {
            Some(pair) if Arc::ptr_eq(&pair.arms, &arms) && Arc::ptr_eq(&pair.weapon, &weapon) => pair,
            _ => {
                let bindings = weapon.gestures().map(|gesture| arms.model.rig.bind(&gesture.arms)).collect();
                Pair { arms, weapon, bindings }
            }
        };
        let Pair { arms, weapon, bindings } = self.held.insert(held);

        let since = (now - hands.since).max(0.0) as f32;
        let (index, seconds) = weapon.playing(hands.gesture, since, self.strikes);
        let gesture = weapon.gestures().nth(index)?;

        let rig = &arms.model.rig;
        let pose = rig.pose(Some((&gesture.arms, &bindings[index])), seconds * gesture.motion.arms.speed);
        let arms_joints = rig.carry(&pose).collect();
        // L'œil est sur l'os de la caméra : c'est lui qui place les bras dans le monde.
        let arms_placement = eye * (pose.0[arms.eye] * Affine3A::from_quat(CAMERA_ROTATION)).inverse();
        let weapon_placement = arms_placement * pose.0[arms.grip] * Affine3A::from_quat(weapon.held.rotation);

        let rig = &weapon.model.rig;
        let clip = &gesture.weapon;
        let pose = rig.pose(Some((&clip.clip, &clip.binding)), seconds * gesture.motion.weapon.speed);
        let muzzle = weapon.muzzle.map(|muzzle| {
            let seen = eye.inverse().transform_point3((weapon_placement * pose.0[muzzle]).translation.into());
            let wide = widening(vertical_fov);
            eye.transform_point3(seen * Vec3::new(wide, wide, 1.0))
        });
        Some(Pose {
            arms: arms.clone(),
            arms_placement,
            arms_joints,
            weapon_placement,
            weapon_joints: rig.carry(&pose).collect(),
            spares: gesture.motion.spares,
            muzzle,
            weapon: weapon.clone(),
        })
    }
}

impl HeldWeapon {
    /// Tous ses gestes, toujours dans le même ordre : attendre, sortir, examiner, recharger, tirer.
    fn gestures(&self) -> impl Iterator<Item = &Clips> {
        [&self.idle, &self.equip, &self.inspect].into_iter().chain(&self.reload).chain(&self.fire)
    }

    /// Le numéro du geste en cours et depuis combien de secondes il l'est, `since` secondes après le début de `gesture`. Un
    /// geste fini, ou que cette arme n'a pas, laisse place à l'attente.
    fn playing(&self, gesture: Gesture, since: f32, strikes: usize) -> (usize, f32) {
        let after_reload = 3 + usize::from(self.reload.is_some());
        let index = match gesture {
            Gesture::Idle => 0,
            Gesture::Equip => 1,
            Gesture::Inspect => 2,
            Gesture::Reload if self.reload.is_some() => 3,
            Gesture::Reload => 0,
            Gesture::Fire => after_reload + strikes % self.fire.len().max(1),
        };
        let lasts = self.gestures().nth(index).filter(|_| index > 0).map_or(0.0, |clips| clips.motion.seconds);
        if since < lasts {
            return (index, since);
        }
        let lap = self.idle.motion.seconds;
        (0, if lap > 0.0 { (since - lasts) % lap } else { 0.0 })
    }
}
