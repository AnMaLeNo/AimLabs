//! Le jeu sans l'image. Tout ce qui décide d'un tir, d'un score ou d'un résultat est ici, sans carte graphique, sans
//! réseau et sans horloge : le temps est donné à chaque pas, donc tout se teste et se rejoue.
//!
//! Repère : mètres, Y vers le haut, le joueur regarde vers −Z au départ. Un lacet positif tourne à gauche, un tangage
//! positif lève la vue. Les temps sont en secondes.

pub mod behavior;
pub mod bench;
pub mod bot;
pub mod control;
pub mod hit;
pub mod params;
pub mod roster;
pub mod run;
pub mod settings;
pub mod shape;
pub mod sim;
pub mod view;

mod arena;
mod chance;
mod frames;
mod gun;
mod motion;
mod pilot;
mod player;
mod scene;
mod stage;
mod truth;
mod world;
