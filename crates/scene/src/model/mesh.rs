//! Les sommets d'un modèle, prêts pour la carte graphique.

use aimlabs_assets::glb::Piece;
use aimlabs_core::hit::Zone;
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};

/// Ce qu'il faut pour savoir où est un sommet : seul lu pour les ombres et les zones.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct ShapeVertex {
    pub position: Vec3,
    /// La zone du corps : voir [`zone_code`].
    pub zone: u32,
    pub bones: [u16; 4],
    pub weights: [u16; 4],
}

/// Ce qu'il faut en plus pour l'éclairer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct SurfaceVertex {
    pub normal: [i16; 4],
    /// Le sens dans lequel la texture du relief avance ; en dernier, −1 si elle est en miroir.
    pub tangent: [i16; 4],
    pub uv: Vec2,
    pub color_uv: Vec2,
}

/// Le numéro des mains du joueur et de son arme dans les images du studio, à la suite de ceux de [`zone_code`].
pub(crate) const HANDS: u8 = 4;

/// Le numéro d'une zone dans les images du studio ; zéro, c'est le décor.
pub(crate) fn zone_code(zone: Zone) -> u8 {
    match zone {
        Zone::Body => 1,
        Zone::Head => 2,
        Zone::Arm => 3,
    }
}

/// Les sommets de plusieurs morceaux à la suite.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Mesh {
    pub shapes: Vec<ShapeVertex>,
    pub surfaces: Vec<SurfaceVertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Ajoute un morceau. `places` : la place de chacun de ses os parmi ceux du modèle ; `zones` : celle de chaque sommet ;
    /// `decal` : sa couleur se lit avec le second jeu de coordonnées.
    pub fn add(&mut self, piece: &Piece, places: &[u16], zones: &[Zone], decal: bool) {
        let first = self.shapes.len() as u32;
        let color_uvs = piece.color_uvs.as_ref().filter(|_| decal).unwrap_or(&piece.uvs);
        for vertex in 0..piece.positions.len() {
            self.shapes.push(ShapeVertex {
                position: piece.positions[vertex],
                zone: zones.get(vertex).map_or(0, |&zone| zone_code(zone).into()),
                bones: piece.bones[vertex].map(|bone| places[usize::from(bone)]),
                weights: piece.weights[vertex].map(|weight| (weight * f32::from(u16::MAX)).round() as u16),
            });
            self.surfaces.push(SurfaceVertex {
                normal: packed(piece.normals[vertex], 0.0),
                tangent: [0; 4],
                uv: piece.uvs[vertex],
                color_uv: color_uvs[vertex],
            });
        }

        let mut tangents = Tangents::new(piece.positions.len());
        for corners in &piece.triangles {
            // Un triangle a la zone de la majorité de ses sommets, et la carte graphique lui donne celle du premier.
            let [a, b, c] = corners.map(|corner| self.shapes[(first + corner) as usize].zone);
            let mut turned = if b == c && a != b { [corners[1], corners[2], corners[0]] } else { *corners };
            tangents.add(piece, &mut turned, |twin| {
                self.shapes.push(self.shapes[(first + twin) as usize]);
                self.surfaces.push(self.surfaces[(first + twin) as usize]);
            });
            self.indices.extend(turned.map(|corner| first + corner));
        }
        for (vertex, (sum, side)) in tangents.sums.iter().enumerate() {
            let surface = &mut self.surfaces[first as usize + vertex];
            let normal = piece.normals[tangents.origins[vertex] as usize];
            let tangent = (sum - normal * normal.dot(*sum)).try_normalize();
            surface.tangent = packed(tangent.unwrap_or_else(|| normal.any_orthogonal_vector()), *side);
        }
    }
}

/// Le sens de la texture en chaque sommet : la moyenne de celui des triangles qui s'y rejoignent, selon leur angle.
///
/// Là où la texture est posée en miroir (le milieu d'un visage), les deux côtés ne peuvent pas partager leurs sommets :
/// ceux du second côté sont dédoublés.
struct Tangents {
    sums: Vec<(Vec3, f32)>,
    /// Le sommet du fichier dont chacun vient.
    origins: Vec<u32>,
    twins: Vec<Option<u32>>,
}

impl Tangents {
    fn new(count: usize) -> Self {
        Self { sums: vec![(Vec3::ZERO, 0.0); count], origins: (0..count as u32).collect(), twins: vec![None; count] }
    }

    /// Ajoute un triangle ; `split` est appelé pour chaque sommet à dédoubler, qui prend le numéro suivant.
    fn add(&mut self, piece: &Piece, corners: &mut [u32; 3], mut split: impl FnMut(u32)) {
        let points = corners.map(|corner| piece.positions[corner as usize]);
        let uvs = corners.map(|corner| piece.uvs[corner as usize]);
        let (ab, ac) = (points[1] - points[0], points[2] - points[0]);
        let (u, v) = (uvs[1] - uvs[0], uvs[2] - uvs[0]);
        let area = u.perp_dot(v);
        // La texture va de haut en bas, le relief de bas en haut.
        let side = if area > 0.0 { -1.0 } else { 1.0 };
        let along = ((ab * v.y - ac * u.y) * area.signum()).normalize_or_zero();
        for index in 0..3 {
            let from = points[index];
            let ways = [points[(index + 1) % 3] - from, points[(index + 2) % 3] - from];
            let angle = ways[0].angle_between(ways[1]);
            let mut vertex = corners[index];
            if self.sums[vertex as usize].1 == -side {
                vertex = *self.twins[vertex as usize].get_or_insert_with(|| {
                    split(vertex);
                    self.sums.push((Vec3::ZERO, side));
                    self.origins.push(vertex);
                    self.sums.len() as u32 - 1
                });
            }
            let sum = &mut self.sums[vertex as usize];
            sum.1 = side;
            if angle.is_finite() {
                sum.0 += along * angle;
            }
            corners[index] = vertex;
        }
    }
}

fn packed(direction: Vec3, last: f32) -> [i16; 4] {
    direction.extend(last).to_array().map(|value| (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16)
}
