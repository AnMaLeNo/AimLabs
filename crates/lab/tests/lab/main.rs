//! Le labo entier, avec un faux jeu, vu d'un navigateur : HTTP et WebSocket sur un vrai port.

mod client;
mod world;

mod api;
#[cfg(unix)]
mod bots;
mod entry;
mod keeping;
mod live;
#[cfg(unix)]
mod training;
mod vision;
