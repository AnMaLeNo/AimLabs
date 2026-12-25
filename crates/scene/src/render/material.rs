//! Les matières du catalogue sur la carte graphique : leurs textures et leurs nombres, en un seul lot à lier.

use aimlabs_assets::catalog::{Finish, Material};
use aimlabs_assets::{Catalog, Error};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;
use wgpu::{BufferUsages, TextureFormat, TextureUsages};

use super::Layouts;
use crate::gpu::Gpu;
use crate::model::texture::{self, Picture, Texture};

/// Le voile des yeux n'a qu'une couleur : il est lisse, comme un œil mouillé.
const EYE: Finish = Finish { orm: None, metallic: 0.0, roughness: 0.2 };

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    tint: Vec3,
    opacity: f32,
    glow: Vec3,
    metallic: f32,
    roughness: f32,
    unused: [f32; 3],
}

/// Les textures et les nombres d'une matière, lus et réduits, pas encore envoyés.
struct Recipe {
    uniform: MaterialUniform,
    color: Texture,
    relief: Texture,
    glow: Texture,
}

/// Lit une matière, ses textures ramenées à `limit` pixels de côté au plus, et l'envoie à la carte graphique.
pub(crate) fn load(
    gpu: &Gpu,
    layouts: &Layouts,
    catalog: &Catalog,
    material: &Material,
    limit: usize,
) -> Result<wgpu::BindGroup, Error> {
    Ok(send(gpu, layouts, read(catalog, material, limit)?))
}

fn send(gpu: &Gpu, layouts: &Layouts, recipe: Recipe) -> wgpu::BindGroup {
    let uniform = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("matière"),
        contents: bytemuck::bytes_of(&recipe.uniform),
        usage: BufferUsages::UNIFORM,
    });
    let [color, relief, glow] = [recipe.color, recipe.relief, recipe.glow].map(|texture| upload(gpu, &texture));
    let resources = [
        uniform.as_entire_binding(),
        wgpu::BindingResource::Sampler(&layouts.material_sampler),
        wgpu::BindingResource::TextureView(&color),
        wgpu::BindingResource::TextureView(&relief),
        wgpu::BindingResource::TextureView(&glow),
    ];
    super::bind(gpu, "matière", &layouts.material, resources)
}

fn uniform(tint: [f32; 3], opacity: f32, finish: &Finish, glow: [f32; 3]) -> MaterialUniform {
    MaterialUniform {
        tint: tint.into(),
        opacity,
        glow: glow.into(),
        metallic: finish.metallic,
        roughness: finish.roughness,
        unused: [0.0; 3],
    }
}

fn read(catalog: &Catalog, material: &Material, limit: usize) -> Result<Recipe, Error> {
    let open = |file: &String, srgb| Picture::open(&catalog.path(file), srgb, limit);
    let color_of = |file: &Option<String>| file.as_ref().map(|file| open(file, true)).transpose();
    let data_of = |file: &Option<String>| file.as_ref().map(|file| open(file, false)).transpose();
    let white = || Picture::plain([u16::MAX; 4]);
    let dark = || texture::plain(white(), false);
    Ok(match material {
        Material::Solid { color, tint, normal, finish, glow } => {
            let orm = data_of(&finish.orm)?;
            Recipe {
                uniform: uniform(*tint, 1.0, finish, glow.as_ref().map_or([0.0; 3], |glow| glow.color)),
                color: texture::solid_color(color_of(color)?.unwrap_or_else(white), orm.as_ref()),
                relief: texture::relief(data_of(normal)?, orm.as_ref()),
                glow: match glow {
                    Some(glow) => texture::plain(open(&glow.texture, glow.srgb)?, true),
                    None => dark(),
                },
            }
        }
        Material::Glass { color, tint, opacity, finish } => Recipe {
            uniform: uniform(*tint, *opacity, finish, [0.0; 3]),
            color: texture::solid_color(color_of(color)?.unwrap_or_else(white), None),
            relief: texture::relief(None, data_of(&finish.orm)?.as_ref()),
            glow: dark(),
        },
        Material::Decal { color, normal, finish } => Recipe {
            uniform: uniform([1.0; 3], 1.0, finish, [0.0; 3]),
            color: texture::layer_color(open(color, true)?),
            relief: texture::relief(data_of(normal)?, data_of(&finish.orm)?.as_ref()),
            glow: dark(),
        },
        Material::Eye { color } => Recipe {
            uniform: uniform([1.0; 3], 1.0, &EYE, [0.0; 3]),
            color: texture::layer_color(open(color, true)?),
            relief: texture::relief(None, None),
            glow: dark(),
        },
        Material::Light { color } => Recipe {
            uniform: uniform([0.0; 3], 1.0, &Finish { orm: None, metallic: 0.0, roughness: 1.0 }, *color),
            color: texture::plain(white(), true),
            relief: texture::relief(None, None),
            glow: dark(),
        },
    })
}

/// Une matière mate et unie, sans fichier.
pub(crate) fn plain(gpu: &Gpu, layouts: &Layouts, tint: Vec3) -> wgpu::BindGroup {
    let finish = Finish { orm: None, metallic: 0.0, roughness: 0.8 };
    let white = || Picture::plain([u16::MAX; 4]);
    let recipe = Recipe {
        uniform: uniform(tint.into(), 1.0, &finish, [0.0; 3]),
        color: texture::solid_color(white(), None),
        relief: texture::relief(None, None),
        glow: texture::plain(white(), false),
    };
    send(gpu, layouts, recipe)
}

/// Envoie une texture sans retenir la file de la carte graphique, dont le jeu se sert pendant ce temps : la copie se
/// prépare dans un tampon à part.
fn upload(gpu: &Gpu, texture: &Texture) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width: texture.width, height: texture.height, depth_or_array_layers: 1 };
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("matière"),
        size,
        mip_level_count: texture.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if texture.srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // Chaque ligne d'une copie commence à un multiple de 256 octets.
    let row = |width: u32| (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let mut content = Vec::new();
    let mut copies = Vec::new();
    for (level, pixels) in (0..).zip(&texture.levels) {
        let size = size.mip_level_size(level, wgpu::TextureDimension::D2);
        copies.push((level, content.len() as u64, size));
        for line in pixels.chunks_exact(size.width as usize * 4) {
            content.extend_from_slice(line);
            content.resize(content.len().next_multiple_of(row(1) as usize), 0);
        }
    }
    let staging = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("copie d'une texture"),
        contents: &content,
        // Sans `MAP_WRITE`, wgpu passerait par une copie de plus, dans la file du jeu.
        usage: BufferUsages::COPY_SRC | BufferUsages::MAP_WRITE,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    for (mip_level, offset, size) in copies {
        encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset,
                    bytes_per_row: Some(row(size.width)),
                    rows_per_image: None,
                },
            },
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            size,
        );
    }
    gpu.queue.submit([encoder.finish()]);
    target.create_view(&Default::default())
}
