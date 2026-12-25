//! Le mannequin de la simulation, dessiné : il tient la place d'un personnage qui se charge ou qui manque.

use aimlabs_core::hit::Zone;
use aimlabs_core::shape::Shape;
use glam::{Affine3A, Quat, Vec2, Vec3};

use crate::model::glb::Piece;
use crate::model::mesh::Mesh;
use crate::model::rig::{Local, Node, Rig};
use crate::model::{Model, Nature};
use crate::render::{Layouts, material};
use crate::upload::{Full, Uploader};

const TINT: Vec3 = Vec3::new(0.45, 0.47, 0.5);

pub(crate) fn build(uploader: &Uploader, layouts: &Layouts) -> Result<Model, Full> {
    let shape = Shape::mannequin();
    let (corners, zones): (Vec<[Vec3; 3]>, Vec<Zone>) = shape.triangles().unzip();
    let positions: Vec<Vec3> = corners.iter().flatten().copied().collect();
    let faces = corners.iter().map(|[a, b, c]| (b - a).cross(c - a));
    let faces: Vec<Vec3> = faces.flat_map(|normal| [normal; 3]).collect();
    // Une surface lisse : en un même point, la normale est la moyenne de celles des triangles.
    let around = |at: Vec3| positions.iter().zip(&faces).filter(move |(other, _)| other.distance_squared(at) < 1e-8);
    let normals = positions.iter().map(|&at| around(at).map(|(_, face)| *face).sum::<Vec3>().normalize_or(Vec3::Y));
    let count = positions.len();
    let piece = Piece {
        normals: normals.collect(),
        uvs: vec![Vec2::ZERO; count],
        color_uvs: None,
        triangles: (0..count as u32).collect::<Vec<_>>().as_chunks().0.to_vec(),
        skin: None,
        carriers: vec![(0, Affine3A::IDENTITY)],
        bones: vec![[0; 4]; count],
        weights: vec![[1.0, 0.0, 0.0, 0.0]; count],
        positions,
    };
    let mut mesh = Mesh::default();
    let zones: Vec<Zone> = zones.into_iter().flat_map(|zone| [zone; 3]).collect();
    mesh.add(&piece, &[0], &zones, false);

    let local = Local { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };
    let node = Node { name: "mannequin", above: None, local, animated: false };
    let rig = Rig::new(&[node], &piece.carriers, &[]);
    let skin = material::plain(uploader, layouts, TINT)?;
    let parts = vec![(Nature::Solid, 0..mesh.indices.len() as u32, skin.into())];
    Model::new(uploader, rig, &mesh, parts)
}
