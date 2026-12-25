//! Le pont entre le jeu et un programme de visée.
//!
//! Le programme ([`Bot`], puis [`Game`]) se connecte au jeu ([`Server`]) en TCP, dit quelle partie de l'écran il veut
//! voir, reçoit les images et renvoie ses décisions. Sur la même machine ou à travers le réseau, c'est le même code.
//!
//! ```no_run
//! use aimlabs_bridge::{Bot, Vision};
//!
//! fn main() -> aimlabs_bridge::Result<()> {
//!     let mut game = Bot::new("Tricheur")
//!         .version(env!("CARGO_PKG_VERSION"))
//!         .toggle("fire", "Tirer", "Sinon, il regarde.", true)
//!         .key("KeyV")
//!         .sees(Vision::square(256))
//!         .connect()?;
//!     while let Some(frame) = game.next_frame()? {
//!         if frame.on_target() && game.toggle("fire") {
//!             game.fire()?;
//!         }
//!     }
//!     Ok(())
//! }
//! ```

mod bot;
mod buffers;
mod frame;
mod game;
mod link;
mod server;
mod strips;
mod view;
pub mod wire;

pub use aimlabs_core::bot::{BotCommand, DrawnShape, ImageGeometry, TimedCommand, Tone, Truth, TruthTarget};
pub use aimlabs_core::hit::Zone;
pub use aimlabs_core::params::{ParamKind, ParamOption, ParamSpec, ParamValue};
pub use aimlabs_core::settings::Rules;
pub use bot::Bot;
pub use frame::{Angles, Frame};
pub use game::{Error, Game, Result};
pub use server::{BotStatus, Picture, Seen, Server};
pub use view::View;
pub use wire::{Encoding, Vision};
