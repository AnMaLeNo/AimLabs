//! Dessine l'image de la partie, et en donne la sienne au programme de visée.

mod capture;
mod cutter;
mod graphics;
mod screen;
mod stand_in;

use std::sync::Arc;

use aimlabs_bridge::Server;
use wgpu::CommandEncoderDescriptor;

use crate::GameError;
use crate::clock::Clock;
use crate::play::Shown;
use capture::Capture;

pub use capture::{FrameTimes, Sent};
pub use graphics::Graphics;
pub use screen::ScreenTexture;

/// Images en route à la fois.
///
/// Mesuré : sur une RTX 3080, le processeur et la carte graphique prennent chacun la moitié du temps d'une image. Préparer
/// la suivante pendant que la carte finit celle-ci double presque la cadence, et le programme de visée n'attend pas plus.
/// Sur une puce Apple, c'est la carte graphique qui limite : une image d'avance ne ferait qu'attendre son tour derrière la
/// précédente, et vieillirait de deux millisecondes.
const IN_FLIGHT: u64 = if cfg!(target_os = "macos") { 1 } else { 2 };

pub struct Engine {
    pub graphics: Graphics,
    pub screen: ScreenTexture,
    scene: stand_in::StandIn,
    capture: Capture,
    clock: Clock,
}

impl Engine {
    pub fn new(graphics: Graphics, server: Arc<Server>, clock: Clock, size: [u32; 2]) -> Result<Self, GameError> {
        let screen = ScreenTexture::new(&graphics.device, size);
        let capture = Capture::new(&graphics.device, server, clock)?;
        let scene = stand_in::StandIn::new(&graphics.device);
        Ok(Self { graphics, screen, scene, capture, clock })
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        if size != self.screen.size() {
            self.screen = ScreenTexture::new(&self.graphics.device, size);
        }
    }

    /// Attend que la carte graphique ait de la place pour une image de plus.
    pub fn wait_for_room(&self) -> Result<(), GameError> {
        self.capture.wait_for_room(IN_FLIGHT)
    }

    /// Dessine, et confie tout à la carte graphique. L'image est ensuite à faire attendre par [`Engine::await_image`].
    pub fn draw(&mut self, shown: Shown) -> Sent {
        let Graphics { device, queue, .. } = &self.graphics;
        let started_at = shown.picture.now;
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: Some("image") });
        self.scene.draw(device, &mut encoder, &self.screen, &shown.picture);
        let prepared = self.capture.prepare(device, queue, &mut encoder, &self.screen, shown.cut);
        let index = queue.submit([encoder.finish()]);
        self.capture.sent(prepared, index, started_at, self.clock.now())
    }

    /// Le programme de visée recevra sa part de cette image dès que la carte graphique aura fini. À appeler après l'avoir
    /// montrée au joueur, s'il y a lieu : voir [`Capture::await_image`].
    pub fn await_image(&self, sent: Sent) {
        self.capture.await_image(sent);
    }

    pub fn take_finished(&self) -> Vec<FrameTimes> {
        self.capture.take_finished()
    }
}

/// Une image dessinée à part, sans partie.
#[cfg(test)]
pub fn drawn(graphics: &Graphics, size: [u32; 2], picture: &aimlabs_scene::Picture) -> ScreenTexture {
    let screen = ScreenTexture::new(&graphics.device, size);
    let mut encoder = graphics.device.create_command_encoder(&CommandEncoderDescriptor::default());
    stand_in::StandIn::new(&graphics.device).draw(&graphics.device, &mut encoder, &screen, picture);
    graphics.queue.submit([encoder.finish()]);
    screen
}
