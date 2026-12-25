//! La disposition que Windows décrit. D'après la documentation de Microsoft : pas encore essayé.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx,
};
use windows_sys::Win32::UI::TextServices::HKL;
use winit::keyboard::KeyCode;
use winit::platform::scancode::PhysicalKeyExtScancode;

#[derive(PartialEq)]
pub struct Layout(HKL);

impl Layout {
    /// Celle que la personne a choisie.
    pub fn current() -> Option<Self> {
        // SAFETY : une question sans effet. Zéro : le fil qui la pose, celui de la fenêtre.
        let layout = unsafe { GetKeyboardLayout(0) };
        (layout != 0).then_some(Self(layout))
    }

    /// Ce que cette touche écrit seule.
    pub fn character(&self, key: KeyCode) -> Option<String> {
        // L'accent qu'une touche morte tient en attente reste à la personne qui le tape (depuis Windows 10, version 1607).
        const LEAVE_ALONE: u32 = 1 << 2;
        let key = key.to_scancode()?;
        let (mut text, nothing_held) = ([0; 8], [0; 256]);
        // SAFETY : les 256 touches que demande Windows, et la place annoncée pour le texte.
        let length = unsafe {
            let meaning = MapVirtualKeyExW(key, MAPVK_VSC_TO_VK_EX, self.0);
            ToUnicodeEx(meaning, key, nothing_held.as_ptr(), text.as_mut_ptr(), text.len() as i32, LEAVE_ALONE, self.0)
        };
        // Négatif pour une touche morte, dont l'accent est écrit quand même.
        String::from_utf16(text.get(..length.unsigned_abs() as usize)?).ok()
    }
}
