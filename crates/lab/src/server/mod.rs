//! Le serveur de l'interface : par où on y entre, ce qu'on vérifie à l'entrée, ce qu'on y trouve.

mod code;
mod doors;
mod guard;
mod pages;
mod routes;

pub use doors::{Door, Network, follow_network, network_addresses, open_local};
pub use pages::EMBEDDED;
