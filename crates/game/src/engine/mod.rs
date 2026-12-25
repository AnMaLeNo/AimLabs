//! Dessine l'image de la partie, et en donne la sienne au programme de visée.

mod capture;
mod cutter;
mod faults;
mod graphics;
mod screen;

use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_bridge::Server;
use aimlabs_core::shape::Shape;
use aimlabs_scene::{Canvas, CanvasTexture, HostPlugins, Picture, Scene, ScenePlugin};
use bevy::app::{App, PluginGroup};
use bevy::log::LogPlugin;
use bevy::math::UVec2;
use bevy::render::{RenderApp, RenderPlugin};
use wgpu::CommandEncoderDescriptor;

use crate::GameError;
use crate::clock::Clock;
use crate::play::Shown;
use capture::Capture;
use faults::Faults;

pub use capture::{FrameTimes, Sent};
pub use graphics::Graphics;
pub use screen::ScreenTexture;

/// Images en route à la fois. Ce qui compte pour un programme de visée : ce qu'une image met à lui faire commander quelque
/// chose, et ce qu'il l'attend avant, une demi-période en moyenne. Mesuré au stand à 1440p, avec un programme qui répond sans
/// réfléchir :
///
/// | | images/s | de l'image à la commande | avec l'attente |
/// |---|---|---|---|
/// | RTX 3080, une | 1 811 | 0,61 ms | 0,88 ms |
/// | RTX 3080, deux | 3 432 | 0,65 ms | **0,80 ms** |
/// | Apple M5, une | 1 146 | 0,95 ms | **1,39 ms** |
/// | Apple M5, deux | 1 751 | 1,30 ms | 1,58 ms |
///
/// Sur la première, le processeur et la carte graphique prennent chacun la moitié d'une image : la suivante se prépare
/// pendant que la carte finit celle-ci. Sur une puce Apple, c'est la carte qui limite : une image d'avance ne ferait que
/// vieillir derrière la précédente.
const IN_FLIGHT: u64 = if cfg!(target_os = "macos") { 1 } else { 2 };

pub struct Engine {
    pub graphics: Graphics,
    size: [u32; 2],
    app: App,
    faults: Faults,
    capture: Capture,
    clock: Clock,
}

/// Une image partie vers la carte graphique, à montrer au joueur puis à faire attendre par [`Engine::await_image`].
pub struct Drawn {
    pub screen: ScreenTexture,
    sent: Sent,
}

impl Engine {
    pub fn new(
        graphics: Graphics,
        catalog: Catalog,
        server: Arc<Server>,
        clock: Clock,
        size: [u32; 2],
    ) -> Result<Self, GameError> {
        let mut app = App::new();
        let render = RenderPlugin { render_creation: graphics.for_bevy(), ..Default::default() };
        // Où vont les messages du moteur est l'affaire de celui qui lance le jeu.
        let host = HostPlugins.set(render).disable::<LogPlugin>();
        app.add_plugins((host, ScenePlugin { catalog, size: size.into() }));
        Faults::watch(&mut app);
        app.finish();
        app.cleanup();
        let capture = Capture::new(&graphics.device, server, clock)?;
        Ok(Self { graphics, size, app, faults: Faults::default(), capture, clock })
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        self.size = size;
        self.app.world_mut().resource_mut::<Canvas>().resize(UVec2::from(size));
    }

    /// Attend que la carte graphique ait de la place pour une image de plus.
    pub fn wait_for_room(&self) -> Result<(), GameError> {
        self.capture.wait_for_room(IN_FLIGHT)
    }

    /// Dessine, et confie tout à la carte graphique. Rien au tout début : la scène n'a pas encore où dessiner.
    pub fn draw(&mut self, shown: Shown) -> Result<Option<Drawn>, GameError> {
        let started_at = shown.picture.now;
        self.app.insert_resource(shown.picture);
        self.app.update();
        self.faults.check(self.app.world_mut())?;
        let Some(canvas) = self.app.sub_app(RenderApp).world().get_resource::<CanvasTexture>() else {
            return Ok(None);
        };
        let screen = ScreenTexture::from(canvas);
        let Graphics { device, queue, .. } = &self.graphics;
        // La scène est déjà partie : la carte graphique commence pendant qu'on prépare la suite.
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: Some("découpe") });
        // La fenêtre vient de changer de taille : cette découpe était pour l'image d'avant.
        let cut = shown.cut.filter(|_| screen.size() == self.size);
        let prepared = self.capture.prepare(device, queue, &mut encoder, &screen, cut);
        let index = queue.submit([encoder.finish()]);
        let sent = self.capture.sent(prepared, index, started_at, self.clock.now());
        Ok(Some(Drawn { screen, sent }))
    }

    /// Le programme de visée recevra sa part de cette image dès que la carte graphique aura fini. À appeler après l'avoir
    /// montrée au joueur, s'il y a lieu : voir [`Capture::await_image`].
    pub fn await_image(&self, drawn: Drawn, shown: bool) {
        self.capture.await_image(drawn.sent, shown);
    }

    pub fn take_finished(&self) -> Vec<FrameTimes> {
        self.capture.take_finished()
    }

    /// Des modèles de la dernière image se chargent encore : des mannequins tiennent leur place.
    pub fn is_loading(&self) -> bool {
        self.app.world().resource::<Scene>().loading() > 0
    }

    /// Les modèles qui n'ont pas pu être chargés depuis le dernier appel : des phrases à montrer telles quelles.
    pub fn take_troubles(&self) -> Vec<String> {
        self.app.world().resource::<Scene>().take_troubles()
    }

    /// La forme d'un personnage de la dernière image, dans la pose où elle le montre. Autour d'une demi-milliseconde de calcul.
    pub fn posed_shape(&self, figure: usize, neutral: &Shape) -> Option<Shape> {
        let world = self.app.world();
        world.resource::<Scene>().posed_shape(world.resource::<Picture>(), figure, neutral)
    }
}
