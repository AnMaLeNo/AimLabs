//! Ce que les programmes de visée ont en commun : voir les gens, et les suivre d'une image à l'autre pour savoir où ils
//! sont, à quelle vitesse ils vont, et où ils seront.

#[cfg(feature = "eye")]
mod eye;
mod path;
mod people;
#[cfg(feature = "rehearsal")]
pub mod rehearsal;

#[cfg(feature = "eye")]
pub use eye::{Eye, Glance};
pub use path::{Law, Path};
pub use people::{Part, People, Person, Sighting, Zone};
