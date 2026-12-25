//! La vue web du système, posée sur la fenêtre du jeu. Elle laisse deviner la partie derrière elle.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use winit::window::Window;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

/// Une page qui n'a rien répondu après ce temps est figée.
const PATIENCE: Duration = Duration::from_millis(700);

/// Notre interface seule pose cette marque sur sa page, quand elle est prête à s'occuper d'Échap (`useEmbedding`, dans
/// `web/src/shell/Shell.tsx`). Une page sans elle répond, mais ne fera rien : celle qui dit que l'interface n'est pas
/// construite, par exemple.
const IS_OURS: &str = "document.documentElement.hasAttribute('data-embedded') ? 1 : 0";

pub struct View {
    web: WebView,
    /// Après la vue, qui s'en sert.
    _context: WebContext,
    shown: bool,
    /// Le processus de la page est mort : sans rien faire, il resterait une vue vide qui garde le clavier.
    dead: Rc<Cell<bool>>,
    /// Échap vient d'être frappée, sans qu'on sache si la page l'a entendue.
    pub escape: Rc<Cell<bool>>,
    /// Quand on a demandé à la page si elle s'en occupe, et sa réponse.
    question: Option<(Instant, Receiver<bool>)>,
}

impl View {
    /// `None` : le système n'a pas de vue web, ou n'en veut pas ici. `folder` : où celle de Windows range ses affaires ; elle
    /// les mettrait sinon à côté de l'exécutable, où elle n'a pas toujours le droit d'écrire. macOS n'en laisse pas le choix.
    pub fn create(window: &Window, url: &str, folder: &Path) -> Option<Self> {
        let dead = Rc::new(Cell::new(false));
        let mut context = WebContext::new(Some(folder.to_owned()));
        let builder = WebViewBuilder::new_with_web_context(&mut context)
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
        Some(Self { web, _context: context, shown: true, dead, escape, question: None })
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

    /// Windows rend le clavier à la fenêtre du jeu quand elle revient devant, et wry ne le redonne qu'aux pages qui ne sont
    /// pas posées sur une autre vue.
    #[cfg(windows)]
    pub fn take_keyboard(&self) {
        if self.shown {
            let _ = self.web.focus();
        }
    }

    /// À chaque image : le clavier reste à la page tant qu'elle est là, et la page reste vivante. Vrai si le joueur a frappé
    /// Échap pour en sortir et qu'elle ne s'en occupera pas : elle est figée, ou ce n'est pas notre interface.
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
            self.ask_who_answers();
        }
        let Some((asked, answer)) = &self.question else { return false };
        let helpless = match answer.try_recv() {
            Ok(ours) => !ours,
            Err(TryRecvError::Empty) if asked.elapsed() <= PATIENCE => return false,
            Err(_) => true,
        };
        self.question = None;
        helpless
    }

    pub fn follow(&self, window: &Window) {
        // Sous macOS, AppKit s'en charge.
        if cfg!(windows) {
            let _ = self.web.set_bounds(whole(window));
        }
    }

    fn ask_who_answers(&mut self) {
        let (answers, answer) = channel();
        let asked = self.web.evaluate_script_with_callback(IS_OURS, move |said| {
            // La question a pu être oubliée entre-temps.
            let _ = answers.send(said == "1");
        });
        if asked.is_ok() {
            self.question = Some((Instant::now(), answer));
        }
    }
}

fn whole(window: &Window) -> Rect {
    let size = window.inner_size();
    Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() }
}
