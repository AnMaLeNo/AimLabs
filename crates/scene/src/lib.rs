//! Le décor, les personnages et l'arme : ce que décrit une [`Picture`], dessiné par la carte graphique.
//!
//! Dans le jeu, [`ScenePlugin`] s'ajoute à une application Bevy et dessine la [`Picture`] courante à chaque `App::update`. Le
//! jeu garde la main sur la boucle :
//!
//! ```no_run
//! use aimlabs_assets::Catalog;
//! use aimlabs_scene::{Canvas, HostPlugins, Picture, ScenePlugin, SceneSystems};
//! use bevy::app::App;
//! use bevy::ecs::prelude::*;
//! use bevy::math::UVec2;
//! use bevy::render::RenderApp;
//! use bevy::render::renderer::RenderGraph;
//!
//! let mut app = App::new();
//! // Hors écran, `HostPlugins` suffit ; avec une fenêtre, les greffons du jeu le remplacent.
//! app.add_plugins((HostPlugins, ScenePlugin { catalog: Catalog::open("assets/ka")?, size: UVec2::new(2560, 1440) }));
//! // Un passage de plus : ici l'image est finie, `CanvasTexture` la donne.
//! app.sub_app_mut(RenderApp).add_systems(RenderGraph, crop.after(SceneSystems::Draw));
//! app.finish();
//! app.cleanup();
//! loop {
//!     app.insert_resource(Picture { now: 1.0, ..Picture::default() });
//!     app.update();
//! }
//! # fn crop() {}
//! # Ok::<(), aimlabs_assets::Error>(())
//! ```

mod cast;
mod effects;
mod gestures;
mod gpu;
mod hands;
mod library;
mod loader;
mod look;
mod mannequin;
mod model;
mod picture;
mod plugin;
mod render;
mod stage;
mod studio;
mod upload;

// Rien ici ne s'en sert : voir `Cargo.toml`.
use blake3 as _;

pub use loader::Readiness;
pub use look::{Ground, Look};
pub use picture::*;
pub use plugin::{Canvas, CanvasTexture, HostPlugins, Scene, ScenePlugin, SceneSystems};
pub use studio::{Studio, StudioError, StudioImage, StudioScene};
