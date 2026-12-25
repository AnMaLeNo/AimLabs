//! Le labo entier, avec un faux jeu, vu d'un navigateur : HTTP et WebSocket sur un vrai port.
#![expect(clippy::unwrap_used, reason = "dans une aide d'essai, une erreur fait échouer l'essai")]

mod client;
mod world;

mod api;
#[cfg(unix)]
mod bots;
#[cfg(windows)]
mod bots_windows;
mod entry;
mod keeping;
mod live;
#[cfg(unix)]
mod training;
mod vision;
