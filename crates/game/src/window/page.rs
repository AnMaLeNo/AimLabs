//! L'interface web : par-dessus la partie quand le système a une vue web à y poser, sinon dans le navigateur. Elle parle au
//! jeu par le labo, jamais par ici : où qu'elle soit, c'est la même.

use std::process::Command;

use aimlabs_lab::Served;
use winit::window::Window;

use crate::hud::Card;

#[cfg(any(target_os = "macos", windows))]
use super::view::View;

pub struct Page {
    /// Où elle répond. Rien : le jeu tourne sans elle.
    served: Option<Served>,
    open: bool,
    /// Elle a été ouverte dans le navigateur, où son onglet est resté.
    browsing: bool,
    #[cfg(any(target_os = "macos", windows))]
    view: Option<View>,
}

impl Page {
    pub fn new(served: Option<Served>) -> Self {
        Self {
            served,
            open: false,
            browsing: false,
            #[cfg(any(target_os = "macos", windows))]
            view: None,
        }
    }

    pub fn set_open(&mut self, open: bool, window: &Window) {
        let turns = open != self.open;
        self.open = open;
        let Some(served) = &self.served else { return };
        #[cfg(any(target_os = "macos", windows))]
        {
            if open && self.view.is_none() && !self.browsing {
                self.view = View::create(window, &served.embedded_url);
            }
            if let Some(view) = &mut self.view {
                if turns {
                    view.set_shown(open, window);
                }
                view.tend(window);
                return;
            }
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = window;
        if turns && open && !self.browsing {
            self.browsing = true;
            browse(&served.url);
        }
    }

    /// Ce que le jeu dit lui-même quand l'interface n'est pas dans sa fenêtre.
    pub fn card(&self) -> Option<Card> {
        #[cfg(any(target_os = "macos", windows))]
        if self.view.is_some() {
            return None;
        }
        let lines = match &self.served {
            Some(served) => vec!["L’interface est dans ton navigateur :".into(), served.url.clone()],
            None => vec!["Clique dans la fenêtre pour jouer.".into()],
        };
        let action = Some(("Reprendre".into(), "Échap".into()));
        Some(Card { title: "Le jeu est en pause".into(), lines, action })
    }

    /// La fenêtre a changé de taille.
    pub fn follow(&self, window: &Window) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(view) = &self.view {
            view.follow(window);
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = window;
    }

    /// Échap a été frappée dans notre fenêtre, sans qu'on sache si l'interface l'a entendue.
    #[cfg(target_os = "macos")]
    pub fn escape_pressed(&mut self) {
        if let Some(view) = self.view.as_mut().filter(|_| self.open) {
            view.question();
        }
    }

    /// L'interface a le clavier et ne répond plus : à nous de reprendre la main.
    #[cfg(target_os = "macos")]
    pub fn is_frozen(&mut self) -> bool {
        self.open && self.view.as_mut().is_some_and(View::is_frozen)
    }
}

fn browse(url: &str) {
    let (program, arguments): (_, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    // Sans navigateur, l'adresse reste affichée.
    let _ = Command::new(program).args(arguments).arg(url).spawn();
}
