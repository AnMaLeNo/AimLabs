//! Un squelette, et ses os dans une position donnée. Rien ici ne touche à la carte graphique.

use aimlabs_assets::catalog::Placement;
use aimlabs_assets::glb::Joint;
use glam::{Affine3A, Vec3};

use super::clip::Clip;

/// À cette distance de sa place, en mètres, une pièce n'est plus portée. Aucun membre ne s'écarte autant de celui qui le
/// porte.
const PUT_AWAY: f32 = 1.2;
/// Plus loin de sa place que cela, une pièce flotte à côté du corps ; plus près, elle y est.
const FLOATING: f32 = 0.1;
const IN_PLACE: f32 = 0.05;

/// Un squelette : des nœuds, chacun après celui dont il dépend.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rig {
    names: Vec<String>,
    /// Les nœuds du squelette principal, les seuls que les clips animent.
    animated: Vec<bool>,
    above: Vec<Option<u16>>,
    resting: Vec<Placement>,
    /// Ce qui porte les sommets : un nœud, et ce qui y ramène un sommet.
    carriers: Vec<(u16, Affine3A)>,
}

/// L'accord entre un clip et un squelette. Un os du clip que le squelette n'a pas est sans objet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Binding {
    /// Le nœud dont chacun dépend, pour ce clip.
    above: Vec<Option<u16>>,
    /// La place de chaque nœud, là où le clip ne la fait pas changer.
    still: Vec<Placement>,
    /// Les nœuds qui bougent, et l'os du clip que suit chacun.
    moving: Vec<(u16, u16)>,
}

/// Un clip et son accord avec un squelette.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bound {
    pub clip: Clip,
    pub binding: Binding,
}

/// Un squelette dans une position : celle de chacun de ses nœuds dans le repère du modèle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pose(Vec<Affine3A>);

impl Binding {
    /// Combien de nœuds suivent le clip.
    #[cfg(test)]
    pub fn moving(&self) -> usize {
        self.moving.len()
    }
}

impl Bound {
    pub fn new(rig: &Rig, clip: Clip) -> Self {
        Self { binding: rig.bind(&clip), clip }
    }

    /// Le squelette `seconds` après le début du clip.
    pub fn pose(&self, rig: &Rig, seconds: f32) -> Pose {
        rig.pose(&self.clip, &self.binding, seconds)
    }
}

impl Pose {
    pub fn node(&self, node: usize) -> Affine3A {
        self.0[node]
    }
}

impl Rig {
    /// `nodes` dans n'importe quel ordre ; ne garde que ceux dont dépendent `carriers` et `wanted`.
    pub fn new(nodes: &[Joint], carriers: &[(usize, Affine3A)], wanted: &[usize]) -> Self {
        let lineage = |node| std::iter::successors(Some(node), |&node: &usize| nodes[node].above).take(nodes.len());
        let mut kept = vec![false; nodes.len()];
        let useful = carriers.iter().map(|(node, _)| node).chain(wanted);
        useful.flat_map(|&node| lineage(node)).for_each(|node| kept[node] = true);
        let mut order: Vec<usize> = (0..nodes.len()).filter(|&node| kept[node]).collect();
        order.sort_by_cached_key(|&node| lineage(node).count());
        let mut places = vec![0; nodes.len()];
        order.iter().zip(0..).for_each(|(&node, place)| places[node] = place);
        Self {
            names: order.iter().map(|&node| nodes[node].name.to_owned()).collect(),
            animated: order.iter().map(|&node| nodes[node].animated).collect(),
            above: order.iter().map(|&node| nodes[node].above.map(|above| places[above])).collect(),
            resting: order.iter().map(|&node| nodes[node].placement).collect(),
            carriers: carriers.iter().map(|&(node, bind)| (places[node], bind)).collect(),
        }
    }

    /// Le nœud de ce nom : celui du squelette principal, ou à défaut celui d'une pièce.
    pub fn node(&self, name: &str) -> Option<usize> {
        self.bone(name).or_else(|| self.names.iter().position(|other| other == name))
    }

    fn bone(&self, name: &str) -> Option<usize> {
        (0..self.names.len()).find(|&node| self.animated[node] && self.names[node] == name)
    }

    pub fn bind(&self, clip: &Clip) -> Binding {
        let mut binding = Binding { above: self.above.clone(), still: self.resting.clone(), moving: Vec::new() };
        for (index, bone) in (0..).zip(&clip.bones) {
            let Some(node) = self.bone(&bone.name) else { continue };
            let local = &mut binding.still[node];
            local.translation = bone.translation.first().unwrap_or(local.translation);
            local.rotation = bone.rotation.first().unwrap_or(local.rotation);
            local.scale = bone.scale.first().unwrap_or(local.scale);
            if bone.translation.moves() || bone.rotation.moves() || bone.scale.moves() {
                binding.moving.push((node as u16, index));
            }
        }
        binding
    }

    /// Comme [`Rig::bind`], pour un clip d'attente, en réparant ce que ce clip fait de deux sortes de pièces, d'après leur
    /// place dans la pose `neutral` :
    /// - celles qu'il garde du début à la fin loin du corps sont réduites à rien : le masque que Yoru vient d'enlever, l'arc
    ///   que Sova a rangé. Dans l'écran pour lequel il a été fait, elles sont hors champ ;
    /// - celles qu'il place par rapport au parent de leur parent y sont accrochées : les goupilles de Raze, que le modèle
    ///   accroche au poignet et le clip au coude.
    pub fn bind_idle(&self, clip: &Clip, neutral: &Binding) -> Binding {
        let mut binding = self.bind(clip);
        for bone in &clip.bones {
            let Some(node) = self.bone(&bone.name).filter(|&node| self.is_worn(node)) else { continue };
            let home = neutral.still[node].translation;
            let farther_than = |distance| {
                let places = bone.translation.values();
                !places.is_empty() && places.iter().all(|place| place.distance(home) > distance)
            };
            if farther_than(PUT_AWAY) {
                binding.still[node].scale = Vec3::ZERO;
                binding.moving.retain(|&(moving, _)| usize::from(moving) != node);
            } else if farther_than(FLOATING)
                && let Some(parent) = self.above[node].map(usize::from)
                && neutral.still[parent].affine().transform_point3(home).distance(binding.still[node].translation)
                    < IN_PLACE
            {
                binding.above[node] = self.above[parent];
            }
        }
        binding
    }

    /// Ce nœud tient au corps, qui commence à l'os d'où partent le bassin et la colonne. Ceux du dessus et les cibles des
    /// pieds se compensent entre eux, et peuvent aller loin.
    fn is_worn(&self, node: usize) -> bool {
        let above = |node: &usize| self.above[*node].map(usize::from);
        std::iter::successors(above(&node), above).any(|node| self.names[node] == "Splitter")
    }

    /// Le squelette `seconds` après le début du clip.
    pub fn pose(&self, clip: &Clip, binding: &Binding, seconds: f32) -> Pose {
        let mut locals = binding.still.clone();
        let moment = clip.moment(seconds);
        for &(node, bone) in &binding.moving {
            let (local, bone) = (&mut locals[usize::from(node)], &clip.bones[usize::from(bone)]);
            if bone.translation.moves() {
                local.translation = bone.translation.at(moment).unwrap_or(local.translation);
            }
            if bone.rotation.moves() {
                local.rotation = bone.rotation.at(moment).unwrap_or(local.rotation);
            }
            if bone.scale.moves() {
                local.scale = bone.scale.at(moment).unwrap_or(local.scale);
            }
        }
        hang(&binding.above, &locals)
    }

    /// Le squelette tel que le donne son fichier.
    pub fn rest(&self) -> Pose {
        hang(&self.above, &self.resting)
    }

    /// Ce qui place les sommets : un placement par os qui en porte.
    pub fn carry(&self, pose: &Pose) -> Vec<Affine3A> {
        self.carriers.iter().map(|&(node, bind)| pose.0[usize::from(node)] * bind).collect()
    }
}

/// Place chaque nœud d'après celui dont il dépend, qui vient toujours avant lui.
fn hang(above: &[Option<u16>], locals: &[Placement]) -> Pose {
    let mut nodes: Vec<Affine3A> = Vec::with_capacity(locals.len());
    for (local, above) in locals.iter().zip(above) {
        let local = local.affine();
        nodes.push(above.map_or(local, |above| nodes[usize::from(above)] * local));
    }
    Pose(nodes)
}

#[cfg(test)]
mod tests {
    use aimlabs_assets::Catalog;
    use aimlabs_assets::glb::Glb;

    use super::*;
    use crate::model::assembly::assemble;

    /// Parmi tous les personnages, ces quatre pièces sont les seules que leur attente met de travers.
    #[test]
    fn only_what_is_out_of_place_is_repaired() {
        let catalog = Catalog::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka")).unwrap();
        let (mut hidden, mut hung) = (Vec::new(), Vec::new());
        for (id, agent) in &catalog.agents {
            let glb = Glb::open(catalog.path(&agent.body.file)).unwrap();
            let rig = assemble(&catalog, &glb, &agent.body, &[], &[]).unwrap().rig;
            let clip = |name: &str| Clip::new(glb.keys(name).unwrap());
            let as_written = rig.bind(&clip(&agent.idle.clip));
            let idle = rig.bind_idle(&clip(&agent.idle.clip), &rig.bind(&clip(&agent.neutral)));
            for (node, name) in rig.names.iter().enumerate() {
                if idle.still[node] != as_written.still[node] {
                    hidden.push(format!("{id} {name}"));
                }
                if idle.above[node] != rig.above[node] {
                    let above = idle.above[node].map(|above| rig.names[usize::from(above)].as_str());
                    hung.push(format!("{id} {name} à {}", above.unwrap_or("rien")));
                }
            }
        }
        assert_eq!(hidden, ["sova Bow_Static", "yoru Mask"]);
        assert_eq!(hung, ["raze Key1 à L_Elbow", "raze Key2 à L_Elbow"]);
    }
}
