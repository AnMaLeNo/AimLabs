//! L'interface web : par-dessus la partie quand le système a une vue web à y poser, sinon dans le navigateur. Elle parle au
//! jeu par le labo, jamais par ici : où qu'elle soit, c'est la même.

use std::path::Path;
#[cfg(any(target_os = "macos", windows))]
use std::path::PathBuf;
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
    /// Où la vue web range ses affaires.
    #[cfg(any(target_os = "macos", windows))]
    folder: PathBuf,
}

impl Page {
    pub fn new(served: Option<Served>, data_dir: &Path) -> Self {
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = data_dir;
        Self {
            served,
            open: false,
            browsing: false,
            #[cfg(any(target_os = "macos", windows))]
            view: None,
            #[cfg(any(target_os = "macos", windows))]
            folder: data_dir.join("webview"),
        }
    }

    /// À chaque image : l'interface est ouverte, ou non. Vrai si le joueur a frappé Échap pour en sortir et qu'elle ne s'en
    /// occupera pas : c'est au jeu de reprendre la main.
    pub fn set_open(&mut self, open: bool, window: &Window) -> bool {
        let turns = open != std::mem::replace(&mut self.open, open);
        let Some(served) = &self.served else { return false };
        #[cfg(any(target_os = "macos", windows))]
        {
            if open && self.view.is_none() && !self.browsing {
                self.view = View::create(window, &served.embedded_url, &self.folder);
            }
            if let Some(view) = &mut self.view {
                view.set_shown(open, window);
                return view.tend(window);
            }
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = window;
        if turns && open && !self.browsing {
            self.browsing = true;
            browse(&served.url);
        }
        false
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

    /// La fenêtre est de nouveau devant : si l'interface est ouverte, le clavier est à elle.
    pub fn take_keyboard(&self) {
        #[cfg(windows)]
        if let Some(view) = &self.view {
            view.take_keyboard();
        }
    }

    /// Échap vient d'être frappée dans notre fenêtre, où que soit le clavier.
    #[cfg(target_os = "macos")]
    pub fn escape_pressed(&self) {
        if let Some(view) = &self.view {
            view.escape.set(true);
        }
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
