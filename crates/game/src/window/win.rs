//! Échap pendant que l'interface a le clavier, sous Windows : WebView2 la montre au jeu avant de la donner à la page.
//!
//! Écrit d'après la documentation de Microsoft ; le compilateur l'a relu, personne ne l'a encore essayé.

use std::cell::Cell;
use std::rc::Rc;

use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
};
use wry::{WebView, WebViewExtWindows};

const ESCAPE: u32 = 0x1B;

/// Note chaque appui dans `pressed`. Tenue, la touche n'arrive pas à la page : elle y rouvrirait ce qu'elle vient de fermer.
pub fn watch_escape(web: &WebView, pressed: Rc<Cell<bool>>) {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, event| {
        let Some(event) = event else { return Ok(()) };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut key = 0;
        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
        // SAFETY : WebView2 prête l'évènement le temps de cet appel, et n'écrit que dans ces trois valeurs.
        unsafe {
            event.KeyEventKind(&mut kind)?;
            event.VirtualKey(&mut key)?;
            event.PhysicalKeyStatus(&mut status)?;
            if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && key == ESCAPE {
                if status.WasKeyDown.as_bool() {
                    event.SetHandled(true)?;
                } else {
                    pressed.set(true);
                }
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY : la vue garde le gestionnaire aussi longtemps qu'elle vit, et nous ne l'enlevons jamais. S'il est refusé, il
    // manque un garde-fou, rien de plus.
    let _ = unsafe { web.controller().add_AcceleratorKeyPressed(&handler, &mut token) };
}
