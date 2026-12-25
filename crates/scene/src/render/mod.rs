//! Le dessin proprement dit : une [`Frame`] devient des pixels, en un passage pour les ombres et un pour l'image.
//!
//! Bevy a son propre rendu, qui n'est pas utilisé ici. L'image tient en un seul passage dont les tampons multi-échantillons
//! ne quittent jamais la carte graphique, chaque os n'est envoyé qu'une fois par personnage, et le studio dessine des
//! dizaines de scènes d'un coup avec les mêmes shaders que le jeu.

pub(crate) mod frame;
pub(crate) mod material;
mod pipelines;

use std::sync::Arc;

use bytemuck::NoUninit;
use wgpu::{BufferUsages, LoadOp, Operations, StoreOp, TextureFormat, TextureUsages, TextureView};

use crate::effects::{MOST_SPRITES, Sprite};
use crate::gpu::{Gpu, Refilled};
use frame::{Drawn, Frame, Instance, Placement, Tile, View, ViewUniform};
use pipelines::Pipelines;

/// Échantillons par pixel, pour des bords lisses.
const SAMPLES: u32 = 4;
/// La sortie se lit en octets bruts ; on y dessine à travers une vue sRGB.
pub(crate) const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;
pub(crate) const COLOR: TextureFormat = TextureFormat::Rgba8UnormSrgb;
/// La profondeur va de 1 tout près à 0 à l'infini : sa précision suit la distance.
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const SHADOW: TextureFormat = TextureFormat::Depth16Unorm;
/// La zone du corps, et le personnage auquel elle appartient.
pub(crate) const ZONES: TextureFormat = TextureFormat::Rg8Uint;

const WALL_VERTICES: std::ops::Range<u32> = 0..36;

/// Comment les shaders reçoivent leurs données. Partagé avec ce qui charge les modèles.
#[derive(Debug)]
pub(crate) struct Layouts {
    view: wgpu::BindGroupLayout,
    shadows: wgpu::BindGroupLayout,
    pub material: wgpu::BindGroupLayout,
    pub material_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
}

pub(crate) struct Renderer {
    gpu: Gpu,
    layouts: Arc<Layouts>,
    pipelines: Pipelines,
    views: Refilled,
    instances: Refilled,
    joints: Refilled,
    sprites: Refilled,
    /// Les tampons ci-dessus.
    content: wgpu::BindGroup,
    shadows: Attachment,
    shadow_map: wgpu::BindGroup,
    canvas: Option<Canvas>,
    /// La profondeur des zones, qui n'ont qu'un échantillon par pixel.
    zone_depth: Option<Attachment>,
    /// L'écart entre deux vues dans leur tampon.
    stride: u32,
}

/// Une texture dans laquelle on dessine.
struct Attachment {
    view: TextureView,
    size: [u32; 2],
}

/// Les tampons de travail d'une image de cette taille.
struct Canvas {
    size: [u32; 2],
    color: TextureView,
    depth: TextureView,
}

impl Layouts {
    pub fn new(gpu: &Gpu) -> Self {
        use wgpu::{BindingType, BufferBindingType, SamplerBindingType, ShaderStages, TextureSampleType};
        let buffer = |ty, has_dynamic_offset| BindingType::Buffer { ty, has_dynamic_offset, min_binding_size: None };
        let storage = buffer(BufferBindingType::Storage { read_only: true }, false);
        let texture = |sample_type| BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let color = texture(TextureSampleType::Float { filterable: true });
        let everywhere = ShaderStages::VERTEX_FRAGMENT;
        let layout = |label, entries: &[(ShaderStages, BindingType)]| {
            let entry = |(binding, &(visibility, ty)): (u32, _)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility,
                ty,
                count: None,
            };
            let entries: Vec<_> = (0..).zip(entries).map(entry).collect();
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
        };
        let smooth = wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        };
        Self {
            view: layout(
                "vue",
                &[
                    (everywhere, buffer(BufferBindingType::Uniform, true)),
                    (ShaderStages::VERTEX, storage),
                    (ShaderStages::VERTEX, storage),
                    (ShaderStages::VERTEX, storage),
                ],
            ),
            shadows: layout(
                "ombres",
                &[
                    (ShaderStages::FRAGMENT, texture(TextureSampleType::Depth)),
                    (ShaderStages::FRAGMENT, BindingType::Sampler(SamplerBindingType::Comparison)),
                ],
            ),
            material: layout(
                "matière",
                &[
                    (ShaderStages::FRAGMENT, buffer(BufferBindingType::Uniform, false)),
                    (ShaderStages::FRAGMENT, BindingType::Sampler(SamplerBindingType::Filtering)),
                    (ShaderStages::FRAGMENT, color),
                    (ShaderStages::FRAGMENT, color),
                    (ShaderStages::FRAGMENT, color),
                ],
            ),
            material_sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("matière"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                anisotropy_clamp: 8,
                ..smooth
            }),
            shadow_sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("ombres"),
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..smooth
            }),
        }
    }
}

/// Lie ces ressources aux places 0, 1, 2… d'un même groupe.
fn bind<const N: usize>(
    gpu: &Gpu,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    resources: [wgpu::BindingResource; N],
) -> wgpu::BindGroup {
    let mut binding = 0..;
    let entries =
        resources.map(|resource| wgpu::BindGroupEntry { binding: binding.next().unwrap_or_default(), resource });
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &entries })
}

impl Renderer {
    /// `shadow_size` : la carte des ombres, que toutes les vues d'une image se partagent.
    pub fn new(gpu: &Gpu, layouts: Arc<Layouts>, shadow_size: [u32; 2]) -> Self {
        let stride =
            (size_of::<ViewUniform>() as u32).next_multiple_of(gpu.device.limits().min_uniform_buffer_offset_alignment);
        let views = Refilled::new(gpu, "vues", BufferUsages::UNIFORM, stride.into());
        let instances = Refilled::new(gpu, "personnages", BufferUsages::STORAGE, 64 * size_of::<Instance>() as u64);
        let joints = Refilled::new(gpu, "os", BufferUsages::STORAGE, 1024 * size_of::<Placement>() as u64);
        let sprites = Refilled::new(gpu, "traces", BufferUsages::STORAGE, (MOST_SPRITES * size_of::<Sprite>()) as u64);
        let shadows = Attachment {
            view: attachment(
                gpu,
                "ombres",
                shadow_size,
                SHADOW,
                1,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            ),
            size: shadow_size,
        };
        Self {
            content: bind_content(gpu, &layouts, [&views, &instances, &joints, &sprites]),
            shadow_map: bind(
                gpu,
                "ombres",
                &layouts.shadows,
                [
                    wgpu::BindingResource::TextureView(&shadows.view),
                    wgpu::BindingResource::Sampler(&layouts.shadow_sampler),
                ],
            ),
            pipelines: Pipelines::new(gpu, &layouts),
            gpu: gpu.clone(),
            layouts,
            views,
            instances,
            joints,
            sprites,
            shadows,
            canvas: None,
            zone_depth: None,
            stride,
        }
    }

    /// Dessine les vues de `frame` dans `output`, une vue sRGB d'une texture de `size` pixels.
    pub fn draw(&mut self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, output: &TextureView, size: [u32; 2]) {
        self.send(frame);
        self.draw_shadows(encoder, frame);
        self.draw_image(encoder, frame, output, size);
    }

    fn send(&mut self, frame: &Frame) {
        let mut views = vec![0_u8; frame.views.len() * self.stride as usize];
        for (slot, view) in views.chunks_exact_mut(self.stride as usize).zip(&frame.views) {
            slot[..size_of::<ViewUniform>()].copy_from_slice(bytemuck::bytes_of(&view.uniform));
        }
        let grown = [
            self.views.fill(&self.gpu, &views),
            self.instances.fill(&self.gpu, &frame.instances),
            self.joints.fill(&self.gpu, &frame.joints),
            self.sprites.fill(&self.gpu, &frame.sprites),
        ];
        if grown.contains(&true) {
            let buffers = [&self.views, &self.instances, &self.joints, &self.sprites];
            self.content = bind_content(&self.gpu, &self.layouts, buffers);
        }
    }

    fn draw_shadows(&self, encoder: &mut wgpu::CommandEncoder, frame: &Frame) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ombres"),
            depth_stencil_attachment: Some(depth_attachment(&self.shadows.view, 1.0, StoreOp::Store)),
            ..Default::default()
        });
        for (view, offset) in frame.views.iter().zip((0..).step_by(self.stride as usize)) {
            pass.set_bind_group(0, &self.content, &[offset]);
            let Tile { x, y, width, height } = view.shadows;
            pass.set_scissor_rect(x, y, width, height);
            pass.set_pipeline(&self.pipelines.figure_shadow);
            for drawn in view.figures.iter().chain(&view.props) {
                drawn.model.bind_shape(&mut pass);
                pass.draw_indexed(0..drawn.model.solid, 0, drawn.instance..drawn.instance + 1);
            }
            pass.set_pipeline(&self.pipelines.wall_shadow);
            pass.draw(WALL_VERTICES, view.walls.clone());
        }
    }

    fn draw_image(&mut self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, output: &TextureView, size: [u32; 2]) {
        let canvas = match self.canvas.take() {
            Some(canvas) if canvas.size == size => canvas,
            _ => Canvas::new(&self.gpu, size),
        };
        let canvas = self.canvas.insert(canvas);
        let color = wgpu::RenderPassColorAttachment {
            view: &canvas.color,
            depth_slice: None,
            resolve_target: Some(output),
            ops: Operations { load: LoadOp::Clear(wgpu::Color::BLACK), store: StoreOp::Discard },
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("image"),
            color_attachments: &[Some(color)],
            depth_stencil_attachment: Some(depth_attachment(&canvas.depth, 0.0, StoreOp::Discard)),
            ..Default::default()
        });
        for (view, offset) in frame.views.iter().zip((0..).step_by(self.stride as usize)) {
            pass.set_bind_group(0, &self.content, &[offset]);
            pass.set_bind_group(1, &self.shadow_map, &[]);
            view.tile.open(&mut pass);
            self.draw_view(&mut pass, view);
        }
    }

    /// Écrit dans `output`, au format [`ZONES`], ce que montre chaque pixel des vues de `frame`. À appeler après
    /// [`Renderer::draw`], qui a envoyé leur contenu.
    pub fn draw_zones(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        output: &TextureView,
        size: [u32; 2],
    ) {
        let depth = match self.zone_depth.take() {
            Some(depth) if depth.size == size => depth,
            _ => {
                let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TRANSIENT_ATTACHMENT;
                Attachment { view: attachment(&self.gpu, "profondeur des zones", size, DEPTH, 1, usage), size }
            }
        };
        let depth = self.zone_depth.insert(depth);
        let zones = wgpu::RenderPassColorAttachment {
            view: output,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Clear(wgpu::Color::TRANSPARENT), store: StoreOp::Store },
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("zones"),
            color_attachments: &[Some(zones)],
            depth_stencil_attachment: Some(depth_attachment(&depth.view, 0.0, StoreOp::Discard)),
            ..Default::default()
        });
        for (view, offset) in frame.views.iter().zip((0..).step_by(self.stride as usize)) {
            pass.set_bind_group(0, &self.content, &[offset]);
            view.tile.open(&mut pass);
            pass.set_pipeline(&self.pipelines.zone);
            for drawn in view.figures.iter().filter(|drawn| drawn.seen) {
                drawn.model.bind_shape(&mut pass);
                pass.draw_indexed(0..drawn.model.touchable, 0, drawn.instance..drawn.instance + 1);
            }
            pass.set_pipeline(&self.pipelines.hands_zone);
            for drawn in &view.hands {
                drawn.model.bind_shape(&mut pass);
                pass.draw_indexed(0..drawn.model.touchable, 0, drawn.instance..drawn.instance + 1);
            }
            pass.set_pipeline(&self.pipelines.wall_zone);
            pass.draw(WALL_VERTICES, view.walls.clone());
            pass.set_pipeline(&self.pipelines.ground_zone);
            pass.draw(0..4, 0..1);
        }
    }

    /// Du plus proche au plus lointain, pour ne pas éclairer ce qui sera caché ; puis ce qui laisse voir derrière soi.
    fn draw_view(&self, pass: &mut wgpu::RenderPass, view: &View) {
        let pipelines = &self.pipelines;
        pass.set_pipeline(&pipelines.hands);
        draw_parts(pass, &view.hands, false);
        pass.set_pipeline(&pipelines.solid);
        draw_parts(pass, view.figures.iter().chain(&view.props).filter(|drawn| drawn.seen), false);
        pass.set_pipeline(&pipelines.wall);
        pass.draw(WALL_VERTICES, view.walls.clone());
        pass.set_pipeline(&pipelines.ground);
        pass.draw(0..4, 0..1);
        pass.set_pipeline(&pipelines.sky);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&pipelines.sprite);
        pass.draw(0..4, view.sprites.clone());
        pass.set_pipeline(&pipelines.clear);
        draw_parts(pass, view.figures.iter().rev().chain(&view.props).filter(|drawn| drawn.seen), true);
        pass.set_pipeline(&pipelines.clear_hands);
        draw_parts(pass, &view.hands, true);
    }
}

/// Les morceaux opaques de ces modèles, ou (`clear`) leurs vitres et leurs calques.
fn draw_parts<'a>(pass: &mut wgpu::RenderPass, drawn: impl IntoIterator<Item = &'a Drawn>, clear: bool) {
    for Drawn { model, instance, spares, .. } in drawn {
        let mut parts = model.parts.iter().filter(|part| part.clear == clear && (*spares || !part.spare)).peekable();
        if parts.peek().is_some() {
            model.bind_shape(pass);
            model.bind_surface(pass);
        }
        for part in parts {
            pass.set_bind_group(2, &*part.material, &[]);
            pass.draw_indexed(part.indices.clone(), 0, *instance..*instance + 1);
        }
    }
}

impl Canvas {
    fn new(gpu: &Gpu, size: [u32; 2]) -> Self {
        // Leur contenu ne sert que pendant le passage : une carte qui dessine par tuiles ne l'écrit jamais en mémoire.
        let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TRANSIENT_ATTACHMENT;
        Self {
            size,
            color: attachment(gpu, "échantillons", size, COLOR, SAMPLES, usage),
            depth: attachment(gpu, "profondeur", size, DEPTH, SAMPLES, usage),
        }
    }
}

fn attachment(
    gpu: &Gpu,
    label: &str,
    [width, height]: [u32; 2],
    format: TextureFormat,
    sample_count: u32,
    usage: TextureUsages,
) -> TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

fn depth_attachment(view: &TextureView, far: f32, store: StoreOp) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations { load: LoadOp::Clear(far), store }),
        stencil_ops: None,
    }
}

fn bind_content(gpu: &Gpu, layouts: &Layouts, [views, instances, joints, sprites]: [&Refilled; 4]) -> wgpu::BindGroup {
    let view =
        wgpu::BufferBinding { buffer: views, offset: 0, size: wgpu::BufferSize::new(size_of::<ViewUniform>() as u64) };
    let resources = [
        wgpu::BindingResource::Buffer(view),
        instances.as_entire_binding(),
        joints.as_entire_binding(),
        sprites.as_entire_binding(),
    ];
    bind(gpu, "contenu", &layouts.view, resources)
}

/// Les octets d'une liste, pour un tampon créé une fois pour toutes.
pub(crate) fn constant_buffer<T: NoUninit>(gpu: &Gpu, label: &str, usage: BufferUsages, content: &[T]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let contents = bytemuck::cast_slice(content);
    gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
}
