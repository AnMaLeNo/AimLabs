//! Le studio : les images dont le détecteur apprend, dessinées par les mêmes shaders que le jeu, avec pour chaque pixel la
//! partie du corps et le personnage qu'il montre.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use aimlabs_assets::Catalog;
use aimlabs_core::hit::Zone;
use aimlabs_core::sim::Wall;
use aimlabs_core::view::VERTICAL_FOV_DEGREES;
use glam::{EulerRot, Quat, Vec2, Vec3};
use rayon::prelude::*;
use wgpu::{BufferUsages, TextureUsages};

use crate::cast::{Cast, Shot};
use crate::gpu::Gpu;
use crate::loader::Readiness;
use crate::look::Look;
use crate::model::mesh::{HANDS, zone_code};
use crate::picture::{Figure, Hands};
use crate::render::frame::{Camera, Frame, Tile};
use crate::render::{COLOR, Layouts, OUTPUT, Renderer, ZONES};

/// Combien de scènes se dessinent d'un coup, au plus, et le côté de l'image qui les réunit, au plus.
const MOST_SCENES: u32 = 64;
const LARGEST: u32 = 4096;
/// Le côté de la part de la carte des ombres qui revient à chaque scène : aussi fine que celle du jeu.
const SHADOWS: u32 = 1024;
/// Pendant que la carte graphique dessine un lot, le processeur range le précédent.
const IN_FLIGHT: usize = 2;

/// Une scène à dessiner. Rien n'y est tiré au sort : la même donne toujours la même image.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioScene {
    /// L'horloge des animations d'attente et des gestes, en secondes.
    pub now: f64,
    pub eye: Vec3,
    /// En radians : le lacet est positif vers la gauche, le tangage vers le haut. À zéro on regarde vers −Z.
    pub yaw: f32,
    pub pitch: f32,
    /// En pixels : voir [`aimlabs_core::view::focal`] pour celle du jeu.
    pub focal: f32,
    /// Ce que montre le milieu de l'image, en pixels depuis le réticule, à droite puis en bas. Zéro : le réticule, comme pour un
    /// programme de visée.
    pub center: Vec2,
    pub figures: Vec<Figure>,
    pub walls: Vec<Wall>,
    /// Les bras et l'arme du joueur, là où ils passent dans l'image.
    pub hands: Option<Hands>,
    /// Combien de coups ont précédé celui en cours : un couteau en enchaîne plusieurs différents.
    pub strikes: usize,
    pub look: Look,
}

/// Une image et ce qu'elle montre, ligne par ligne depuis le coin supérieur gauche.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StudioImage {
    /// Rouge, vert, bleu : les octets mêmes que verrait un programme de visée.
    pub rgb: Vec<u8>,
    /// Ce que montre le milieu de chaque pixel : 0 pour le décor ; d'un personnage, 1 pour le corps, 2 la tête, 3 un bras ; et 4
    /// pour les mains du joueur et son arme.
    pub zones: Vec<u8>,
    /// À quel personnage de la scène appartient ce pixel, là où la zone est celle d'un personnage.
    pub figures: Vec<u8>,
}

/// Il n'y a pas de quoi dessiner.
#[derive(Debug, thiserror::Error)]
pub enum StudioError {
    #[error("Aucune carte graphique ne répond : le studio en a besoin pour dessiner.")]
    NoGpu,
    #[error("Des modèles manquent, et l'image serait fausse. {0}")]
    Models(String),
}

pub struct Studio {
    gpu: Gpu,
    cast: Cast,
    renderer: Renderer,
    /// Côté d'une image, en pixels.
    side: u32,
    /// Combien d'images par rangée et par colonne dans celle qui les réunit.
    grid: u32,
    images: Target,
    zones: Target,
}

/// Une texture qui réunit un lot d'images, et des tampons pour la lire.
struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    row: u32,
    free: Vec<Reader>,
}

struct Reader {
    buffer: wgpu::Buffer,
    done: SyncSender<()>,
    ready: Receiver<()>,
}

/// Un lot parti vers la carte graphique.
struct Batch {
    count: usize,
    submission: wgpu::SubmissionIndex,
    images: Reader,
    zones: Reader,
}

impl StudioImage {
    /// Ce que montre ce pixel : la partie du corps, et le numéro du personnage.
    pub fn at(&self, pixel: usize) -> Option<(Zone, usize)> {
        let zone =
            [Zone::Body, Zone::Head, Zone::Arm].into_iter().find(|&zone| zone_code(zone) == self.zones[pixel])?;
        Some((zone, self.figures[pixel].into()))
    }

    /// Ce pixel montre les mains du joueur, ou l'arme qu'elles tiennent.
    pub fn shows_hands(&self, pixel: usize) -> bool {
        self.zones[pixel] == HANDS
    }
}

impl Studio {
    /// Un studio dont les images font `side` pixels de côté. À n'ouvrir et à ne fermer que d'un fil à la fois : sous Linux, le
    /// chargeur Vulkan peut planter si une carte s'ouvre pendant qu'une autre se ferme.
    pub fn open(catalog: Catalog, side: u32) -> Result<Self, StudioError> {
        let gpu = Gpu::open().ok_or(StudioError::NoGpu)?;
        let layouts = Arc::new(Layouts::new(&gpu));
        let grid = (LARGEST / side).min(MOST_SCENES.isqrt()).max(1);
        let cast = Cast::new(catalog, &gpu, layouts.clone());
        let renderer = Renderer::new(&gpu, layouts, [grid * SHADOWS; 2]);
        let images = Target::new(&gpu, OUTPUT, COLOR, grid * side);
        let zones = Target::new(&gpu, ZONES, ZONES, grid * side);
        Ok(Self { gpu, cast, renderer, side, grid, images, zones })
    }

    /// Dessine ces scènes, dans l'ordre. La première qui montre un personnage attend que son modèle soit chargé.
    pub fn render(&mut self, scenes: &[StudioScene]) -> Result<Vec<StudioImage>, StudioError> {
        let mut images = Vec::with_capacity(scenes.len());
        let mut waiting = VecDeque::new();
        for scenes in scenes.chunks((self.grid * self.grid) as usize) {
            if waiting.len() == IN_FLIGHT {
                self.collect(waiting.pop_front(), &mut images);
            }
            waiting.push_back(self.send(scenes)?);
        }
        while !waiting.is_empty() {
            self.collect(waiting.pop_front(), &mut images);
        }
        Ok(images)
    }

    /// Un lot : les scènes se dessinent côte à côte dans la même image.
    fn send(&mut self, scenes: &[StudioScene]) -> Result<Batch, StudioError> {
        let mut frame = self.compose(scenes);
        if let Readiness::Loading(_) = self.cast.library.readiness() {
            self.cast.library.wait();
            frame = self.compose(scenes);
        }
        if let Readiness::Impossible(troubles) = self.cast.library.readiness() {
            return Err(StudioError::Models(troubles.join(" ")));
        }
        let size = [self.grid * self.side; 2];
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.renderer.draw(&mut encoder, &frame, &self.images.view, size);
        self.renderer.draw_zones(&mut encoder, &frame, &self.zones.view, size);
        let rows = (scenes.len() as u32).div_ceil(self.grid) * self.side;
        let images = self.images.copy(&mut encoder, rows);
        let zones = self.zones.copy(&mut encoder, rows);
        let submission = self.gpu.queue.submit([encoder.finish()]);
        images.map();
        zones.map();
        Ok(Batch { count: scenes.len(), submission, images, zones })
    }

    fn compose(&mut self, scenes: &[StudioScene]) -> Frame {
        let mut frame = Frame::default();
        self.cast.library.begin_image();
        for (index, scene) in (0..).zip(scenes) {
            let place =
                |side| Tile { x: index % self.grid * side, y: index / self.grid * side, width: side, height: side };
            let shot = Shot {
                now: scene.now,
                camera: Camera {
                    eye: scene.eye,
                    rotation: Quat::from_euler(EulerRot::YXZ, scene.yaw, scene.pitch, 0.0),
                    half_field: Vec2::splat(self.side as f32 / 2.0 / scene.focal),
                    off_axis: scene.center * Vec2::new(1.0, -1.0) / scene.focal,
                },
                figures: &scene.figures,
                walls: &scene.walls,
                hands: scene.hands.as_ref(),
                screen: (VERTICAL_FOV_DEGREES.to_radians() / 2.0).tan(),
                strikes: scene.strikes,
                props: Vec::new(),
                look: &scene.look,
            };
            self.cast.compose(&mut frame, &shot, place(self.side), place(SHADOWS), [self.grid * SHADOWS; 2]);
        }
        frame
    }

    /// Attend un lot et range ses images.
    fn collect(&mut self, batch: Option<Batch>, images: &mut Vec<StudioImage>) {
        let Some(Batch { count, submission, images: colors, zones }) = batch else { return };
        let wait = wgpu::PollType::Wait { submission_index: Some(submission), timeout: None };
        self.gpu.device.poll(wait).expect("la carte graphique finit ce qu'on lui a donné");
        {
            let (color_bytes, zone_bytes) = (colors.read(), zones.read());
            let (color_row, zone_row) = (self.images.row as usize, self.zones.row as usize);
            let (side, grid) = (self.side as usize, self.grid as usize);
            let lines = |index: usize, row: usize, pixel: usize| {
                let corner = index / grid * side * row + index % grid * side * pixel;
                (0..side).map(move |line| corner + line * row..corner + line * row + side * pixel)
            };
            let tiles = (0..count).into_par_iter().map(|index| {
                let mut image = StudioImage::default();
                image.rgb.reserve_exact(3 * side * side);
                image.zones.reserve_exact(side * side);
                image.figures.reserve_exact(side * side);
                for line in lines(index, color_row, 4) {
                    image.rgb.extend(color_bytes[line].as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]));
                }
                for line in lines(index, zone_row, 2) {
                    let pairs = zone_bytes[line].as_chunks::<2>().0;
                    image.zones.extend(pairs.iter().map(|[zone, _]| zone));
                    image.figures.extend(pairs.iter().map(|[_, figure]| figure));
                }
                image
            });
            images.par_extend(tiles);
        }
        self.images.give_back(colors);
        self.zones.give_back(zones);
    }
}

impl Target {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, view_format: wgpu::TextureFormat, side: u32) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("studio"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[view_format],
        });
        let view = wgpu::TextureViewDescriptor { format: Some(view_format), ..Default::default() };
        let pixel = format.block_copy_size(None).unwrap_or(1);
        let row = (side * pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readers = (0..IN_FLIGHT).map(|_| {
            let (done, ready) = sync_channel(1);
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("lecture du studio"),
                size: u64::from(row * side),
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            Reader { buffer, done, ready }
        });
        Self { view: texture.create_view(&view), texture, row, free: readers.collect() }
    }

    /// Demande la copie des `rows` premières lignes dans un tampon lisible.
    fn copy(&mut self, encoder: &mut wgpu::CommandEncoder, rows: u32) -> Reader {
        let reader = self.free.pop().expect("un tampon par lot en route");
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &reader.buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.row), rows_per_image: None },
            },
            wgpu::Extent3d { height: rows, ..self.texture.size() },
        );
        reader
    }

    fn give_back(&mut self, reader: Reader) {
        reader.buffer.unmap();
        self.free.push(reader);
    }
}

impl Reader {
    /// À appeler une fois la copie envoyée.
    fn map(&self) {
        let done = self.done.clone();
        self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |_| {
            let _ = done.try_send(());
        });
    }

    fn read(&self) -> wgpu::BufferView {
        let _ = self.ready.recv();
        self.buffer.slice(..).get_mapped_range().expect("un tampon que la carte graphique a rempli")
    }
}
