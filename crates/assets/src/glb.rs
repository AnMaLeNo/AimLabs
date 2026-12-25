//! La lecture d'un fichier GLB : ses nœuds, ses clips, ses maillages. Ce qui en sort est vérifié : les indices visent ce qui
//! existe, les listes d'un maillage ont toutes un élément par sommet, et celles d'une piste une valeur par instant.
//!
//! Le téléchargement s'en sert pour écrire le catalogue, [`Catalog::shape`](crate::Catalog::shape) pour la forme des
//! personnages, et la scène pour les dessiner.

use std::fs;
use std::path::PathBuf;

use glam::{Affine3A, Mat4, Quat, Vec2, Vec3, Vec3A};
use gltf::animation::Interpolation;
use gltf::animation::util::ReadOutputs;
use gltf::mesh::Mode;

use crate::Error;
use crate::catalog::{Attachment, Model, Part, Placement};

pub struct Glb {
    path: PathBuf,
    document: gltf::Document,
    data: Vec<u8>,
    /// Le parent de chaque nœud, par indice.
    parents: Vec<Option<usize>>,
}

/// Un nœud d'un modèle dont les pièces sont accrochées.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joint<'a> {
    pub name: &'a str,
    /// L'indice de celui dont il dépend.
    pub above: Option<usize>,
    /// Sa place au repos par rapport à celui-là.
    pub placement: Placement,
    /// Il fait partie du squelette principal : ce sont les seuls qu'un clip anime, et les seuls dont le nom est unique.
    pub animated: bool,
}

/// Un morceau du catalogue : ses sommets et ses triangles, dans l'ordre du fichier.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    /// Le second jeu de coordonnées, s'il y en a un.
    pub color_uvs: Option<Vec<Vec2>>,
    pub triangles: Vec<[u32; 3]>,
    /// Le squelette du fichier auquel il est attaché ; sans lui, il tient tout entier à son nœud.
    pub skin: Option<usize>,
    /// Ce qui porte ses sommets : des nœuds du fichier, et ce qui y ramène un sommet du maillage.
    pub carriers: Vec<(usize, Affine3A)>,
    /// Pour chaque sommet, quatre indices de `carriers` et leur poids.
    pub bones: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

/// Ce qu'un clip dit d'un nœud.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoneKeys {
    pub node: usize,
    pub name: String,
    pub translation: Keys<Vec3>,
    pub rotation: Keys<Quat>,
    pub scale: Keys<Vec3>,
}

/// Des valeurs à des instants quelconques, en secondes. Aucune, si le clip n'en dit rien.
#[derive(Debug, Clone, PartialEq)]
pub struct Keys<T> {
    pub times: Vec<f32>,
    pub values: Vec<T>,
    /// Passe d'une valeur à la suivante sans transition.
    pub jumps: bool,
}

/// Un modèle posé : ses pièces accrochées, son squelette dans la position d'un clip.
pub(crate) struct Pose {
    parents: Vec<Option<usize>>,
    /// La position de chaque nœud dans le repère du modèle.
    world: Vec<Affine3A>,
}

impl<T> Default for Keys<T> {
    fn default() -> Self {
        Self { times: Vec::new(), values: Vec::new(), jumps: false }
    }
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

    pub(crate) fn bad(&self, reason: impl Into<String>) -> Error {
        Error::BadModel { path: self.path.clone(), reason: reason.into() }
    }

    pub(crate) fn nodes(&self) -> gltf::iter::Nodes<'_> {
        self.document.nodes()
    }

    pub(crate) fn node(&self, index: usize) -> gltf::Node<'_> {
        self.document.nodes().nth(index).expect("indice d'un nœud de ce fichier")
    }

    /// Les nœuds du haut.
    pub(crate) fn roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.parents.len()).filter(|&node| self.parents[node].is_none())
    }

    pub fn node_named(&self, name: &str) -> Result<usize, Error> {
        let node = self.document.nodes().find(|node| node.name() == Some(name));
        node.map(|node| node.index()).ok_or_else(|| self.bad(format!("il lui manque « {name} »")))
    }

    /// L'os `bone` sous le nœud `skeleton` : ailleurs, une lunette ou un silencieux peuvent en avoir un du même nom.
    pub fn bone(&self, skeleton: &str, bone: &str) -> Result<usize, Error> {
        let bones = self.descendants(self.node_named(skeleton)?);
        let found = bones.into_iter().find(|&node| self.node(node).name() == Some(bone));
        found.ok_or_else(|| self.bad(format!("il lui manque l'os « {bone} »")))
    }

    /// Le nœud `node` et tous ceux du dessous, chacun suivi de sa descendance.
    pub(crate) fn descendants(&self, node: usize) -> Vec<usize> {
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
    pub(crate) fn lineage(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        lineage(&self.parents, node)
    }

    pub(crate) fn clip(&self, name: &str) -> Result<gltf::Animation<'_>, Error> {
        let clip = self.document.animations().find(|clip| clip.name() == Some(name));
        clip.ok_or_else(|| self.bad(format!("il lui manque l'animation « {name} »")))
    }

    /// La durée d'un clip à vitesse normale, en secondes.
    pub(crate) fn seconds(&self, clip: &gltf::Animation) -> f32 {
        let times = clip.channels().filter_map(|channel| channel.reader(|_| Some(&self.data)).read_inputs());
        times.filter_map(Iterator::last).fold(0.0, f32::max)
    }

    /// Tout ce que dit le clip `name`, nœud par nœud.
    pub fn keys(&self, name: &str) -> Result<Vec<BoneKeys>, Error> {
        let mut bones: Vec<BoneKeys> = Vec::new();
        let mut places = vec![None; self.parents.len()];
        // Un nœud a une piste pour chaque façon de bouger.
        for channel in self.clip(name)?.channels() {
            let node = channel.target().node();
            let place = *places[node.index()].get_or_insert_with(|| {
                let name = node.name().unwrap_or_default().to_owned();
                bones.push(BoneKeys { node: node.index(), name, ..BoneKeys::default() });
                bones.len() - 1
            });
            let bone = &mut bones[place];
            let reader = channel.reader(|_| Some(&self.data));
            let incomplete = || self.bad(format!("l'animation « {name} » est incomplète"));
            let times: Vec<f32> = reader.read_inputs().ok_or_else(incomplete)?.collect();
            let jumps = channel.sampler().interpolation() == Interpolation::Step;
            let count = times.len();
            let read = match reader.read_outputs().ok_or_else(incomplete)? {
                ReadOutputs::Translations(values) => {
                    bone.translation = Keys { times, values: values.map(Vec3::from).collect(), jumps };
                    bone.translation.values.len()
                }
                ReadOutputs::Rotations(values) => {
                    let values = values.into_f32().map(Quat::from_array).collect();
                    bone.rotation = Keys { times, values, jumps };
                    bone.rotation.values.len()
                }
                ReadOutputs::Scales(values) => {
                    bone.scale = Keys { times, values: values.map(Vec3::from).collect(), jumps };
                    bone.scale.values.len()
                }
                ReadOutputs::MorphTargetWeights(_) => count,
            };
            if read != count {
                return Err(incomplete());
            }
        }
        Ok(bones)
    }

    /// Les nœuds de ce fichier, par indice, chaque pièce de `model` accrochée à son os.
    pub fn joints(&self, model: &Model) -> Result<Vec<Joint<'_>>, Error> {
        let mut joints: Vec<Joint> =
            self.document.nodes().zip(&self.parents).map(|(node, &above)| resting(&node, above)).collect();
        for node in self.descendants(self.node_named(&model.skeleton)?) {
            joints[node].animated = true;
        }
        for Attachment { node, bone, placement } in &model.attachments {
            let above = Some(self.bone(&model.skeleton, bone)?);
            let joint = &mut joints[self.node_named(node)?];
            (joint.above, joint.placement) = (above, *placement);
        }
        Ok(joints)
    }

    /// Pose `model`, qui décrit ce fichier : la première image de `clip`, ou la position que donne le fichier.
    pub(crate) fn pose(&self, model: &Model, clip: Option<&str>) -> Result<Pose, Error> {
        let mut joints = self.joints(model)?;
        for bone in clip.map(|name| self.keys(name)).transpose()?.into_iter().flatten() {
            let Joint { placement, animated: true, .. } = &mut joints[bone.node] else { continue };
            placement.translation = bone.translation.values.first().copied().unwrap_or(placement.translation);
            placement.rotation = bone.rotation.values.first().copied().unwrap_or(placement.rotation);
            placement.scale = bone.scale.values.first().copied().unwrap_or(placement.scale);
        }
        let parents: Vec<Option<usize>> = joints.iter().map(|joint| joint.above).collect();
        let local: Vec<Affine3A> = joints.iter().map(|joint| joint.placement.affine()).collect();
        let world = |node| lineage(&parents, node).fold(Affine3A::IDENTITY, |placed, above| local[above] * placed);
        let world = (0..local.len()).map(world).collect();
        Ok(Pose { parents, world })
    }

    /// Un morceau du catalogue.
    pub fn piece(&self, part: &Part) -> Result<Piece, Error> {
        let node = self.document.nodes().find(|node| node.mesh().is_some_and(|mesh| mesh.index() == part.mesh));
        let primitive = node.as_ref().and_then(|node| node.mesh()?.primitives().nth(part.primitive));
        let (node, primitive) = node.zip(primitive).ok_or_else(|| self.bad("il ne correspond plus au catalogue"))?;
        if primitive.mode() != Mode::Triangles {
            return Err(self.bad("un de ses maillages n'est pas fait de triangles"));
        }

        let reader = primitive.reader(|_| Some(&self.data));
        let positions: Vec<Vec3> = reader.read_positions().into_iter().flatten().map(Vec3::from).collect();
        let normals: Vec<Vec3> = reader.read_normals().into_iter().flatten().map(Vec3::from).collect();
        let uvs = |set| Some(reader.read_tex_coords(set)?.into_f32().map(Vec2::from).collect::<Vec<_>>());
        let (uvs, color_uvs) = (uvs(0).unwrap_or_else(|| vec![Vec2::ZERO; positions.len()]), uvs(1));
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let count = positions.len();
        if normals.len() != count || uvs.len() != count || indices.iter().any(|&index| index as usize >= count) {
            return Err(self.bad("un de ses maillages est incomplet"));
        }

        let (carriers, bones, weights) = match node.skin() {
            None => {
                let whole = vec![[1.0, 0.0, 0.0, 0.0]; count];
                (vec![(node.index(), Affine3A::IDENTITY)], vec![[0; 4]; count], whole)
            }
            Some(skin) => {
                let binds = skin.reader(|_| Some(&self.data)).read_inverse_bind_matrices();
                let binds = binds.ok_or_else(|| self.bad("son squelette n'a pas de position d'origine"))?;
                let binds = binds.map(|matrix| Affine3A::from_mat4(Mat4::from_cols_array_2d(&matrix)));
                let carriers: Vec<_> = skin.joints().map(|joint| joint.index()).zip(binds).collect();
                let bones: Vec<_> = reader.read_joints(0).map(|bones| bones.into_u16().collect()).unwrap_or_default();
                let weights = reader.read_weights(0).map(|weights| weights.into_f32().collect()).unwrap_or_default();
                (carriers, bones, weights)
            }
        };
        let known = |bones: &[u16; 4]| bones.iter().all(|&bone| usize::from(bone) < carriers.len());
        if bones.len() != count || weights.len() != count || !bones.iter().all(known) {
            return Err(self.bad("un de ses maillages est mal attaché à son squelette"));
        }
        Ok(Piece {
            skin: node.skin().map(|skin| skin.index()),
            positions,
            normals,
            uvs,
            color_uvs: color_uvs.filter(|uvs| uvs.len() == count),
            triangles: indices.as_chunks().0.to_vec(),
            carriers,
            bones,
            weights,
        })
    }
}

impl Piece {
    /// Les nœuds qui portent ce sommet, et leur poids.
    pub(crate) fn held_by(&self, vertex: usize) -> [(usize, f32); 4] {
        let (bones, weights) = (self.bones[vertex], self.weights[vertex]);
        std::array::from_fn(|index| (self.carriers[usize::from(bones[index])].0, weights[index]))
    }
}

/// Où sont des sommets quand ce qui les porte est là. `bones` donne pour chacun quatre indices de `joints`, qui ramènent un
/// sommet du maillage à sa place. Le shader de la scène fait le même calcul.
pub fn carried(positions: &[Vec3], bones: &[[u16; 4]], weights: &[[f32; 4]], joints: &[Affine3A]) -> Vec<Vec3> {
    let vertices = positions.iter().zip(bones).zip(weights);
    let placed = vertices.map(|((&position, bones), weights)| {
        let position = Vec3A::from(position);
        let pulls = bones.iter().zip(weights);
        pulls.map(|(&bone, &weight)| joints[usize::from(bone)].transform_point3a(position) * weight).sum::<Vec3A>()
    });
    placed.map(Vec3::from).collect()
}

impl Pose {
    /// Le nœud `node`, celui dont il dépend, et ainsi de suite jusqu'en haut.
    pub fn lineage(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        lineage(&self.parents, node)
    }

    pub fn origin(&self, node: usize) -> Vec3 {
        self.world[node].translation.into()
    }

    /// Où sont les sommets de ce morceau, dans l'ordre du fichier.
    pub fn place(&self, piece: &Piece) -> Vec<Vec3> {
        let joints: Vec<Affine3A> = piece.carriers.iter().map(|&(node, bind)| self.world[node] * bind).collect();
        carried(&piece.positions, &piece.bones, &piece.weights, &joints)
    }
}

/// Bornée au nombre de nœuds : un fichier mal formé peut tourner en rond.
fn lineage(parents: &[Option<usize>], node: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(node), |&node| parents[node]).take(parents.len())
}

/// Un nœud tel que le fichier le donne.
fn resting<'a>(node: &gltf::Node<'a>, above: Option<usize>) -> Joint<'a> {
    let (translation, rotation, scale) = node.transform().decomposed();
    let placement =
        Placement { translation: translation.into(), rotation: Quat::from_array(rotation), scale: scale.into() };
    Joint { name: node.name().unwrap_or_default(), above, placement, animated: false }
}

/// Les données que décrit l'accesseur sont bien dans le fichier : la bibliothèque les lit ensuite sans le vérifier.
fn fits(accessor: &gltf::Accessor, available: usize) -> bool {
    let Some(view) = accessor.view().filter(|_| accessor.sparse().is_none()) else { return false };
    let stride = view.stride().unwrap_or(accessor.size());
    let end = accessor.offset() + stride * accessor.count().saturating_sub(1) + accessor.size();
    end <= view.length() && view.offset() + view.length() <= available
}
