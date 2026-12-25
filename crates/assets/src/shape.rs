//! La forme exacte d'un personnage : les triangles qu'on voit, et la partie du corps à laquelle chacun appartient.

use aimlabs_core::hit::Zone;
use glam::Vec3;

use crate::Error;
use crate::catalog::{Catalog, Material, Model};
use crate::glb::{Glb, Pose};

/// Un personnage en pose neutre, dans le repère de son modèle : en mètres, les pieds en y = 0, face à +Z.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentShape {
    pub positions: Vec<Vec3>,
    /// Trois indices de `positions`, dans le sens inverse des aiguilles d'une montre vu du dehors.
    pub triangles: Vec<[u32; 3]>,
    /// La zone de chaque triangle.
    pub zones: Vec<Zone>,
    /// La zone de chaque sommet de chaque morceau dessiné, dans l'ordre du fichier GLB : de quoi peindre les zones sur le
    /// modèle lui-même. Un triangle a la zone de la majorité de ses sommets.
    pub parts: Vec<PartZones>,
}

/// Les zones des sommets d'une primitive du fichier GLB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartZones {
    pub mesh: usize,
    pub primitive: usize,
    pub zones: Vec<Zone>,
}

impl Catalog {
    /// La forme du personnage `id`, telle que la dessine son clip neutre.
    pub fn shape(&self, id: &str) -> Result<AgentShape, Error> {
        let agent = self.agent(id)?;
        let glb = Glb::open(self.path(&agent.body.file))?;
        let pose = glb.pose(&agent.body, Some(&agent.neutral))?;
        let anatomy = Anatomy::new(&glb, &agent.body, &pose)?;

        let mut shape = AgentShape::default();
        for part in &agent.body.parts {
            let piece = glb.piece(part)?;
            let positions = pose.place(&piece);
            let vertices = positions.iter().enumerate();
            let zones: Vec<Zone> =
                vertices.map(|(vertex, &position)| anatomy.zone(position, piece.held_by(vertex))).collect();
            if !self.materials.get(&part.material).is_some_and(Material::is_overlay) {
                let first = shape.positions.len() as u32;
                for triangle in piece.triangles {
                    let [a, b, c] = triangle.map(|index| positions[index as usize]);
                    // Une pièce cachée est réduite à un point : ses triangles n'ont pas de surface.
                    if (b - a).cross(c - a) != Vec3::ZERO {
                        shape.triangles.push(triangle.map(|index| first + index));
                        shape.zones.push(majority(triangle.map(|index| zones[index as usize])));
                    }
                }
                shape.positions.extend(positions);
            }
            shape.parts.push(PartZones { mesh: part.mesh, primitive: part.primitive, zones });
        }
        Ok(shape)
    }
}

fn majority([a, b, c]: [Zone; 3]) -> Zone {
    if b == c { b } else { a }
}

/// Ce qui fait la tête, les bras et le corps d'un personnage.
///
/// La tête est ce qu'un joueur appelle ainsi : le visage et le crâne avec tout ce qu'ils portent (cheveux, chapeau,
/// capuche levée, masque), du menton au sommet. Une tresse ou une queue de cheval cesse d'en faire partie quand elle
/// descend plus bas que le menton. Le cou est du corps ; les bras commencent à l'épaule.
struct Anatomy {
    /// La zone de chaque nœud.
    zones: Vec<Zone>,
    /// Hauteur en dessous de laquelle rien n'est plus la tête.
    chin: f32,
}

/// De l'os de la tête, à la base du crâne, au point le plus bas du menton, il y a 7 à 11 cm selon les personnages.
const CHIN_DROP: f32 = 0.12;

impl Anatomy {
    fn new(glb: &Glb, body: &Model, pose: &Pose) -> Result<Self, Error> {
        let head = glb.bone(&body.skeleton, "Head")?;
        let named = |node: usize| match glb.node(node).name()? {
            // Chez les personnages récents, une partie du crâne et du visage tient à un os jumeau.
            "Head" | "Head_CS" => Some(Zone::Head),
            "L_Shoulder" | "R_Shoulder" => Some(Zone::Arm),
            // Eux ont aussi des muscles du cou parmi les os du visage.
            name if name.contains("Neck") => Some(Zone::Body),
            _ => None,
        };
        let zone = |node| pose.lineage(node).find_map(named).unwrap_or(Zone::Body);
        Ok(Self { zones: (0..glb.nodes().len()).map(zone).collect(), chin: pose.origin(head).y - CHIN_DROP })
    }

    /// La zone d'un sommet : celle des os qui le portent le plus.
    fn zone(&self, position: Vec3, carriers: [(usize, f32); 4]) -> Zone {
        let weight = |zone| -> f32 {
            carriers.iter().filter(|(node, _)| self.zones[*node] == zone).map(|(_, weight)| weight).sum()
        };
        let [head, arm, body] = [Zone::Head, Zone::Arm, Zone::Body].map(weight);
        if head > arm.max(body) && position.y > self.chin {
            Zone::Head
        } else if arm > body {
            Zone::Arm
        } else {
            Zone::Body
        }
    }
}
