//! Le serveur de l'interface : par où on y entre, ce qu'on vérifie à l'entrée, ce qu'on y trouve.

use std::time::Duration;

mod code;
mod doors;
mod guard;
mod pages;
mod routes;

/// Le temps laissé à une demande pour arriver en entier, son en-tête puis son contenu. Une connexion qui n'a plus rien à
/// demander ne reste pas ouverte plus longtemps.
const REQUEST_TIME: Duration = Duration::from_secs(5);

pub use doors::{Door, follow_network, network_addresses, open_local};
pub use pages::EMBEDDED;
