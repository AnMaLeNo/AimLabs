//! La disposition, là où le système la décrit en entier.

use std::time::{Duration, Instant};

use winit::event::KeyEvent;
use winit::keyboard::PhysicalKey;

#[cfg(target_os = "macos")]
use super::mac::Layout;
#[cfg(windows)]
use super::win::Layout;
use super::{Printed, WRITING, is_legible, writing};

/// Temps entre deux regards : la personne ne change pas plus souvent de disposition.
const LOOK_EVERY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Keyboard {
    layout: Option<Layout>,
    looked_at: Option<Instant>,
}

impl Keyboard {
    /// Cette touche vient d'être enfoncée : elle n'apprend rien ici.
    pub fn hear(&mut self, _: &KeyEvent) {}

    /// À chaque image : ce qu'impriment les touches, à l'ouverture puis quand la personne change de disposition.
    pub fn news(&mut self) -> Option<Printed> {
        if self.looked_at.is_some_and(|looked_at| looked_at.elapsed() < LOOK_EVERY) {
            return None;
        }
        let first = self.looked_at.replace(Instant::now()).is_none();
        let layout = Layout::current();
        if !first && layout == self.layout {
            return None;
        }
        self.layout = layout;
        Some(self.layout.as_ref().map_or_else(Printed::new, printed))
    }
}

fn printed(layout: &Layout) -> Printed {
    let read = |key| Some((writing(PhysicalKey::Code(key))?, layout.character(key).filter(|text| is_legible(text))?));
    WRITING.into_iter().filter_map(read).collect()
}
