//! Les personnages et les armes : ce qu'il faut pour les dessiner, la forme exacte de chaque personnage, et de quoi les
//! télécharger.
//!
//! ```no_run
//! let catalog = aimlabs_assets::Catalog::open("assets/ka")?;
//! let shape = catalog.shape("jett")?;
//! # Ok::<(), aimlabs_assets::Error>(())
//! ```
//!
//! Les modèles viennent de <https://kingdomarchives.com>, qui les publie selon la politique « Legal Jibber Jabber » de
//! Riot Games, leur propriétaire.

pub mod catalog;
mod error;
mod fetch;
pub mod glb;
mod layout;
mod resolve;
mod shape;
mod site;

pub use catalog::Catalog;
pub use error::{Error, Reason};
pub use fetch::{FetchError, KingdomArchives, Progress, Report, Site, Step, fetch};
pub use shape::{AgentShape, PartZones};
