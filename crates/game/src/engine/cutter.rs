//! Découpe l'image du programme de visée sur la carte graphique, avant tout ce qu'on pose dessus pour le joueur.

use aimlabs_bridge::View as Cutting;
use bytemuck::{Pod, Zeroable, bytes_of};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferDescriptor,
    BufferUsages, CommandEncoder, ComputePassDescriptor, ComputePipeline, ComputePipelineDescriptor, Device, Queue,
    include_wgsl,
};

use super::screen::ScreenTexture;

pub struct Cutter {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
    order: Buffer,
    /// Ce qui est prêt pour la découpe d'avant : elle est presque toujours la même.
    ready: Option<Ready>,
}

struct Ready {
    cutting: Cutting,
    screen: ScreenTexture,
    group: BindGroup,
    packed: Buffer,
}

/// Le rectangle à découper, tel que le lit `cut.wgsl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Order {
    origin: [u32; 2],
    region: [u32; 2],
    image: [u32; 2],
}

/// Pixels traités par groupe d'appels, et groupes par ligne : voir `cut.wgsl`.
const PIXELS_PER_GROUP: u32 = 4 * 64;
const GROUPS_PER_ROW: u32 = 1024;

impl Cutter {
    pub fn new(device: &Device) -> Self {
        let shader = device.create_shader_module(include_wgsl!("cut.wgsl"));
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("découpe"),
            layout: None,
            module: &shader,
            entry_point: Some("pack"),
            compilation_options: Default::default(),
            cache: None,
        });
        let order = device.create_buffer(&BufferDescriptor {
            label: Some("découpe"),
            size: size_of::<Order>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { layout: pipeline.get_bind_group_layout(0), pipeline, order, ready: None }
    }

    /// Découpe, et rend le tampon où seront les octets, sur la carte graphique.
    pub fn cut(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        screen: &ScreenTexture,
        cutting: &Cutting,
    ) -> &Buffer {
        let same = |ready: &Ready| ready.cutting == *cutting && ready.screen == *screen;
        if !self.ready.as_ref().is_some_and(same) {
            let image = [cutting.image.width, cutting.image.height];
            queue.write_buffer(
                &self.order,
                0,
                bytes_of(&Order { origin: cutting.origin, region: cutting.region, image }),
            );
            let packed = device.create_buffer(&BufferDescriptor {
                label: Some("image du programme"),
                size: packed_len(cutting),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("découpe"),
                layout: &self.layout,
                entries: &[
                    BindGroupEntry { binding: 0, resource: self.order.as_entire_binding() },
                    BindGroupEntry { binding: 1, resource: BindingResource::TextureView(&screen.bytes) },
                    BindGroupEntry { binding: 2, resource: BindingResource::TextureView(&screen.light) },
                    BindGroupEntry { binding: 3, resource: packed.as_entire_binding() },
                ],
            });
            self.ready = Some(Ready { cutting: *cutting, screen: screen.clone(), group, packed });
        }
        let Some(ready) = &self.ready else { unreachable!("préparé juste au-dessus") };
        let groups = (cutting.image.width * cutting.image.height).div_ceil(PIXELS_PER_GROUP);
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &ready.group, &[]);
        pass.dispatch_workgroups(groups.min(GROUPS_PER_ROW), groups.div_ceil(GROUPS_PER_ROW), 1);
        drop(pass);
        &ready.packed
    }
}

/// La place que prend l'image sur la carte graphique, qui écrit quatre pixels à la fois.
pub fn packed_len(cutting: &Cutting) -> u64 {
    u64::from((cutting.image.width * cutting.image.height).div_ceil(4)) * 12
}
