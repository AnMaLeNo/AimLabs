//! Les gestes d'une arme et des bras qui la tiennent : lequel se joue, et où il en est.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use aimlabs_assets::Error;
use aimlabs_assets::catalog::{self, Catalog, Held, Motion};
use aimlabs_assets::glb::Glb;

use crate::model::clip::Clip;
use crate::model::rig::{Bound, Rig};
use crate::picture::Gesture;

/// L'attente, la prise en main, l'inspection, puis chaque façon de tirer, et le rechargement s'il y en a un.
pub(crate) struct Gestures {
    all: Vec<WeaponGesture>,
    /// Combien de façons de tirer : un couteau en enchaîne plusieurs.
    strikes: usize,
}

/// Les deux clips d'un geste. Celui de l'arme est accordé à son squelette ; les bras, eux, peuvent être ceux de n'importe
/// qui.
pub(crate) struct WeaponGesture {
    pub motion: Motion,
    pub arms: Clip,
    pub weapon: Bound,
}

impl Gestures {
    /// Lit les animations de cette arme, dont `rig` est le squelette.
    pub fn read(catalog: &Catalog, held: &Held, rig: &Rig) -> Result<Self, Error> {
        let mut files = HashMap::new();
        let mut clip = |clip: &catalog::Clip| {
            let file = match files.entry(clip.file.clone()) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(place) => place.insert(Glb::open(catalog.path(&clip.file))?),
            };
            Ok(Clip::new(file.keys(&clip.name)?))
        };
        let motions = [&held.idle, &held.equip, &held.inspect].into_iter().chain(&held.fire).chain(&held.reload);
        let all = motions.map(|motion| {
            let (arms, weapon) = (clip(&motion.arms)?, clip(&motion.weapon)?);
            Ok(WeaponGesture { motion: motion.clone(), arms, weapon: Bound::new(rig, weapon) })
        });
        Ok(Self { all: all.collect::<Result<_, Error>>()?, strikes: held.fire.len() })
    }

    pub fn all(&self) -> &[WeaponGesture] {
        &self.all
    }

    /// Le numéro du geste en cours et depuis combien de secondes il l'est, `since` secondes après le début de `gesture`. Un
    /// geste fini, ou que cette arme n'a pas, laisse place à l'attente, qui tourne en boucle. `strike` choisit parmi les
    /// façons de tirer.
    pub fn playing(&self, gesture: Gesture, since: f32, strike: usize) -> (usize, f32) {
        let index = match gesture {
            Gesture::Equip => 1,
            Gesture::Inspect => 2,
            Gesture::Fire if self.strikes > 0 => 3 + strike % self.strikes,
            Gesture::Reload => 3 + self.strikes,
            Gesture::Idle | Gesture::Fire => 0,
        };
        let lasts = if index == 0 { 0.0 } else { self.all.get(index).map_or(0.0, |gesture| gesture.motion.seconds) };
        if since < lasts {
            return (index, since);
        }
        let lap = self.all[0].motion.seconds;
        (0, if lap > 0.0 { (since - lasts) % lap } else { 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use aimlabs_assets::catalog::first_person;

    use super::*;
    use crate::model::assembly::assemble;

    fn catalog() -> Catalog {
        Catalog::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka")).expect("le catalogue du dépôt")
    }

    fn gestures(catalog: &Catalog, weapon: &str) -> Gestures {
        let weapon = &catalog.weapons[weapon];
        let glb = Glb::open(catalog.path(&weapon.model.file)).expect("le modèle de l'arme");
        let rig = assemble(catalog, &glb, &weapon.model, &[], &[]).expect("une arme entière").rig;
        Gestures::read(catalog, weapon.held.as_ref().expect("une arme qui se tient"), &rig).expect("ses gestes")
    }

    #[test]
    fn a_gesture_plays_once_then_the_weapon_waits() {
        let catalog = catalog();
        let (vandal, held) = (gestures(&catalog, "vandal"), catalog.weapons["vandal"].held.clone().unwrap());
        let reload = held.reload.unwrap().seconds;
        let (index, seconds) = vandal.playing(Gesture::Reload, reload - 0.01, 0);
        assert_eq!((vandal.all()[index].motion.seconds, seconds), (reload, reload - 0.01));
        assert_eq!(vandal.playing(Gesture::Reload, reload + 0.01, 0).0, 0, "fini");
        let (index, seconds) = vandal.playing(Gesture::Idle, 10.25 * held.idle.seconds, 0);
        assert!(index == 0 && (seconds - 0.25 * held.idle.seconds).abs() < 1e-3, "l'attente recommence : {seconds}");
    }

    #[test]
    fn a_knife_chains_its_strikes_and_never_reloads() {
        let knife = gestures(&catalog(), "melee");
        let seen: Vec<usize> = (0..4).map(|strike| knife.playing(Gesture::Fire, 0.1, strike).0).collect();
        assert!(seen[0] != seen[1] && seen[1] != seen[2] && seen[2] != seen[0] && seen[3] == seen[0], "{seen:?}");
        assert_eq!(knife.playing(Gesture::Reload, 0.1, 0).0, 0);
    }

    /// À la vitesse du catalogue, un clip finit avec son geste, ou avant.
    #[test]
    fn every_clip_fits_in_its_gesture() {
        let catalog = catalog();
        for (id, _) in catalog.weapons.iter().filter(|(_, weapon)| weapon.held.is_some()) {
            for (index, WeaponGesture { motion, arms, weapon }) in gestures(&catalog, id).all().iter().enumerate() {
                for (clip, speed) in [(arms, motion.arms.speed), (&weapon.clip, motion.weapon.speed)] {
                    let lasts = clip.seconds / speed;
                    assert!(
                        lasts < motion.seconds + 0.02,
                        "{id}, geste {index} : {lasts} s au lieu de {}",
                        motion.seconds
                    );
                }
            }
        }
    }

    /// Les clips des bras sont faits pour ceux d'un autre : chacun y retrouve ses os, et de quoi tenir l'arme.
    #[test]
    fn any_arms_can_hold_any_weapon() {
        let catalog = catalog();
        let weapons = ["classic", "melee", "odin", "vandal"].map(|weapon| gestures(&catalog, weapon));
        for (id, agent) in &catalog.agents {
            let glb = Glb::open(catalog.path(&agent.arms.file)).unwrap();
            let wanted = [first_person::CAMERA_BONE, first_person::WEAPON_BONE];
            let rig = assemble(&catalog, &glb, &agent.arms, &[], &wanted).unwrap().rig;
            for bone in wanted {
                assert!(rig.node(bone).is_some(), "{id} n'a pas l'os « {bone} »");
            }
            for weapon in &weapons {
                let equip = &weapon.all()[weapon.playing(Gesture::Equip, 0.0, 0).0];
                let moving = rig.bind(&equip.arms).moving();
                assert!(moving > 45, "{id} ne bouge que {moving} os pour « {} »", equip.motion.arms.name);
            }
        }
    }
}
