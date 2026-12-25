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
    /// Échap vient d'être frappée, sans qu'on sache si la page l'a entendue.
    pub escape: Rc<Cell<bool>>,
    /// La question posée alors à la page, et si elle a répondu.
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
        let escape = Rc::new(Cell::new(false));
        #[cfg(windows)]
        super::win::watch_escape(&web, escape.clone());
        let _ = web.focus();
        Some(Self { web, shown: true, dead, escape, question: None })
    }

    pub fn set_shown(&mut self, shown: bool, window: &Window) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.question = None;
        self.escape.set(false);
        let _ = self.web.set_visible(shown);
        if shown {
            self.follow(window);
            let _ = self.web.focus();
        } else {
            let _ = self.web.focus_parent();
        }
    }

    /// À chaque image : le clavier reste à la page tant qu'elle est là, et la page reste vivante. Vrai si elle est figée,
    /// et que le joueur a frappé Échap pour en sortir.
    pub fn tend(&mut self, window: &Window) -> bool {
        if self.dead.take() {
            let _ = self.web.reload();
        }
        // winit se redonne le clavier quand la fenêtre change de style, en sortant du plein écran par exemple.
        #[cfg(target_os = "macos")]
        if self.shown && super::mac::game_has_keyboard(window) {
            let _ = self.web.focus();
        }
        #[cfg(windows)]
        let _ = window;
        if self.escape.take() && self.shown {
            self.ask_for_a_sign();
        }
        let silent = |(asked, answered): &mut (Instant, Arc<AtomicBool>)| {
            !answered.load(Ordering::Relaxed) && asked.elapsed() > PATIENCE
        };
        self.question.take_if(silent).is_some()
    }

    pub fn follow(&self, window: &Window) {
        // Sous macOS, AppKit s'en charge.
        if cfg!(windows) {
            let _ = self.web.set_bounds(whole(window));
        }
    }

    fn ask_for_a_sign(&mut self) {
        let answered = Arc::new(AtomicBool::new(false));
        let answers = answered.clone();
        if self.web.evaluate_script_with_callback("0", move |_| answers.store(true, Ordering::Relaxed)).is_ok() {
            self.question = Some((Instant::now(), answered));
        }
    }
}

fn whole(window: &Window) -> Rect {
    let size = window.inner_size();
    Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() }
}
