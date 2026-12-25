//! L'écran du joueur, à son propre rythme : le système ne libère une image d'écran que quand il a fini d'en montrer
//! une, et le bot n'a pas à l'attendre.
//!
//! Un fil à part demande l'image d'écran suivante et attend qu'elle se libère ([`Turns`]). La boucle du jeu s'en sert si
//! elle est là, et sinon passe à l'image suivante de la partie. Mesuré sur un MacBook en plein écran : sans cela, le jeu
//! entier est ramené à la cadence de l'écran, même quand on n'a pas demandé la synchronisation.

mod painter;
mod turn;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::tasks::block_on;
use wgpu::{
    CommandEncoderDescriptor, CompositeAlphaMode, CurrentSurfaceTexture, Device, ErrorFilter, PresentMode, Surface,
    SurfaceColorSpace, SurfaceConfiguration, SurfaceTexture, TextureFormat, TextureUsages, TextureViewDescriptor,
};

use crate::GameError;
use crate::engine::{Graphics, ScreenTexture};
use crate::hud::{self, Canvas, Hud};
use turn::{Turn, Turns};

pub use painter::Painter;

/// Pause avant de redemander une image à une fenêtre que rien ne montre.
const HIDDEN_PAUSE: Duration = Duration::from_millis(50);
/// Images montrées par rafraîchissement de l'écran, au plus. X11 en accepte autant qu'on lui en donne, sans jamais faire
/// attendre : mesuré, tout montrer divise par deux la cadence de la partie. À deux par rafraîchissement, celle qu'on voit
/// est toujours fraîche.
const PER_REFRESH: f64 = 2.0;
/// Celui d'un écran qui ne dit pas le sien, en images par seconde.
const USUAL_REFRESH: f64 = 60.0;
/// Synchronisé, le jeu n'attend pas l'écran plus longtemps : une fenêtre cachée n'en reçoit aucune image.
const SCREEN_PATIENCE: Duration = Duration::from_millis(40);

pub struct Display {
    /// Avant `surface`, et l'ordre compte à la fermeture : le fil de l'écran partage la surface, donc la fenêtre. Dernier à la
    /// tenir, il devrait la détruire, ce que macOS réserve au fil principal, qui l'attend.
    turns: Turns<SurfaceTexture>,
    surface: Arc<Surface<'static>>,
    config: SurfaceConfiguration,
    /// La taille ou la synchronisation ont changé : c'est à dire au système.
    stale: bool,
    /// La fenêtre n'a plus de taille : il n'y a rien à montrer, et rien à configurer.
    hidden: bool,
    /// Temps entre deux images montrées, au moins, et l'instant de la dernière.
    gap: Duration,
    shown_at: Option<Instant>,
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
            desired_maximum_frame_latency: queued(vsync),
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
        };
        let surface = Arc::new(surface);
        let shared = surface.clone();
        Ok(Self {
            painter: Painter::new(&graphics.device, format),
            canvas: Canvas::new(hud::scale(size, density)),
            turns: Turns::new(move || acquire(&shared)).map_err(GameError::Thread)?,
            gap: Duration::ZERO,
            shown_at: None,
            surface,
            config,
            stale: true,
            hidden: false,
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

    /// Réduite, sous Windows, la fenêtre n'a plus de taille. Vulkan refuse alors de la reconfigurer, et chaque refus attend
    /// que la carte graphique ait fini tout ce qu'elle fait : le bot en serait ralenti.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    /// Combien de fois par seconde l'écran se rafraîchit, s'il le dit.
    pub fn set_refresh_rate(&mut self, millihertz: Option<u32>) {
        let rate = millihertz.map_or(USUAL_REFRESH, |millihertz| f64::from(millihertz) / 1e3).max(1.0);
        self.gap = Duration::from_secs_f64(1.0 / (rate * PER_REFRESH));
    }

    /// Images par seconde qu'il montre, au plus.
    pub fn max_shown(&self) -> u32 {
        (1.0 / self.gap.as_secs_f64()).ceil() as u32
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        if self.config.present_mode != present_mode(vsync) {
            self.config.present_mode = present_mode(vsync);
            self.config.desired_maximum_frame_latency = queued(vsync);
            self.stale = true;
        }
    }

    /// Montre l'image de la partie et le HUD, si l'écran a une image de libre ; sinon rend la main tout de suite. Vrai si
    /// le joueur verra cette image.
    pub fn show(&mut self, graphics: &Graphics, game: &ScreenTexture, hud: impl FnOnce() -> Hud) -> bool {
        if self.hidden {
            return false;
        }
        let now = Instant::now();
        if !self.is_synchronized() && self.shown_at.is_some_and(|shown_at| now < shown_at + self.gap) {
            return false;
        }
        // Le système n'accepte de changer qu'une fois son image rendue : tant qu'elle est demandée, il faut l'attendre.
        let shown = match self.turns.take(Duration::ZERO) {
            Turn::Later => return false,
            Turn::Ours(_) if self.stale => false,
            Turn::Ours(screen) if game.size() == [self.config.width, self.config.height] => {
                self.paint(graphics, game, &hud(), screen);
                self.shown_at = Some(now);
                true
            }
            // Juste après un changement de taille, l'image de la partie est encore à l'ancienne.
            Turn::Ours(screen) => {
                self.turns.keep(screen);
                return false;
            }
            Turn::Lost => {
                self.stale = true;
                false
            }
        };
        self.stale = self.stale && !self.configure(&graphics.device);
        // Une surface jamais configurée n'a pas d'image à donner : la demander arrêterait le fil de l'écran.
        if !self.stale {
            self.turns.ask();
        }
        shown
    }

    /// Dit au système la taille et la synchronisation voulues. Faux s'il faut le redire à l'image suivante : wgpu attend que
    /// la carte n'ait plus rien à faire, et renonce si un fil qui charge un modèle lui donne du travail à ce moment-là.
    fn configure(&self, device: &Device) -> bool {
        let errors = device.push_error_scope(ErrorFilter::Validation);
        self.surface.configure(device, &self.config);
        block_on(errors.pop()).is_none()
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
        if self.is_synchronized() && !self.hidden {
            self.turns.wait(SCREEN_PATIENCE);
        }
    }

    fn is_synchronized(&self) -> bool {
        self.config.present_mode == present_mode(true)
    }
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync }
}

/// Images prêtes derrière celle qu'on voit.
///
/// Mesuré sur un MacBook Air M5. Avec deux, le système en rend une avant d'avoir fini de la montrer ; la carte graphique
/// attend alors l'écran, et tout ce qui la suit avec elle : 126 images de la partie par seconde au lieu de 1 300. Avec une
/// seule, une partie synchronisée ne va qu'une fois sur deux au rendez-vous de l'écran : 30 par seconde au lieu de 60.
fn queued(vsync: bool) -> u32 {
    if vsync { 2 } else { 1 }
}

/// Attend l'image d'écran suivante, une seconde au plus : c'est wgpu qui en décide.
fn acquire(surface: &Surface) -> Turn<SurfaceTexture> {
    match surface.get_current_texture() {
        CurrentSurfaceTexture::Success(image) | CurrentSurfaceTexture::Suboptimal(image) => Turn::Ours(image),
        CurrentSurfaceTexture::Timeout => Turn::Later,
        CurrentSurfaceTexture::Occluded => {
            thread::sleep(HIDDEN_PAUSE);
            Turn::Later
        }
        CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Validation => Turn::Lost,
    }
}
