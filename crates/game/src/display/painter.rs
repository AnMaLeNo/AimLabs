//! Peint l'écran du joueur : l'image de la partie, puis le HUD, en un seul passage.

use bytemuck::cast_slice;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BlendState, Buffer, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites,
    CommandEncoder, Device, Extent3d, FragmentState, LoadOp, MultisampleState, Operations, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderStages, StoreOp, TexelCopyBufferLayout, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
    VertexBufferLayout, VertexState, VertexStepMode, include_wgsl, vertex_attr_array,
};

use crate::hud::{Canvas, Shape};

pub struct Painter {
    layout: BindGroupLayout,
    game: RenderPipeline,
    shapes: RenderPipeline,
    /// L'image des lettres, et l'échelle pour laquelle elle est faite.
    letters: Option<(TextureView, f32)>,
    /// Ce que lisent les deux passages, tant que ni l'image de la partie ni les lettres ne changent.
    bound: Option<(TextureView, BindGroup)>,
    buffer: Buffer,
}

impl Painter {
    /// `format` : celui de l'écran, sans conversion sRGB.
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(include_wgsl!("paint.wgsl"));
        let texture = |binding| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::VERTEX_FRAGMENT,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: false },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("écran"),
            entries: &[texture(0), texture(1)],
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("écran"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = |vertex, fragment, buffers: &[Option<VertexBufferLayout>], topology, blend| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: MultisampleState::default(),
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let shape = VertexBufferLayout {
            array_stride: size_of::<Shape>() as u64,
            step_mode: VertexStepMode::Instance,
            attributes: &vertex_attr_array![
                0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Uint32, 5 => Float32, 6 => Float32
            ],
        };
        Self {
            game: pipeline("whole_screen", "game_pixel", &[], PrimitiveTopology::TriangleList, None),
            shapes: pipeline(
                "shape_corner",
                "shape_pixel",
                &[Some(shape)],
                PrimitiveTopology::TriangleStrip,
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            layout,
            letters: None,
            bound: None,
            buffer: shape_buffer(device, 256),
        }
    }

    /// `game` : l'image de la partie, lue sans conversion sRGB, de la même taille que `screen`.
    pub fn paint(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        game: &TextureView,
        canvas: &Canvas,
        screen: &TextureView,
    ) {
        if self.letters.as_ref().is_none_or(|(_, scale)| *scale != canvas.scale) {
            self.letters = Some((upload_letters(device, queue, canvas), canvas.scale));
            self.bound = None;
        }
        let bytes: &[u8] = cast_slice(&canvas.shapes);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = shape_buffer(device, canvas.shapes.len().next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
        let bound = self.bound.take().filter(|(bound, _)| bound == game);
        let (_, inputs) = self.bound.insert(bound.unwrap_or_else(|| {
            let letters = self.letters.as_ref().map_or(game, |(letters, _)| letters);
            let entry = |binding, view| BindGroupEntry { binding, resource: BindingResource::TextureView(view) };
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("écran"),
                layout: &self.layout,
                entries: &[entry(0, game), entry(1, letters)],
            });
            (game.clone(), group)
        }));

        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("écran"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: screen,
                depth_slice: None,
                resolve_target: None,
                // Tout est recouvert : sur une puce Apple, ne pas relire l'image d'avant.
                ops: Operations { load: LoadOp::Clear(wgpu::Color::BLACK), store: StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, &*inputs, &[]);
        pass.set_pipeline(&self.game);
        pass.draw(0..3, 0..1);
        if !bytes.is_empty() {
            pass.set_pipeline(&self.shapes);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..4, 0..canvas.shapes.len() as u32);
        }
    }
}

fn shape_buffer(device: &Device, shapes: usize) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("HUD"),
        size: (shapes * size_of::<Shape>()) as u64,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload_letters(device: &Device, queue: &Queue, canvas: &Canvas) -> TextureView {
    let sheet = &canvas.letters.sheet;
    let size = Extent3d { width: sheet.size[0], height: sheet.size[1], depth_or_array_layers: 1 };
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("lettres"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::R8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width), rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), &sheet.ink, layout, size);
    texture.create_view(&TextureViewDescriptor::default())
}
