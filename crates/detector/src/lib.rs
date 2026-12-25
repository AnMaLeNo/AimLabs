//! Le détecteur : le réseau de neurones qui trouve les personnages du jeu dans l'image que reçoit un programme de visée.
//!
//! ```no_run
//! use aimlabs_detector::{Detector, Engine, Model};
//!
//! let mut detector = Detector::open(Model::named("petit")?, Engine::Auto)?;
//! # let (rgb, side) = (vec![0; 3 * 256 * 256], 256);
//! let seen = detector.look(&rgb, side)?;
//! if seen.center().head > 0.8 {
//!     // Le réticule est sur une tête : c'est le moment.
//! }
//! if let Some(person) = seen.people.first() {
//!     let [x, y] = person.aim(); // Le point à viser, en pixels de l'image.
//! }
//! # Ok::<(), aimlabs_detector::Error>(())
//! ```
//!
//! Il apprend des images du jeu lui-même et ne sert qu'à lui.
//!
//! # Ce qu'il dit
//!
//! * [`Seen::center`] : ce qu'il y a au point exact du réticule, en deux probabilités. C'est la question qui décide d'un tir,
//!   et le réseau l'a apprise telle quelle. Mesuré autour de têtes de 3 à 90 m : quand il dit « tête » à plus de 80 %, il se
//!   trompe trois fois sur cent.
//! * [`Seen::people`] : chaque personne, son corps, sa tête, le point où la viser.
//! * [`Seen::row`] : de où à où va quelqu'un sur une ligne, à une fraction de pixel. D'une image à la suivante, de quoi
//!   calculer à quel instant il passera sous le réticule.
//!
//! # Aller vite
//!
//! Le même modèle sert à toutes les tailles de carré. Un plus petit va plus vite, mais montre moins loin autour du réticule.
//! Le jeu peut aussi réduire un grand carré ; une tête lointaine y perd les quelques pixels qui la montraient. Sur un écran
//! 1440p, le modèle la reconnaît sous le réticule jusqu'à 90 m, jusqu'à 60 m si l'image est réduite deux fois, jusqu'à 40 m si
//! elle l'est trois fois. Il trouve la cible elle-même à toutes ces distances.
//!
//! Un fil qui dort entre deux images se réveille sur un processeur au ralenti : sur un MacBook M5, un regard dure alors quatre
//! fois plus longtemps. Le pont attend donc ses images sans dormir ; un programme qui les attend autrement gagne à faire de
//! même.
//!
//! # Apprendre
//!
//! Avec l'option de compilation `train`, le module [`train`] apprend un modèle à partir d'images dont on sait tout. C'est
//! `aimlabs-training` qui les lui donne ; [`Model::named`] trouve les modèles qui en sortent.
//!
//! # Lire un modèle sans l'exécuter
//!
//! Sans l'option de compilation `engines`, active d'office, il ne reste que [`Model`] et [`Card`] : le jeu montre ainsi les
//! modèles qu'il livre sans compiler Burn.
#![cfg_attr(not(feature = "train"), doc = "")]
#![cfg_attr(not(feature = "train"), doc = "[`train`]: https://doc.rust-lang.org/cargo/reference/features.html")]
// Sans les moteurs, une partie de ce que le plan sait du réseau ne sert à personne.
#![cfg_attr(not(feature = "engines"), allow(dead_code))]

#[cfg(feature = "engines")]
mod decode;
#[cfg(feature = "engines")]
mod detector;
#[cfg(feature = "engines")]
mod engine;
mod error;
mod evaluation;
#[cfg(feature = "engines")]
mod maps;
mod model;
#[cfg(feature = "engines")]
mod net;
mod plan;
#[cfg(feature = "engines")]
mod seen;
#[cfg(feature = "train")]
pub mod train;
mod weights;

#[cfg(feature = "engines")]
pub use detector::Detector;
#[cfg(feature = "engines")]
pub use engine::Engine;
pub use error::Error;
pub use evaluation::EvaluationRow;
pub use model::{Card, Model};
pub use plan::Size;
#[cfg(feature = "engines")]
pub use seen::{Center, Head, Person, Rect, Seen, Span};
