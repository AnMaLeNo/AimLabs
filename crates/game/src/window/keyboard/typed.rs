//! La disposition sous Linux, apprise des touches qu'on frappe.

use winit::event::KeyEvent;
use winit::keyboard::Key;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use super::{Printed, is_legible, writing};

#[derive(Default)]
pub struct Keyboard {
    printed: Printed,
    /// On vient d'en apprendre.
    learned: bool,
}

impl Keyboard {
    /// Cette touche vient d'être enfoncée.
    pub fn hear(&mut self, event: &KeyEvent) {
        if let (Some(key), Key::Character(text)) = (writing(event.physical_key), event.key_without_modifiers()) {
            self.learn(key, &text);
        }
    }

    /// À chaque image : ce qu'impriment les touches, si on vient de l'apprendre.
    pub fn news(&mut self) -> Option<Printed> {
        std::mem::take(&mut self.learned).then(|| self.printed.clone())
    }

    fn learn(&mut self, key: String, text: &str) {
        let known = self.printed.get(&key).map(String::as_str);
        if known == Some(text) || !is_legible(text) {
            return;
        }
        // Elle n'écrit plus la même chose : la personne a changé de disposition, et tout le reste est à réapprendre.
        if known.is_some() {
            self.printed.clear();
        }
        self.printed.insert(key, text.to_owned());
        self.learned = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printed<const N: usize>(keys: [(&str, &str); N]) -> Option<Printed> {
        Some(keys.map(|(key, text)| (key.to_owned(), text.to_owned())).into())
    }

    #[test]
    fn a_layout_is_learned_key_by_key_and_forgotten_when_it_changes() {
        let mut keyboard = Keyboard::default();
        assert_eq!(keyboard.news(), None);
        keyboard.learn("KeyW".into(), "z");
        keyboard.learn("KeyA".into(), "q");
        assert_eq!(keyboard.news(), printed([("KeyA", "q"), ("KeyW", "z")]));
        keyboard.learn("KeyW".into(), "z");
        keyboard.learn("KeyE".into(), "");
        assert_eq!(keyboard.news(), None, "rien de nouveau");
        keyboard.learn("KeyW".into(), "w");
        assert_eq!(keyboard.news(), printed([("KeyW", "w")]), "« q » était de l'ancienne disposition");
    }
}
