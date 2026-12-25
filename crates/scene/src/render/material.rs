//! Les matières du catalogue sur la carte graphique : leurs textures et leurs nombres, en un seul lot à lier.

use aimlabs_assets::catalog::{Finish, Material};
use aimlabs_assets::{Catalog, Error};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::BufferUsages;

use super::Layouts;
use crate::library::Trouble;
use crate::model::texture::{self, Picture, Texture};
use crate::upload::{Full, Uploader};

/// Les lumières du catalogue sont réglées pour l'exposition du site, 0,5 ; celle du jeu est de 0,6.
const GLOW: f32 = 0.5 / 0.6;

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
    uploader: &Uploader,
    layouts: &Layouts,
    catalog: &Catalog,
    material: &Material,
    limit: usize,
) -> Result<wgpu::BindGroup, Trouble> {
    Ok(send(uploader, layouts, &read(catalog, material, limit)?)?)
}

fn send(uploader: &Uploader, layouts: &Layouts, recipe: &Recipe) -> Result<wgpu::BindGroup, Full> {
    let uniform = uploader.buffer("matière", BufferUsages::UNIFORM, &[recipe.uniform])?;
    let color = uploader.texture(&recipe.color)?;
    let relief = uploader.texture(&recipe.relief)?;
    let glow = uploader.texture(&recipe.glow)?;
    let resources = [
        uniform.as_entire_binding(),
        wgpu::BindingResource::Sampler(&layouts.material_sampler),
        wgpu::BindingResource::TextureView(&color),
        wgpu::BindingResource::TextureView(&relief),
        wgpu::BindingResource::TextureView(&glow),
    ];
    Ok(super::bind(uploader.gpu(), "matière", &layouts.material, resources))
}

fn uniform(tint: [f32; 3], opacity: f32, finish: &Finish, glow: [f32; 3]) -> MaterialUniform {
    MaterialUniform {
        tint: tint.into(),
        opacity,
        glow: Vec3::from(glow) * GLOW,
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
pub(crate) fn plain(uploader: &Uploader, layouts: &Layouts, tint: Vec3) -> Result<wgpu::BindGroup, Full> {
    let finish = Finish { orm: None, metallic: 0.0, roughness: 0.8 };
    let white = || Picture::plain([u16::MAX; 4]);
    let recipe = Recipe {
        uniform: uniform(tint.into(), 1.0, &finish, [0.0; 3]),
        color: texture::solid_color(white(), None),
        relief: texture::relief(None, None),
        glow: texture::plain(white(), false),
    };
    send(uploader, layouts, &recipe)
}
