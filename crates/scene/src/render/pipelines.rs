//! Les pipelines : tous créés au démarrage, pour qu'aucune image n'en attende un.

use bytemuck::Zeroable;
use wgpu::{CompareFunction, PrimitiveTopology, VertexFormat};

use super::{COLOR, DEPTH, Layouts, SAMPLES, SHADOW, ZONES};
use crate::gpu::Gpu;
use crate::model::mesh::{ShapeVertex, SurfaceVertex};

/// Tous les shaders, en un seul module : les premiers servent aux suivants.
const SHADERS: &str = concat!(
    include_str!("../shaders/view.wgsl"),
    include_str!("../shaders/light.wgsl"),
    include_str!("../shaders/backdrop.wgsl"),
    include_str!("../shaders/surface.wgsl"),
    include_str!("../shaders/depth.wgsl"),
    include_str!("../shaders/effects.wgsl"),
);

pub(super) struct Pipelines {
    pub figure_shadow: wgpu::RenderPipeline,
    pub wall_shadow: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub ground: wgpu::RenderPipeline,
    pub wall: wgpu::RenderPipeline,
    pub solid: wgpu::RenderPipeline,
    pub clear: wgpu::RenderPipeline,
    pub hands: wgpu::RenderPipeline,
    pub clear_hands: wgpu::RenderPipeline,
    pub sprite: wgpu::RenderPipeline,
    pub zone: wgpu::RenderPipeline,
    pub hands_zone: wgpu::RenderPipeline,
    pub wall_zone: wgpu::RenderPipeline,
    pub ground_zone: wgpu::RenderPipeline,
}

/// Ce qui distingue un pipeline d'image d'un autre.
struct Recipe<'a> {
    vertex: &'a str,
    fragment: &'a str,
    /// Il lit les sommets d'un modèle ; sinon, le shader les fabrique.
    model: bool,
    topology: PrimitiveTopology,
    /// Il laisse voir ce qui est derrière, et ne le cache pas à ce qui suit.
    clear: bool,
}

const SOLID: Recipe = Recipe {
    vertex: "world_vertex",
    fragment: "solid_fragment",
    model: true,
    topology: PrimitiveTopology::TriangleList,
    clear: false,
};

impl Pipelines {
    pub fn new(gpu: &Gpu, layouts: &Layouts) -> Self {
        let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scène"),
            source: wgpu::ShaderSource::Wgsl(SHADERS.into()),
        });
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("scène"),
                bind_group_layouts: &groups.iter().map(|&group| Some(group)).collect::<Vec<_>>(),
                immediate_size: 0,
            })
        };
        let shape_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Uint16x4, 3 => Unorm16x4];
        let surface_attributes = wgpu::vertex_attr_array![4 => Snorm16x4, 5 => Snorm16x4, 6 => Float32x4];
        let shape_buffer = buffer::<ShapeVertex>(&shape_attributes);
        let surface_buffer = buffer::<SurfaceVertex>(&surface_attributes);

        let backdrop_layout = layout(&[&layouts.view, &layouts.shadows]);
        let model_layout = layout(&[&layouts.view, &layouts.shadows, &layouts.material]);
        let image = |recipe: Recipe| {
            let buffers = [Some(shape_buffer.clone()), Some(surface_buffer.clone())];
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(recipe.vertex),
                layout: Some(if recipe.model { &model_layout } else { &backdrop_layout }),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(recipe.vertex),
                    compilation_options: Default::default(),
                    buffers: if recipe.model { &buffers } else { &[] },
                },
                primitive: wgpu::PrimitiveState { topology: recipe.topology, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!recipe.clear),
                    // Un calque est posé exactement sur une surface : à profondeur égale, il passe.
                    depth_compare: Some(CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(recipe.fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: recipe.clear.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let (list, strip) = (PrimitiveTopology::TriangleList, PrimitiveTopology::TriangleStrip);

        // Sans surface : pour les ombres, la profondeur seule ; pour le studio, les zones.
        let bare_layout = layout(&[&layouts.view]);
        let zones = [Some(ZONES.into())];
        let bare = |vertex: &str, model: bool, fragment: Option<&str>| {
            let (format, depth_compare) = match fragment {
                None => (SHADOW, CompareFunction::LessEqual),
                Some(_) => (DEPTH, CompareFunction::GreaterEqual),
            };
            let buffers = [Some(shape_buffer.clone())];
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(&bare_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: if model { &buffers } else { &[] },
                },
                primitive: wgpu::PrimitiveState {
                    topology: if vertex == "ground_vertex" { strip } else { list },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(depth_compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: fragment.map(|fragment| wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &zones,
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let made = |vertex, fragment, topology| Recipe { vertex, fragment, model: false, topology, clear: false };
        Self {
            figure_shadow: bare("shadow_vertex", true, None),
            wall_shadow: bare("wall_shadow_vertex", false, None),
            zone: bare("zone_vertex", true, Some("zone_fragment")),
            hands_zone: bare("hands_zone_vertex", true, Some("nobody_fragment")),
            wall_zone: bare("wall_vertex", false, Some("nobody_fragment")),
            ground_zone: bare("ground_vertex", false, Some("nobody_fragment")),
            sky: image(made("sky_vertex", "sky_fragment", list)),
            ground: image(made("ground_vertex", "ground_fragment", strip)),
            wall: image(made("wall_vertex", "wall_fragment", list)),
            sprite: image(Recipe { clear: true, ..made("sprite_vertex", "sprite_fragment", strip) }),
            solid: image(SOLID),
            clear: image(Recipe { fragment: "clear_fragment", clear: true, ..SOLID }),
            hands: image(Recipe { vertex: "hands_vertex", ..SOLID }),
            clear_hands: image(Recipe { vertex: "hands_vertex", fragment: "clear_fragment", clear: true, ..SOLID }),
        }
    }
}

fn buffer<T: Zeroable>(attributes: &[wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'_> {
    debug_assert_eq!(attributes.iter().map(|a| VertexFormat::size(&a.format)).sum::<u64>(), size_of::<T>() as u64);
    wgpu::VertexBufferLayout {
        array_stride: size_of::<T>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes,
    }
}

#[cfg(test)]
mod tests {
    use wgpu::naga::front::wgsl;
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

    use super::*;

    #[test]
    fn the_shaders_are_valid() {
        let module = wgsl::parse_str(SHADERS).unwrap_or_else(|error| panic!("{}", error.emit_to_string(SHADERS)));
        let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
        validator.validate(&module).unwrap_or_else(|error| panic!("{}", error.emit_to_string(SHADERS)));
    }
}
