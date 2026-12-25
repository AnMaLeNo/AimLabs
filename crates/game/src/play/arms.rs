//! Ce que font les bras du joueur.

use aimlabs_core::settings::Loadout;
use aimlabs_scene::{Gesture, Hands};

#[derive(Debug, Clone, Default)]
pub struct Arms {
    weapon: String,
    gesture: Gesture,
    since: f64,
}

impl Arms {
    pub fn play(&mut self, gesture: Gesture, at: f64) {
        (self.gesture, self.since) = (gesture, at);
    }

    /// Les bras à montrer. Une arme qui n'était pas là se prend en main.
    pub fn holding(&mut self, loadout: &Loadout, now: f64) -> Hands {
        if self.weapon != loadout.weapon {
            self.weapon.clone_from(&loadout.weapon);
            self.play(Gesture::Equip, now);
        }
        Hands { agent: loadout.agent.clone(), weapon: loadout.weapon.clone(), gesture: self.gesture, since: self.since }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_weapon_is_taken_in_hand() {
        let mut arms = Arms::default();
        let mut loadout = Loadout::default();
        assert_eq!(arms.holding(&loadout, 1.0).gesture, Gesture::Equip);
        arms.play(Gesture::Fire, 2.5);
        let hands = arms.holding(&loadout, 3.0);
        assert_eq!((hands.gesture, hands.since), (Gesture::Fire, 2.5));
        loadout.weapon = "vandal".into();
        let hands = arms.holding(&loadout, 4.0);
        assert_eq!((hands.gesture, hands.since), (Gesture::Equip, 4.0));
    }
}
