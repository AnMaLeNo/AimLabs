//! Les personnages, chaque sommet peint de la couleur que lui donne sa texture.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::path::Path;

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::Material;
use aimlabs_core::hit::Zone;
use glam::{Vec2, Vec3};
use image::RgbImage;
use rayon::prelude::*;

/// Un personnage en pose neutre : les pieds à l'origine, face à +Z, en mètres.
pub struct Figure {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// En RVB linéaire.
    pub colors: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub heads: Vec<bool>,
    /// Le milieu de la tête et le sommet du corps.
    pub head: Vec3,
    pub height: f32,
    /// Le même, en bien moins de triangles.
    pub coarse: Option<Box<Figure>>,
}

pub fn load(dir: &Path) -> Result<Vec<Figure>, Box<dyn Error + Send + Sync>> {
    let catalog = Catalog::open(dir)?;
    let agents: Vec<&String> = catalog.agents.keys().collect();
    agents.into_par_iter().map(|id| figure(&catalog, id)).collect()
}

fn figure(catalog: &Catalog, id: &str) -> Result<Figure, Box<dyn Error + Send + Sync>> {
    let shape = catalog.shape(id)?;
    let body = &catalog.agent(id)?.body;
    let glb = gltf::Gltf::open(catalog.path(&body.file))?;

    // Les sommets de `shape` sont ceux des morceaux dessinés, dans l'ordre du fichier.
    let mut textures: BTreeMap<&str, RgbImage> = BTreeMap::new();
    let mut colors = Vec::with_capacity(shape.positions.len());
    for part in &body.parts {
        let material = &catalog.materials[&part.material];
        let (file, tint) = match material {
            Material::Solid { color, tint, .. } | Material::Glass { color, tint, .. } => (color.as_deref(), *tint),
            Material::Light { color } => (None, *color),
            Material::Decal { .. } | Material::Eye { .. } => continue,
        };
        let primitive = glb.meshes().nth(part.mesh).and_then(|mesh| mesh.primitives().nth(part.primitive));
        let primitive = primitive.ok_or("un morceau du catalogue n'est pas dans son fichier")?;
        let reader = primitive.reader(|_| glb.blob.as_deref());
        let places = reader.read_tex_coords(0).ok_or("un morceau n'a pas de coordonnées de texture")?;
        if let Some(file) = file
            && !textures.contains_key(file)
        {
            textures.insert(file, image::open(catalog.path(file))?.to_rgb8());
        }
        let texture = file.map(|file| &textures[file]);
        colors.extend(
            places
                .into_f32()
                .map(|place| texture.map_or(Vec3::ONE, |texture| look_up(texture, place.into())) * Vec3::from(tint)),
        );
    }
    assert_eq!(colors.len(), shape.positions.len(), "{id} : les couleurs ne suivent pas les sommets");

    let mut normals = vec![Vec3::ZERO; shape.positions.len()];
    for triangle in &shape.triangles {
        let [a, b, c] = triangle.map(|index| shape.positions[index as usize]);
        triangle.iter().for_each(|index| normals[*index as usize] += (b - a).cross(c - a));
    }
    normals.iter_mut().for_each(|normal| *normal = normal.normalize_or(Vec3::Y));

    let heads: Vec<bool> = shape.zones.iter().map(|zone| *zone == Zone::Head).collect();
    let of_head = shape.triangles.iter().zip(&heads).filter(|(_, head)| **head).flat_map(|(triangle, _)| triangle);
    let (low, high) = of_head.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), index| {
        let point = shape.positions[*index as usize];
        (low.min(point), high.max(point))
    });
    let height = shape.positions.iter().map(|point| point.y).fold(0.0, f32::max);
    let mut figure = Figure {
        head: (low + high) / 2.0,
        height,
        positions: shape.positions,
        normals,
        colors,
        triangles: shape.triangles,
        heads,
        coarse: None,
    };
    figure.coarse = Some(Box::new(figure.simplified(0.012)));
    Ok(figure)
}

impl Figure {
    /// Confond les sommets d'un même cube de `size` mètres de côté.
    fn simplified(&self, size: f32) -> Self {
        let mut cubes: HashMap<[i32; 3], u32> = HashMap::new();
        let mut merged: Vec<(Vec3, Vec3, Vec3, f32)> = Vec::new();
        let mut place = Vec::with_capacity(self.positions.len());
        for ((position, normal), color) in self.positions.iter().zip(&self.normals).zip(&self.colors) {
            let cube = (*position / size).floor().as_ivec3().to_array();
            let index = *cubes.entry(cube).or_insert_with(|| {
                merged.push(Default::default());
                merged.len() as u32 - 1
            });
            let sum = &mut merged[index as usize];
            *sum = (sum.0 + *position, sum.1 + *normal, sum.2 + *color, sum.3 + 1.0);
            place.push(index);
        }
        let (mut triangles, mut heads) = (Vec::new(), Vec::new());
        for (triangle, head) in self.triangles.iter().zip(&self.heads) {
            let [a, b, c] = triangle.map(|corner| place[corner as usize]);
            if a != b && b != c && a != c {
                triangles.push([a, b, c]);
                heads.push(*head);
            }
        }
        Self {
            positions: merged.iter().map(|sum| sum.0 / sum.3).collect(),
            normals: merged.iter().map(|sum| sum.1.normalize_or(Vec3::Y)).collect(),
            colors: merged.iter().map(|sum| sum.2 / sum.3).collect(),
            triangles,
            heads,
            head: self.head,
            height: self.height,
            coarse: None,
        }
    }
}

/// La couleur moyenne de quelques texels autour de ce point : un sommet parle pour ce qui l'entoure.
fn look_up(texture: &RgbImage, place: Vec2) -> Vec3 {
    let size = Vec2::new(texture.width() as f32, texture.height() as f32);
    let mut sum = Vec3::ZERO;
    for (dx, dy) in [(0.0, 0.0), (3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)] {
        let at = (place * size + Vec2::new(dx, dy)).rem_euclid(size);
        let pixel = texture.get_pixel((at.x as u32).min(texture.width() - 1), (at.y as u32).min(texture.height() - 1));
        sum += Vec3::from(pixel.0.map(|channel| (f32::from(channel) / 255.0).powf(2.2)));
    }
    sum / 5.0
}
