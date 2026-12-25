//! L'écran du joueur, à son propre rythme : le système ne libère une image d'écran que quand il a fini d'en montrer une,
//! et le programme de visée n'a pas à l'attendre.
//!
//! Un fil à part demande l'image d'écran suivante et attend qu'elle se libère. La boucle du jeu s'en sert si elle est là,
//! et sinon passe à l'image suivante de la partie. Mesuré sur un MacBook en plein écran : sans cela, le jeu entier est
//! ramené à la cadence de l'écran, même quand on n'a pas demandé la synchronisation.

mod painter;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use wgpu::{
    CommandEncoderDescriptor, CompositeAlphaMode, CurrentSurfaceTexture, PresentMode, Surface, SurfaceColorSpace,
    SurfaceConfiguration, SurfaceTexture, TextureFormat, TextureUsages, TextureViewDescriptor,
};

use crate::GameError;
use crate::engine::{Graphics, ScreenTexture};
use crate::hud::{self, Canvas, Hud};

pub use painter::Painter;

/// Pause avant de redemander une image à une fenêtre que rien ne montre.
const HIDDEN_PAUSE: Duration = Duration::from_millis(50);
/// Synchronisé, le jeu n'attend pas l'écran plus longtemps : une fenêtre cachée n'en reçoit aucun.
const SCREEN_PATIENCE: Duration = Duration::from_millis(40);

/// Où en est l'image d'écran suivante.
#[derive(Default)]
enum Place {
    /// Personne ne l'a demandée.
    #[default]
    Unasked,
    /// Le système n'en a pas encore de libre.
    Awaited,
    Free(SurfaceTexture),
}

pub struct Display {
    surface: Arc<Surface<'static>>,
    config: SurfaceConfiguration,
    /// La taille ou la synchronisation ont changé : c'est à dire au système, une fois l'image d'écran revenue.
    stale: bool,
    asks: Sender<()>,
    given: Receiver<Option<SurfaceTexture>>,
    place: Place,
    painter: Painter,
    canvas: Canvas,
}

impl Display {
    pub fn new(
        graphics: &Graphics,
        surface: Surface<'static>,
        size: [u32; 2],
        density: f32,
        vsync: bool,
    ) -> Result<Self, GameError> {
        let capabilities = surface.get_capabilities(&graphics.adapter);
        // On écrit des octets sRGB : l'écran ne doit rien y convertir.
        let plain = |format: &&TextureFormat| [TextureFormat::Bgra8Unorm, TextureFormat::Rgba8Unorm].contains(*format);
        let format = capabilities.formats.iter().find(plain).copied();
        let format =
            format.ok_or_else(|| GameError::Graphics("elle ne sait pas afficher dans cette fenêtre".into()))?;
        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: SurfaceColorSpace::Auto,
            width: size[0],
            height: size[1],
            present_mode: present_mode(vsync),
            // Une seule image prête derrière celle qu'on voit : les suivantes ne feraient que vieillir.
            desired_maximum_frame_latency: 1,
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
        };
        let surface = Arc::new(surface);
        let (asks, asked) = channel();
        let (gives, given) = channel();
        let shared = surface.clone();
        thread::Builder::new()
            .name("jeu-ecran".into())
            .spawn(move || acquire(&shared, &asked, &gives))
            .map_err(GameError::Thread)?;
        Ok(Self {
            painter: Painter::new(&graphics.device, format),
            canvas: Canvas::new(hud::scale(size, density)),
            surface,
            config,
            stale: true,
            asks,
            given,
            place: Place::Unasked,
        })
    }

    pub fn resize(&mut self, size: [u32; 2], density: f32) {
        (self.config.width, self.config.height) = (size[0], size[1]);
        self.stale = true;
        let scale = hud::scale(size, density);
        if scale != self.canvas.scale {
            self.canvas = Canvas::new(scale);
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        if self.config.present_mode != present_mode(vsync) {
            self.config.present_mode = present_mode(vsync);
            self.stale = true;
        }
    }

    /// Montre l'image de la partie et le HUD, si l'écran a une image de libre ; sinon rend la main tout de suite. Vrai si
    /// le joueur verra cette image.
    pub fn show(&mut self, graphics: &Graphics, game: &ScreenTexture, hud: impl FnOnce() -> Hud) -> bool {
        self.look_for_place(Duration::ZERO);
        if self.stale {
            self.reshape(graphics);
        }
        match std::mem::take(&mut self.place) {
            // Juste après un changement de taille, l'image de la partie est encore à l'ancienne.
            Place::Free(screen) if game.size() == [self.config.width, self.config.height] => {
                self.paint(graphics, game, &hud(), screen);
                self.ask();
                true
            }
            Place::Unasked => {
                self.ask();
                false
            }
            place => {
                self.place = place;
                false
            }
        }
    }

    fn paint(&mut self, graphics: &Graphics, game: &ScreenTexture, hud: &Hud, screen: SurfaceTexture) {
        let Graphics { device, queue, .. } = graphics;
        hud::compose(&mut self.canvas, game.size(), hud);
        let view = screen.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: Some("écran") });
        self.painter.paint(device, queue, &mut encoder, &game.bytes, &self.canvas, &view);
        queue.submit([encoder.finish()]);
        queue.present(screen);
    }

    /// Synchronisé, attend que l'écran ait une image de libre : une image de la partie pour une image d'écran.
    pub fn wait_for_turn(&mut self) {
        if self.config.present_mode == present_mode(true) {
            self.look_for_place(SCREEN_PATIENCE);
        }
    }

    fn look_for_place(&mut self, patience: Duration) {
        if let Place::Awaited = self.place {
            self.place = match self.given.recv_timeout(patience) {
                Ok(Some(image)) => Place::Free(image),
                Err(RecvTimeoutError::Timeout) => Place::Awaited,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                    self.stale = true;
                    Place::Unasked
                }
            };
        }
    }

    /// Dit au système la nouvelle taille ou la nouvelle synchronisation. Il ne l'accepte qu'une fois son image rendue :
    /// tant qu'elle est demandée, il faut l'attendre.
    fn reshape(&mut self, graphics: &Graphics) {
        if let Place::Awaited = self.place {
            return;
        }
        self.place = Place::Unasked;
        self.surface.configure(&graphics.device, &self.config);
        self.stale = false;
    }

    fn ask(&mut self) {
        self.place = if self.asks.send(()).is_ok() { Place::Awaited } else { Place::Unasked };
    }
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync }
}

/// Le fil qui attend l'écran. Il rend `None` quand la fenêtre a changé sous lui : elle est à reconfigurer.
fn acquire(surface: &Surface, asked: &Receiver<()>, gives: &Sender<Option<SurfaceTexture>>) {
    while asked.recv().is_ok() {
        let image = loop {
            match surface.get_current_texture() {
                CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => break Some(image),
                CurrentSurfaceTexture::Timeout => {}
                CurrentSurfaceTexture::Occluded => thread::sleep(HIDDEN_PAUSE),
                CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Validation => {
                    break None;
                }
            }
        };
        if gives.send(image).is_err() {
            return;
        }
    }
}
