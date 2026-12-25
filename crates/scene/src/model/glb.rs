//! La lecture d'un fichier GLB : ses nœuds, ses clips, et les sommets de ses morceaux tels que le fichier les donne.

use std::fs;
use std::path::PathBuf;

use aimlabs_assets::Error;
use aimlabs_assets::catalog::Part;
use glam::{Affine3A, Mat4, Quat, Vec2, Vec3};
use gltf::animation::Interpolation;
use gltf::animation::util::ReadOutputs;
use gltf::mesh::Mode;

use super::clip::{BoneKeys, Clip, Keys};
use super::rig::Local;

pub(crate) struct Glb {
    path: PathBuf,
    document: gltf::Document,
    data: Vec<u8>,
}

/// Un morceau du catalogue : ses sommets et ses triangles, dans l'ordre du fichier.
pub(crate) struct Piece {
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

impl Glb {
    pub fn open(path: PathBuf) -> Result<Self, Error> {
        let bytes = fs::read(&path).map_err(|source| Error::Io { path: path.clone(), source })?;
        let bad = |reason: String| Error::BadModel { path: path.clone(), reason };
        let gltf = gltf::Gltf::from_slice(&bytes).map_err(|error| bad(error.to_string()))?;
        let data = gltf.blob.ok_or_else(|| bad("il ne contient aucune donnée".into()))?;
        let document = gltf.document;
        if !document.accessors().all(|accessor| fits(&accessor, data.len())) {
            return Err(bad("il est incomplet".into()));
        }
        Ok(Self { path, document, data })
    }

    fn bad(&self, reason: impl Into<String>) -> Error {
        Error::BadModel { path: self.path.clone(), reason: reason.into() }
    }

    /// Tous les nœuds : leur nom, ceux du dessous, et leur place au repos.
    pub fn nodes(&self) -> impl Iterator<Item = (&str, Vec<usize>, Local)> {
        self.document.nodes().map(|node| {
            let (translation, rotation, scale) = node.transform().decomposed();
            let local =
                Local { translation: translation.into(), rotation: Quat::from_array(rotation), scale: scale.into() };
            (node.name().unwrap_or_default(), node.children().map(|child| child.index()).collect(), local)
        })
    }

    pub fn node_named(&self, name: &str) -> Result<usize, Error> {
        let node = self.document.nodes().find(|node| node.name() == Some(name));
        node.map(|node| node.index()).ok_or_else(|| self.bad(format!("il lui manque « {name} »")))
    }

    /// L'os `bone` sous le nœud `skeleton` : ailleurs, une lunette ou un silencieux peuvent en avoir un du même nom.
    pub fn bone(&self, skeleton: &str, bone: &str) -> Result<usize, Error> {
        let mut waiting: Vec<_> = self.document.nodes().filter(|node| node.name() == Some(skeleton)).collect();
        while let Some(node) = waiting.pop() {
            if node.name() == Some(bone) {
                return Ok(node.index());
            }
            waiting.extend(node.children());
        }
        Err(self.bad(format!("il lui manque l'os « {bone} »")))
    }

    pub fn clip(&self, name: &str) -> Result<Clip, Error> {
        let clip = self.document.animations().find(|clip| clip.name() == Some(name));
        let clip = clip.ok_or_else(|| self.bad(format!("il lui manque l'animation « {name} »")))?;
        // Un os a une piste pour chaque façon de bouger.
        let mut bones: Vec<BoneKeys> = Vec::new();
        let mut places = vec![None; self.document.nodes().len()];
        for channel in clip.channels() {
            let node = channel.target().node();
            let place = *places[node.index()].get_or_insert_with(|| {
                bones.push(BoneKeys { name: node.name().unwrap_or_default().into(), ..BoneKeys::default() });
                bones.len() - 1
            });
            let reader = channel.reader(|_| Some(&self.data));
            let (Some(times), Some(values)) = (reader.read_inputs(), reader.read_outputs()) else {
                return Err(self.bad(format!("l'animation « {name} » est incomplète")));
            };
            let (times, jumps) =
                (times.collect::<Vec<f32>>(), channel.sampler().interpolation() == Interpolation::Step);
            match values {
                ReadOutputs::Translations(values) => {
                    bones[place].translation = Keys { times, values: values.map(Vec3::from).collect(), jumps };
                }
                ReadOutputs::Rotations(values) => {
                    let values = values.into_f32().map(Quat::from_array).collect();
                    bones[place].rotation = Keys { times, values, jumps };
                }
                ReadOutputs::Scales(values) => {
                    bones[place].scale = Keys { times, values: values.map(Vec3::from).collect(), jumps };
                }
                ReadOutputs::MorphTargetWeights(_) => {}
            }
        }
        Ok(Clip::new(bones))
    }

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
        let uvs = [uvs(0).unwrap_or_else(|| vec![Vec2::ZERO; positions.len()]), uvs(1).unwrap_or_default()];
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let count = positions.len();
        if normals.len() != count || uvs[0].len() != count || indices.iter().any(|&index| index as usize >= count) {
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
                let weights: Vec<_> =
                    reader.read_weights(0).map(|weights| weights.into_f32().collect()).unwrap_or_default();
                (carriers, bones, weights)
            }
        };
        let known = |bones: &[u16; 4]| bones.iter().all(|&bone| usize::from(bone) < carriers.len());
        if bones.len() != count || weights.len() != count || !bones.iter().all(known) {
            return Err(self.bad("un de ses maillages est mal attaché à son squelette"));
        }
        let [uvs, color_uvs] = uvs;
        Ok(Piece {
            skin: node.skin().map(|skin| skin.index()),
            positions,
            normals,
            uvs,
            color_uvs: (color_uvs.len() == count).then_some(color_uvs),
            triangles: indices.as_chunks().0.to_vec(),
            carriers,
            bones,
            weights,
        })
    }
}

/// Les données que décrit l'accesseur sont bien dans le fichier : la bibliothèque les lit ensuite sans le vérifier.
fn fits(accessor: &gltf::Accessor, available: usize) -> bool {
    let Some(view) = accessor.view().filter(|_| accessor.sparse().is_none()) else { return false };
    let stride = view.stride().unwrap_or(accessor.size());
    let end = accessor.offset() + stride * accessor.count().saturating_sub(1) + accessor.size();
    end <= view.length() && view.offset() + view.length() <= available
}
