//! Un modèle du catalogue assemblé à partir de son fichier : les pièces accrochées, les triangles rangés, les os utiles.

use std::collections::HashMap;
use std::ops::Range;

use aimlabs_assets::catalog::{self, Catalog, Material, Part};
use aimlabs_assets::glb::{Glb, Piece, carried};
use aimlabs_assets::{Error, PartZones};
use glam::{Affine3A, Vec3};

use super::Nature;
use super::mesh::Mesh;
use super::rig::Rig;

pub(crate) struct Assembly<'a> {
    pub rig: Rig,
    pub mesh: Mesh,
    /// Dans l'ordre de leur nature : leurs triangles, et le nom de leur matière.
    pub parts: Vec<(Nature, Range<u32>, &'a str)>,
    pub skin: Skin,
}

/// Les sommets qu'une balle peut rencontrer, au repos, dans l'ordre où [`aimlabs_assets::AgentShape`] les donne.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Skin {
    positions: Vec<Vec3>,
    bones: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}

/// `zones` : celles des sommets de chaque morceau du modèle, si c'est un personnage. `wanted` : des nœuds dont on voudra
/// connaître la place, en plus de ceux qui portent la surface.
pub(crate) fn assemble<'a>(
    catalog: &Catalog,
    glb: &Glb,
    model: &'a catalog::Model,
    zones: &[PartZones],
    wanted: &[&str],
) -> Result<Assembly<'a>, Error> {
    let mut order: Vec<(Nature, &Part, Option<&PartZones>)> =
        (0..).zip(&model.parts).map(|(index, part)| (nature(catalog, part), part, zones.get::<usize>(index))).collect();

    let mut bones = Bones::default();
    let mut skin = Skin::default();
    let mut pieces = Vec::new();
    for (nature, part, zones) in &order {
        let piece = glb.piece(part)?;
        let places = bones.places(&piece);
        if *nature < Nature::Layer {
            skin.add(&piece, &places);
        }
        pieces.push((*nature, piece, places, *zones));
    }

    // Le tri garde l'ordre du catalogue entre deux morceaux de même nature.
    order.sort_by_key(|(nature, ..)| *nature);
    pieces.sort_by_key(|(nature, ..)| *nature);
    let mut mesh = Mesh::default();
    let mut parts = Vec::new();
    for ((nature, part, _), (_, piece, places, zones)) in order.iter().zip(&pieces) {
        let first = mesh.indices.len() as u32;
        let decal = matches!(catalog.materials.get(&part.material), Some(Material::Decal { .. }));
        mesh.add(piece, places, zones.map_or(&[], |part| &part.zones), decal);
        parts.push((*nature, first..mesh.indices.len() as u32, part.material.as_str()));
    }

    let wanted = wanted.iter().map(|name| glb.bone(&model.skeleton, name).or_else(|_| glb.node_named(name)));
    let rig = Rig::new(&glb.joints(model)?, &bones.carriers, &wanted.collect::<Result<Vec<_>, _>>()?);
    Ok(Assembly { rig, mesh, parts, skin })
}

fn nature(catalog: &Catalog, part: &Part) -> Nature {
    match catalog.materials.get(&part.material) {
        _ if part.spare => Nature::Spare,
        Some(Material::Glass { .. }) => Nature::Glass,
        Some(material) if material.is_overlay() => Nature::Layer,
        _ => Nature::Solid,
    }
}

/// Les os qui portent au moins un sommet : une part seulement de ceux du fichier. Les morceaux d'un même squelette se les
/// partagent.
#[derive(Default)]
struct Bones {
    carriers: Vec<(usize, Affine3A)>,
    known: HashMap<(usize, Option<usize>), u16>,
}

impl Bones {
    /// La place dans le modèle de chaque os d'un morceau ; zéro pour ceux qui ne portent rien.
    fn places(&mut self, piece: &Piece) -> Vec<u16> {
        let mut places = vec![0; piece.carriers.len()];
        let mut seen = vec![false; piece.carriers.len()];
        for (bones, weights) in piece.bones.iter().zip(&piece.weights) {
            for (&bone, _) in bones.iter().zip(weights).filter(|(_, weight)| **weight > 0.0) {
                let bone = usize::from(bone);
                if !std::mem::replace(&mut seen[bone], true) {
                    let carrier = piece.carriers[bone];
                    places[bone] = *self.known.entry((carrier.0, piece.skin)).or_insert_with(|| {
                        self.carriers.push(carrier);
                        self.carriers.len() as u16 - 1
                    });
                }
            }
        }
        places
    }
}

impl Skin {
    fn add(&mut self, piece: &Piece, places: &[u16]) {
        self.positions.extend(&piece.positions);
        self.bones.extend(piece.bones.iter().map(|bones| bones.map(|bone| places[usize::from(bone)])));
        self.weights.extend(&piece.weights);
    }

    /// Où sont ses sommets quand ses os sont là.
    pub fn posed(&self, joints: &[Affine3A]) -> Vec<Vec3> {
        carried(&self.positions, &self.bones, &self.weights, joints)
    }
}

#[cfg(test)]
mod tests {
    use aimlabs_assets::Catalog;

    use super::*;
    use crate::model::clip::Clip;

    const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

    /// Ce qui est dessiné est ce qu'une balle touche : le même personnage, au centième de millimètre.
    #[test]
    fn every_agent_stands_as_the_simulation_knows_it() {
        let catalog = Catalog::open(ASSETS).unwrap();
        for (id, agent) in &catalog.agents {
            let shape = catalog.shape(id).unwrap();
            let glb = Glb::open(catalog.path(&agent.body.file)).unwrap();
            let assembly = assemble(&catalog, &glb, &agent.body, &shape.parts, &[]).unwrap();
            let clip = Clip::new(glb.keys(&agent.neutral).unwrap());
            let pose = assembly.rig.pose(&clip, &assembly.rig.bind(&clip), 0.0);
            let posed = assembly.skin.posed(&assembly.rig.carry(&pose));
            assert_eq!(posed.len(), shape.positions.len(), "{id}");
            let gap = posed.iter().zip(&shape.positions).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
            assert!(gap < 1e-5, "{id} : un sommet à {gap} m de sa place");
        }
    }

    #[test]
    fn a_triangle_starts_with_the_corner_that_gives_its_zone() {
        let catalog = Catalog::open(ASSETS).unwrap();
        let agent = &catalog.agents["sage"];
        let shape = catalog.shape("sage").unwrap();
        let glb = Glb::open(catalog.path(&agent.body.file)).unwrap();
        let mesh = assemble(&catalog, &glb, &agent.body, &shape.parts, &[]).unwrap().mesh;
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| mesh.shapes[index as usize].zone);
            assert!(b != c || a == b, "{a} {b} {c}");
        }
    }
}
