//! Ce qu'impriment les touches du clavier de cette machine. Le jeu les connaît par leur place, la personne par la lettre
//! qu'elle y lit.
//!
//! macOS et Windows décrivent toute la disposition choisie : elle se lit à l'ouverture, puis quand la personne en change.
//! Sous Linux, winit la garde pour lui : une touche s'apprend quand on la frappe dans la fenêtre. Ce qu'on ne sait pas ne
//! se dit pas.

#[cfg(any(target_os = "macos", windows))]
mod described;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(any(target_os = "macos", windows)))]
mod typed;
#[cfg(windows)]
mod win;

use std::collections::BTreeMap;

use winit::keyboard::{KeyCode, PhysicalKey};

#[cfg(any(target_os = "macos", windows))]
pub use described::Keyboard;
#[cfg(not(any(target_os = "macos", windows)))]
pub use typed::Keyboard;

use crate::play::key_name;

/// Les touches par leur nom du web, et ce qu'elles écrivent seules.
pub type Printed = BTreeMap<String, String>;

/// Celles qui écrivent, rangée par rangée. Les autres s'appellent pareil sur tous les claviers. Il y manque les deux que
/// seuls les claviers japonais ont de plus : macOS dirait ce qu'elles écrivent, même sur un clavier sans elles.
#[rustfmt::skip]
const WRITING: [KeyCode; 48] = {
    use KeyCode::*;
    [
        Backquote, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus, Equal,
        KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP, BracketLeft, BracketRight,
        KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL, Semicolon, Quote, Backslash,
        IntlBackslash, KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period, Slash,
    ]
};

/// Le nom de cette touche, si elle écrit.
fn writing(key: PhysicalKey) -> Option<String> {
    let writes = matches!(key, PhysicalKey::Code(code) if WRITING.contains(&code));
    if writes { key_name(key) } else { None }
}

/// Il y a quelque chose à lire sur la touche.
fn is_legible(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(|letter| letter.is_control() || letter.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_keys_that_write_are_named() {
        assert_eq!(writing(PhysicalKey::Code(KeyCode::KeyW)).as_deref(), Some("KeyW"));
        assert_eq!(writing(PhysicalKey::Code(KeyCode::IntlBackslash)).as_deref(), Some("IntlBackslash"));
        for key in [KeyCode::Space, KeyCode::Escape, KeyCode::ShiftLeft, KeyCode::Numpad1, KeyCode::F5] {
            assert_eq!(writing(PhysicalKey::Code(key)), None);
        }
        let names: std::collections::BTreeSet<_> = WRITING.map(|key| writing(PhysicalKey::Code(key))).into();
        assert_eq!(names.len(), WRITING.len(), "une touche y est deux fois");
    }

    #[test]
    fn what_cannot_be_read_on_a_key_is_not_told() {
        assert!(is_legible("z") && is_legible("^") && is_legible("ي"));
        assert!(!is_legible("") && !is_legible(" ") && !is_legible("\u{10}"));
    }
}
