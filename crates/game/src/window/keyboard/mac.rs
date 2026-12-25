//! La disposition que macOS décrit : `UCKeyTranslate`, appliquée à la source de saisie courante.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::MainThreadMarker;
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType};
use winit::keyboard::KeyCode;
use winit::platform::scancode::PhysicalKeyExtScancode;

use crate::window::mac::SECTION;

/// La disposition, et le genre du clavier, dont dépendent quelques touches.
#[derive(PartialEq)]
pub struct Layout {
    description: CFRetained<CFData>,
    keyboard: u8,
}

impl Layout {
    /// Celle que la personne a choisie.
    pub fn current() -> Option<Self> {
        // macOS arrête un programme qui le demande d'un autre fil.
        MainThreadMarker::new()?;
        // SAFETY : la source est à nous et se rend d'elle-même ; sa description, qu'elle ne fait que prêter, est retenue.
        unsafe {
            let source = CFRetained::from_raw(TISCopyCurrentKeyboardLayoutInputSource()?);
            let description = TISGetInputSourceProperty(&source, kTISPropertyUnicodeKeyLayoutData)?;
            Some(Self { description: CFRetained::retain(description), keyboard: LMGetKbdType() })
        }
    }

    /// Ce que cette touche écrit seule.
    pub fn character(&self, key: KeyCode) -> Option<String> {
        // La seule que winit ne sait pas désigner.
        let key = if key == KeyCode::IntlBackslash { SECTION.into() } else { key.to_scancode()? };
        // `kUCKeyActionDisplay` et `kUCKeyTranslateNoDeadKeysMask` : de quoi dessiner la touche, accents compris.
        const DISPLAY: u16 = 3;
        const NO_DEAD_KEYS: u32 = 1;
        let (mut text, mut length, mut dead) = ([0; 8], 0, 0);
        // SAFETY : la description est celle d'une disposition, et `text` a la place annoncée.
        let status = unsafe {
            UCKeyTranslate(
                self.description.byte_ptr().cast(),
                key as u16,
                DISPLAY,
                0,
                self.keyboard.into(),
                NO_DEAD_KEYS,
                &mut dead,
                text.len(),
                &mut length,
                text.as_mut_ptr(),
            )
        };
        if status == 0 { String::from_utf16(text.get(..length)?).ok() } else { None }
    }
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;

    fn TISCopyCurrentKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
    /// Cette propriété-ci est un `CFData`.
    fn TISGetInputSourceProperty(source: &CFType, property: &CFString) -> Option<NonNull<CFData>>;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        room: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}
