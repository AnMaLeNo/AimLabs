//! Ce que font les mains du joueur, d'une image à la suivante.

use aimlabs_core::settings::{Action, Bindings};
use aimlabs_core::sim::{Held, Pressed};
use glam::{DVec2, Vec2};

/// Le clavier et la souris pendant qu'on joue. Ce qui était enfoncé avant de jouer n'existe pas : le clic qui entre dans
/// le jeu ne tire pas, et rien ne reste collé quand l'interface a vu le relâchement à notre place.
#[derive(Debug, Clone, Default)]
pub struct Hands {
    held: Vec<String>,
    pressed: Vec<String>,
    mouse: DVec2,
}

/// Ce qui s'est passé depuis l'image précédente.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Moves {
    pub mouse: Vec2,
    pub held: Held,
    pub pressed: Pressed,
    /// Les touches enfoncées, dans l'ordre : celles d'un programme de visée ne sont pas des actions du jeu.
    pub strokes: Vec<String>,
}

impl Hands {
    pub fn press(&mut self, key: &str) {
        if !self.held.iter().any(|held| held == key) {
            self.held.push(key.to_owned());
            self.pressed.push(key.to_owned());
        }
    }

    pub fn release(&mut self, key: &str) {
        self.held.retain(|held| held != key);
    }

    /// Une touche dont le système ne dit que l'appui.
    pub fn stroke(&mut self, key: &str) {
        self.pressed.push(key.to_owned());
    }

    /// En points de souris, vers la droite et vers le bas.
    pub fn move_mouse(&mut self, right: f64, down: f64) {
        self.mouse += DVec2::new(right, down);
    }

    /// La main passe du jeu à l'interface, ou l'inverse.
    pub fn let_go(&mut self) {
        *self = Self::default();
    }

    pub fn take(&mut self, bindings: &Bindings) -> Moves {
        let bound = |action, keys: &[String]| keys.iter().any(|key| is_bound(bindings, action, key));
        let held = |action| bound(action, &self.held);
        let pressed = |action| bound(action, &self.pressed);
        Moves {
            held: Held {
                forward: held(Action::Forward),
                back: held(Action::Back),
                left: held(Action::Left),
                right: held(Action::Right),
                sprint: held(Action::Sprint),
                fire: held(Action::Fire),
                assist: held(Action::AssistHold),
            },
            pressed: Pressed {
                fire: pressed(Action::Fire),
                jump: pressed(Action::Jump),
                reload: pressed(Action::Reload),
            },
            mouse: std::mem::take(&mut self.mouse).as_vec2(),
            strokes: std::mem::take(&mut self.pressed),
        }
    }
}

pub fn is_bound(bindings: &Bindings, action: Action, key: &str) -> bool {
    bindings.0.get(&action).is_some_and(|keys| keys.iter().any(|bound| bound == key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_acts_by_its_binding_until_it_is_released() {
        let mut bindings = Bindings::default();
        let mut hands = Hands::default();
        hands.press("KeyW");
        hands.press("MouseLeft");
        let moves = hands.take(&bindings);
        assert!(moves.held.forward && moves.held.fire && moves.pressed.fire);
        assert_eq!(moves.strokes, ["KeyW", "MouseLeft"]);

        // Tenue, elle n'est plus un appui ; déliée, elle ne fait plus rien.
        let moves = hands.take(&bindings);
        assert!(moves.held.fire && !moves.pressed.fire && moves.strokes.is_empty());
        bindings.0.insert(Action::Fire, vec!["KeyG".into()]);
        assert!(!hands.take(&bindings).held.fire);
        hands.release("KeyW");
        assert!(!hands.take(&bindings).held.forward);
    }

    #[test]
    fn a_click_shorter_than_an_image_still_counts() {
        let mut hands = Hands::default();
        hands.press("MouseLeft");
        hands.release("MouseLeft");
        let moves = hands.take(&Bindings::default());
        assert!(moves.pressed.fire && !moves.held.fire);
    }

    #[test]
    fn what_was_held_when_the_game_took_over_does_nothing() {
        let mut hands = Hands::default();
        hands.press("MouseLeft");
        hands.move_mouse(30.0, 5.0);
        hands.let_go();
        assert_eq!(hands.take(&Bindings::default()), Moves::default());
        hands.release("MouseLeft");
        hands.press("MouseLeft");
        assert!(hands.take(&Bindings::default()).pressed.fire);
    }

    #[test]
    fn small_moves_add_up() {
        let mut hands = Hands::default();
        for _ in 0..4 {
            hands.move_mouse(0.25, -1.0);
        }
        assert_eq!(hands.take(&Bindings::default()).mouse, Vec2::new(1.0, -4.0));
        assert_eq!(hands.take(&Bindings::default()).mouse, Vec2::ZERO);
    }
}
