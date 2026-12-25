//! Un modèle prêt à être dessiné : son squelette, ses clips, et sa surface sur la carte graphique.

pub(crate) mod assembly;
pub(crate) mod clip;
pub(crate) mod glb;
pub(crate) mod mesh;
pub(crate) mod rig;
pub(crate) mod texture;

use std::ops::Range;
use std::sync::Arc;

use wgpu::{BufferUsages, IndexFormat};

use crate::upload::{Full, Uploader};
use mesh::Mesh;
use rig::Rig;

pub(crate) struct Model {
    pub rig: Rig,
    pub parts: Vec<ModelPart>,
    /// Les triangles sont rangés par nature : d'abord ceux qui portent une ombre, jusqu'à ce nombre d'indices…
    pub solid: u32,
    /// … puis les vitres : jusqu'ici, tout ce qu'une balle peut toucher.
    pub touchable: u32,
    shapes: wgpu::Buffer,
    surfaces: wgpu::Buffer,
    indices: wgpu::Buffer,
}

/// Des triangles faits de la même matière.
pub(crate) struct ModelPart {
    pub indices: Range<u32>,
    pub material: Arc<wgpu::BindGroup>,
    /// Une vitre ou un calque : on voit derrière.
    pub clear: bool,
    /// Pièce de rechange : ne se voit que dans la main.
    pub spare: bool,
}

/// Ce qu'une partie fait de la lumière et des balles, dans l'ordre où elles se rangent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Nature {
    Solid,
    Glass,
    /// Un calque : posé sur une surface, il n'ajoute rien à la forme.
    Layer,
    /// Une pièce de rechange, opaque.
    Spare,
}

impl Model {
    /// `parts`, dans l'ordre de leur nature.
    pub fn new(
        uploader: &Uploader,
        rig: Rig,
        mesh: &Mesh,
        parts: Vec<(Nature, Range<u32>, Arc<wgpu::BindGroup>)>,
    ) -> Result<Self, Full> {
        let end = |last: Nature| {
            let before = parts.iter().filter(|(nature, ..)| *nature <= last);
            before.map(|(_, indices, _)| indices.end).max().unwrap_or(0)
        };
        Ok(Self {
            rig,
            solid: end(Nature::Solid),
            touchable: end(Nature::Glass),
            parts: parts
                .into_iter()
                .map(|(nature, indices, material)| ModelPart {
                    indices,
                    material,
                    clear: matches!(nature, Nature::Glass | Nature::Layer),
                    spare: nature == Nature::Spare,
                })
                .collect(),
            shapes: uploader.buffer("formes", BufferUsages::VERTEX, &mesh.shapes)?,
            surfaces: uploader.buffer("surfaces", BufferUsages::VERTEX, &mesh.surfaces)?,
            indices: uploader.buffer("triangles", BufferUsages::INDEX, &mesh.indices)?,
        })
    }

    pub fn bind_shape(&self, pass: &mut wgpu::RenderPass) {
        pass.set_vertex_buffer(0, self.shapes.slice(..));
        pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
    }

    pub fn bind_surface(&self, pass: &mut wgpu::RenderPass) {
        pass.set_vertex_buffer(1, self.surfaces.slice(..));
    }
}
