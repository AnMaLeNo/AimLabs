//! La vue web du système, posée sur la fenêtre du jeu. Elle laisse deviner la partie derrière elle.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winit::window::Window;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebView, WebViewBuilder};

/// Une page qui n'a rien répondu après ce temps est figée.
const PATIENCE: Duration = Duration::from_millis(700);

pub struct View {
    web: WebView,
    shown: bool,
    /// Le processus de la page est mort : sans rien faire, il resterait une vue vide qui garde le clavier.
    dead: Rc<Cell<bool>>,
    /// Une question posée à la page, et sa réponse.
    question: Option<(Instant, Arc<AtomicBool>)>,
}

impl View {
    /// `None` : le système n'a pas de vue web, ou n'en veut pas ici.
    pub fn create(window: &Window, url: &str) -> Option<Self> {
        let dead = Rc::new(Cell::new(false));
        let builder = WebViewBuilder::new()
            .with_url(url)
            .with_transparent(true)
            .with_focused(true)
            .with_accept_first_mouse(true)
            .with_clipboard(true)
            .with_bounds(whole(window));
        #[cfg(target_os = "macos")]
        let builder = {
            use wry::WebViewBuilderExtDarwin;
            let dies = dead.clone();
            builder.with_on_web_content_process_terminate_handler(move || dies.set(true))
        };
        // Jamais `build` : il remplace la vue que winit croit la sienne, et le jeu finit par planter.
        let web = builder.build_as_child(window).ok()?;
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSAutoresizingMaskOptions as Mask;
            use wry::WebViewExtMacOS;
            // wry fige la taille d'une vue enfant ; AppKit la fait suivre sans une image de retard.
            web.webview().setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewHeightSizable);
        }
        let view = Self { web, shown: true, dead, question: None };
        let _ = view.web.focus();
        Some(view)
    }

    pub fn set_shown(&mut self, shown: bool, window: &Window) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.question = None;
        let _ = self.web.set_visible(shown);
        if shown {
            self.follow(window);
            let _ = self.web.focus();
        } else {
            let _ = self.web.focus_parent();
        }
    }

    /// À chaque image : le clavier reste à la page tant qu'elle est là, et la page reste vivante.
    pub fn tend(&mut self, window: &Window) {
        if self.dead.take() {
            let _ = self.web.reload();
        }
        // winit se redonne le clavier quand la fenêtre change de style, en sortant du plein écran par exemple.
        #[cfg(target_os = "macos")]
        if self.shown && super::mac::game_has_keyboard(window) {
            let _ = self.web.focus();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    }

    pub fn follow(&self, window: &Window) {
        // Sous macOS, AppKit s'en charge.
        if !cfg!(target_os = "macos") {
            let _ = self.web.set_bounds(whole(window));
        }
    }

    /// Demande à la page un signe de vie.
    #[cfg(target_os = "macos")]
    pub fn question(&mut self) {
        let answered = Arc::new(AtomicBool::new(false));
        let answers = answered.clone();
        if self.web.evaluate_script_with_callback("0", move |_| answers.store(true, Ordering::Relaxed)).is_ok() {
            self.question = Some((Instant::now(), answered));
        }
    }

    #[cfg(target_os = "macos")]
    pub fn is_frozen(&mut self) -> bool {
        let silent = |(asked, answered): &mut (Instant, Arc<AtomicBool>)| {
            !answered.load(Ordering::Relaxed) && asked.elapsed() > PATIENCE
        };
        self.question.take_if(silent).is_some()
    }
}

fn whole(window: &Window) -> Rect {
    let size = window.inner_size();
    Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() }
}
