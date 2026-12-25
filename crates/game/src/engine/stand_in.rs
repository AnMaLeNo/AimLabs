//! PROVISOIRE : un décor de fortune en attendant `aimlabs-scene`.
use aimlabs_core::view::focal;
use aimlabs_scene::Picture;
use glam::Vec3;
use wgpu::util::DeviceExt;
use wgpu::*;

use super::screen::ScreenTexture;

pub struct StandIn {
    pipeline: RenderPipeline,
}

impl StandIn {
    pub fn new(device: &Device) -> Self {
        let module = device.create_shader_module(include_wgsl!("stand_in.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("all"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("paint"),
                compilation_options: Default::default(),
                targets: &[Some(ScreenTexture::LIGHT_FORMAT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline }
    }

    pub fn draw(&self, device: &Device, encoder: &mut CommandEncoder, screen: &ScreenTexture, picture: &Picture) {
        let [width, height] = screen.size();
        let turn = picture.view.rotation();
        let v = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        let mut bodies = vec![];
        for figure in picture.figures.iter().filter(|figure| figure.shown) {
            let hit = figure.since_hit.map_or(0.0, |since| (1.0 - since * 4.0).max(0.0));
            bodies.push([v(figure.position - Vec3::Y * figure.sink, 1.0), [hit, 0.0, 0.0, 0.0]]);
        }
        for wall in &picture.walls {
            bodies.push([v(wall.center, 1.0), v(wall.size / 2.0, 1.0)]);
        }
        let count = bodies.len() as u32;
        bodies.resize(64, [[0.0; 4]; 2]);
        let mut view: Vec<u8> = bytemuck::cast_slice(&[
            v(picture.view.eye, 0.0),
            v(turn * Vec3::X, 0.0),
            v(turn * Vec3::Y, 0.0),
            v(turn * Vec3::NEG_Z, 0.0),
            [width as f32, height as f32, focal(height), 0.0],
        ])
        .to_vec();
        view.extend(bytemuck::cast_slice(&[count, 0, 0, 0]));
        let buffer = |contents: &[u8]| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents,
                usage: BufferUsages::UNIFORM,
            })
        };
        let (view, bodies) = (buffer(&view), buffer(bytemuck::cast_slice(&bodies)));
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry { binding: 0, resource: view.as_entire_binding() },
                BindGroupEntry { binding: 1, resource: bodies.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &screen.light,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}
