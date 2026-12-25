//! Les touches et les boutons, par leur nom du web : leur place sur le clavier, pas la lettre imprimée dessus.

use winit::event::MouseButton;
use winit::keyboard::{KeyCode, PhysicalKey};

pub const ESCAPE: &str = "Escape";

/// winit nomme les places du clavier comme le web, sauf la touche du système.
pub fn key_name(key: PhysicalKey) -> Option<String> {
    let PhysicalKey::Code(code) = key else { return None };
    Some(match code {
        KeyCode::SuperLeft => "MetaLeft".into(),
        KeyCode::SuperRight => "MetaRight".into(),
        code => format!("{code:?}"),
    })
}

pub fn button_name(button: MouseButton) -> Option<&'static str> {
    Some(match button {
        MouseButton::Left => "MouseLeft",
        MouseButton::Right => "MouseRight",
        MouseButton::Middle => "MouseMiddle",
        MouseButton::Back => "MouseBack",
        MouseButton::Forward => "MouseForward",
        MouseButton::Other(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use aimlabs_core::settings::Bindings;

    use super::*;

    #[test]
    fn a_key_has_the_name_the_web_gives_it() {
        for (code, name) in [
            (KeyCode::KeyW, "KeyW"),
            (KeyCode::Digit1, "Digit1"),
            (KeyCode::Space, "Space"),
            (KeyCode::CapsLock, "CapsLock"),
            (KeyCode::ShiftLeft, "ShiftLeft"),
            (KeyCode::ControlRight, "ControlRight"),
            (KeyCode::AltLeft, "AltLeft"),
            (KeyCode::SuperLeft, "MetaLeft"),
            (KeyCode::SuperRight, "MetaRight"),
            (KeyCode::ArrowUp, "ArrowUp"),
            (KeyCode::NumpadAdd, "NumpadAdd"),
            (KeyCode::IntlBackslash, "IntlBackslash"),
            (KeyCode::F13, "F13"),
            (KeyCode::Escape, ESCAPE),
        ] {
            assert_eq!(key_name(PhysicalKey::Code(code)).as_deref(), Some(name));
        }
    }

    #[test]
    fn every_default_binding_can_be_pressed() {
        let codes = [
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::Space,
            KeyCode::ShiftLeft,
            KeyCode::KeyR,
            KeyCode::KeyF,
            KeyCode::KeyT,
            KeyCode::CapsLock,
            KeyCode::AltLeft,
        ];
        let buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle].map(button_name);
        let keys = codes.map(|code| key_name(PhysicalKey::Code(code)));
        for name in Bindings::default().0.values().flatten() {
            let known = keys.iter().flatten().any(|key| key == name) || buttons.contains(&Some(name.as_str()));
            assert!(known, "{name}");
        }
    }
}
