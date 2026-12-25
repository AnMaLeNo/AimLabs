//! Le labo : l'interface web du jeu, les bots qu'il lance, les résultats qu'il garde.
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use aimlabs_lab::{Game, Lab, LabError, LabOptions};
//! # fn start(options: LabOptions, game: Arc<dyn Game>) -> Result<(), LabError> {
//! let lab = Lab::open(options)?;
//! let settings = lab.settings();
//! let served = lab.serve()?;
//! println!("L'interface est sur {}", served.url);
//! lab.attach_game(game);
//! // … la partie …
//! lab.detach_game();
//! # Ok(())
//! # } // `lab` disparaît : les programmes lancés s'arrêtent, tout est écrit.
//! ```
//!
//! Tout tourne dans les fils du labo. Ce que le jeu lui demande pendant la partie (`save_settings`, `save_run`, `record`,
//! `log`, `attach_game`, `detach_game`) rend la main sans attendre ni le disque ni le réseau.

pub mod api;

mod audience;
mod bots;
mod cargo;
mod claim;
mod detector;
mod disk;
mod error;
mod game;
mod id;
mod journal;
mod lab;
mod live;
mod news;
mod notices;
mod process;
mod runs;
mod server;
mod sessions;
mod template;
mod viewer;
mod vision;
mod writer;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub use axum::body::Bytes;

pub use bots::BotWatch;
pub use detector::{ModelHeader, Trainer, TrainingProgress};
pub use game::{Game, Reply, VisionFrame};
pub use lab::{Catalog, DEFAULT_PORT, Lab, LabError, LabOptions, Served};
pub use server::network_addresses;

/// Crée un bot parmi ceux de `bots_dir`, à partir de l'exemple, et rend son dossier. L'erreur est une phrase à montrer.
pub fn new_bot(bots_dir: &Path, name: &str) -> Result<PathBuf, String> {
    template::create(bots_dir, name).map_err(|error| error.message)
}

/// Un verrou dont le porteur a paniqué garde des données lisibles : le labo continue.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
