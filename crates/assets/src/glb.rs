//! La lecture d'un fichier GLB : ses nœuds, ses clips, et ses sommets une fois le squelette posé.

use std::fs;
use std::path::PathBuf;

use glam::{Affine3A, Mat4, Quat, Vec3};
use gltf::animation::util::ReadOutputs;
use gltf::mesh::Mode;

use crate::Error;
use crate::catalog::{Model, Part, Placement};

pub(crate) struct Glb {
    path: PathBuf,
    document: gltf::Document,
    data: Vec<u8>,
    /// Le parent de chaque nœud, par indice.
    parents: Vec<Option<usize>>,
}

/// Un modèle posé : ses pièces accrochées, son squelette dans la position d'un clip.
pub(crate) struct Pose {
    parents: Vec<Option<usize>>,
    /// La position de chaque nœud dans le repère du modèle.
    world: Vec<Affine3A>,
}

/// Une primitive telle que le squelette la pose.
pub(crate) struct Geometry {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// Pour chaque sommet, les nœuds qui le portent et leur poids.
    pub carriers: Vec<[(usize, f32); 4]>,
}

impl Glb {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, Error> {
        let path = path.into();
        let bytes = fs::read(&path).map_err(Error::io(&path))?;
        let bad = |reason: String| Error::BadModel { path: path.clone(), reason };
        let gltf = gltf::Gltf::from_slice(&bytes).map_err(|error| bad(error.to_string()))?;
        let data = gltf.blob.ok_or_else(|| bad("il ne contient aucune donnée".into()))?;
        let document = gltf.document;
        if !document.accessors().all(|accessor| fits(&accessor, data.len())) {
            return Err(bad("il est incomplet".into()));
        }
        let mut parents = vec![None; document.nodes().len()];
        for node in document.nodes() {
            for child in node.children() {
                parents[child.index()] = Some(node.index());
            }
        }
        Ok(Self { path, document, data, parents })
    }

    pub fn bad(&self, reason: impl Into<String>) -> Error {
        Error::BadModel { path: self.path.clone(), reason: reason.into() }
    }

    pub fn nodes(&self) -> gltf::iter::Nodes<'_> {
        self.document.nodes()
    }

    pub fn node(&self, index: usize) -> gltf::Node<'_> {
        self.document.nodes().nth(index).expect("indice d'un nœud de ce fichier")
    }

    /// Les nœuds du haut.
    pub fn roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.parents.len()).filter(|&node| self.parents[node].is_none())
    }

    pub fn node_named(&self, name: &str) -> Result<gltf::Node<'_>, Error> {
        let node = self.document.nodes().find(|node| node.name() == Some(name));
        node.ok_or_else(|| self.bad(format!("il lui manque « {name} »")))
    }

    /// L'os `bone` sous le nœud `skeleton`.
    pub fn bone(&self, skeleton: &str, bone: &str) -> Result<usize, Error> {
        let bones = self.descendants(self.node_named(skeleton)?.index());
        let found = bones.into_iter().find(|&node| self.node(node).name() == Some(bone));
        found.ok_or_else(|| self.bad(format!("il lui manque l'os « {bone} »")))
    }

    /// Le nœud `node` et tous ceux du dessous, chacun suivi de sa descendance.
    pub fn descendants(&self, node: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut waiting = vec![node];
        while let Some(node) = waiting.pop() {
            found.push(node);
            let children: Vec<usize> = self.node(node).children().map(|child| child.index()).collect();
            waiting.extend(children.into_iter().rev());
        }
        found
    }

    /// Le nœud `node`, son parent, et ainsi de suite jusqu'en haut.
    pub fn lineage(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        lineage(&self.parents, node)
    }

    pub fn clip(&self, name: &str) -> Result<gltf::Animation<'_>, Error> {
        let clip = self.document.animations().find(|clip| clip.name() == Some(name));
        clip.ok_or_else(|| self.bad(format!("il lui manque l'animation « {name} »")))
    }

    /// La durée d'un clip à vitesse normale, en secondes.
    pub fn seconds(&self, clip: &gltf::Animation) -> f32 {
        let times = clip.channels().filter_map(|channel| channel.reader(|_| Some(&self.data)).read_inputs());
        times.filter_map(Iterator::last).fold(0.0, f32::max)
    }

    /// Pose `model`, qui décrit ce fichier : la première image de `clip`, ou la position que donne le fichier.
    pub fn pose(&self, model: &Model, clip: Option<&str>) -> Result<Pose, Error> {
        let mut parents = self.parents.clone();
        let mut placements: Vec<Placement> = self.document.nodes().map(|node| resting(&node)).collect();
        let clip = clip.map(|name| self.clip(name)).transpose()?;
        for channel in clip.iter().flat_map(|clip| clip.channels()) {
            let placement = &mut placements[channel.target().node().index()];
            match channel.reader(|_| Some(&self.data)).read_outputs() {
                Some(ReadOutputs::Translations(mut values)) => {
                    placement.translation = values.next().map_or(placement.translation, Vec3::from);
                }
                Some(ReadOutputs::Rotations(values)) => {
                    placement.rotation = values.into_f32().next().map_or(placement.rotation, Quat::from_array);
                }
                Some(ReadOutputs::Scales(mut values)) => {
                    placement.scale = values.next().map_or(placement.scale, Vec3::from);
                }
                Some(ReadOutputs::MorphTargetWeights(_)) | None => {}
            }
        }
        for attachment in &model.attachments {
            let node = self.node_named(&attachment.node)?.index();
            parents[node] = Some(self.bone(&model.skeleton, &attachment.bone)?);
            placements[node] = attachment.placement;
        }
        let local: Vec<Affine3A> = placements.iter().map(Placement::affine).collect();
        let world = |node| lineage(&parents, node).fold(Affine3A::IDENTITY, |placed, above| local[above] * placed);
        let world = (0..local.len()).map(world).collect();
        Ok(Pose { parents, world })
    }

    /// Un morceau du catalogue une fois le modèle posé. Ses sommets sont dans l'ordre du fichier.
    pub fn geometry(&self, pose: &Pose, part: &Part) -> Result<Geometry, Error> {
        let node = self.document.nodes().find(|node| node.mesh().is_some_and(|mesh| mesh.index() == part.mesh));
        let primitive = node.as_ref().and_then(|node| node.mesh()?.primitives().nth(part.primitive));
        let (node, primitive) = node.zip(primitive).ok_or_else(|| self.bad("il ne correspond plus au catalogue"))?;

        let reader = primitive.reader(|_| Some(&self.data));
        let resting: Vec<Vec3> = match reader.read_positions() {
            Some(positions) if primitive.mode() == Mode::Triangles => positions.map(Vec3::from).collect(),
            _ => return Err(self.bad("un de ses maillages n'est pas fait de triangles")),
        };
        let count = resting.len() as u32;
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..count).collect(),
        };
        if indices.iter().any(|&index| index >= count) {
            return Err(self.bad("un triangle vise un sommet qui n'existe pas"));
        }
        let triangles = indices.as_chunks().0.to_vec();

        let Some(skin) = node.skin() else {
            let placed = pose.world[node.index()];
            let positions = resting.into_iter().map(|position| placed.transform_point3(position)).collect();
            let carriers = vec![[(node.index(), 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; count as usize];
            return Ok(Geometry { positions, triangles, carriers });
        };
        let joints: Vec<usize> = skin.joints().map(|joint| joint.index()).collect();
        let binds = skin.reader(|_| Some(&self.data)).read_inverse_bind_matrices();
        let binds = binds.ok_or_else(|| self.bad("son squelette n'a pas de position d'origine"))?;
        let binds = binds.map(|matrix| Affine3A::from_mat4(Mat4::from_cols_array_2d(&matrix)));
        let moves: Vec<Affine3A> = joints.iter().zip(binds).map(|(&joint, bind)| pose.world[joint] * bind).collect();
        let (Some(bones), Some(weights)) = (reader.read_joints(0), reader.read_weights(0)) else {
            return Err(self.bad("un de ses maillages n'est attaché à aucun os"));
        };

        let mut positions = Vec::with_capacity(resting.len());
        let mut carriers = Vec::with_capacity(resting.len());
        for ((position, bones), weights) in resting.into_iter().zip(bones.into_u16()).zip(weights.into_f32()) {
            let mut placed = Vec3::ZERO;
            let mut carried = [(0, 0.0); 4];
            for ((carrier, bone), weight) in carried.iter_mut().zip(bones.map(usize::from)).zip(weights) {
                let moved = moves.get(bone).ok_or_else(|| self.bad("un sommet tient à un os qui n'existe pas"))?;
                placed += moved.transform_point3(position) * weight;
                *carrier = (joints[bone], weight);
            }
            positions.push(placed);
            carriers.push(carried);
        }
        Ok(Geometry { positions, triangles, carriers })
    }
}

impl Pose {
    /// Le nœud `node`, celui dont il dépend, et ainsi de suite jusqu'en haut.
    pub fn lineage(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        lineage(&self.parents, node)
    }

    pub fn origin(&self, node: usize) -> Vec3 {
        self.world[node].translation.into()
    }
}

/// Bornée au nombre de nœuds : un fichier mal formé peut tourner en rond.
fn lineage(parents: &[Option<usize>], node: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(node), |&node| parents[node]).take(parents.len())
}

fn resting(node: &gltf::Node) -> Placement {
    let (translation, rotation, scale) = node.transform().decomposed();
    Placement { translation: translation.into(), rotation: Quat::from_array(rotation), scale: scale.into() }
}

/// Les données que décrit l'accesseur sont bien dans le fichier : la bibliothèque les lit ensuite sans le vérifier.
fn fits(accessor: &gltf::Accessor, available: usize) -> bool {
    let Some(view) = accessor.view().filter(|_| accessor.sparse().is_none()) else { return false };
    let stride = view.stride().unwrap_or(accessor.size());
    let end = accessor.offset() + stride * accessor.count().saturating_sub(1) + accessor.size();
    end <= view.length() && view.offset() + view.length() <= available
}
