//! Un arbre de boîtes sur les triangles d'une forme : un rayon n'essaie que ceux des boîtes qu'il traverse.

use glam::Vec3;

use crate::hit::Zone;

/// Au plus autant de triangles par feuille.
const LEAF: usize = 4;

/// Un rayon qui passe pile sur l'arête de deux triangles (l'axe d'un corps symétrique en est une) doit en toucher un.
const EDGE_TOLERANCE: f32 = 1e-5;

#[derive(Debug, Clone, Copy)]
pub(super) struct Triangle {
    pub corner: Vec3,
    pub sides: [Vec3; 2],
    pub zone: Zone,
}

impl Triangle {
    pub fn new([a, b, c]: [Vec3; 3], zone: Zone) -> Self {
        Self { corner: a, sides: [b - a, c - a], zone }
    }

    pub fn corners(&self) -> [Vec3; 3] {
        [self.corner, self.corner + self.sides[0], self.corner + self.sides[1]]
    }

    pub fn centre(&self) -> Vec3 {
        self.corner + (self.sides[0] + self.sides[1]) / 3.0
    }

    pub fn area(&self) -> f32 {
        self.sides[0].cross(self.sides[1]).length() / 2.0
    }

    /// Distance le long du rayon (Möller et Trumbore), les deux faces comptent.
    pub fn ray(&self, origin: Vec3, direction: Vec3) -> Option<f32> {
        let [ab, ac] = self.sides;
        let across = direction.cross(ac);
        let volume = ab.dot(across);
        if volume == 0.0 {
            return None;
        }
        let from_corner = origin - self.corner;
        let u = from_corner.dot(across) / volume;
        let turned = from_corner.cross(ab);
        let v = direction.dot(turned) / volume;
        if u < -EDGE_TOLERANCE || v < -EDGE_TOLERANCE || u + v > 1.0 + EDGE_TOLERANCE {
            return None;
        }
        let distance = ac.dot(turned) / volume;
        (distance > 0.0).then_some(distance)
    }
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    const EMPTY: Self = Self { min: Vec3::INFINITY, max: Vec3::NEG_INFINITY };

    fn with(self, point: Vec3) -> Self {
        Self { min: self.min.min(point), max: self.max.max(point) }
    }

    fn and(self, other: Self) -> Self {
        Self { min: self.min.min(other.min), max: self.max.max(other.max) }
    }

    fn of(triangles: &[Triangle]) -> Self {
        triangles.iter().flat_map(Triangle::corners).fold(Self::EMPTY, Self::with)
    }

    /// Distance d'entrée dans la boîte. Un rayon parallèle à une face et posé dessus donne « 0 × infini », qui n'est pas un
    /// nombre : `least` et `most` l'écartent, et le rayon compte comme dedans.
    fn ray(&self, origin: Vec3, inverse: Vec3, nearest: f32) -> Option<f32> {
        let a = (self.min - origin) * inverse;
        let b = (self.max - origin) * inverse;
        let (mut enter, mut leave) = (0.0, nearest);
        for axis in 0..3 {
            enter = least(most(a[axis], enter), most(b[axis], enter));
            leave = most(least(a[axis], leave), least(b[axis], leave));
        }
        (enter <= leave).then_some(enter)
    }
}

/// Le plus petit des deux, ou `b` si `a` n'est pas un nombre.
fn least(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Le plus grand des deux, ou `b` si `a` n'est pas un nombre.
fn most(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `count` triangles à partir de `first`, ou, si `count` est nul, deux branches en `first` et `first + 1`.
#[derive(Debug, Clone, Copy)]
struct Node {
    bounds: Bounds,
    first: u32,
    count: u32,
}

#[derive(Debug, Clone)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    /// Rangés par feuille : deux triangles qui se suivent sont voisins.
    triangles: Vec<Triangle>,
}

impl Tree {
    /// L'arbre, et l'ordre dans lequel il a rangé les triangles.
    pub fn new(triangles: Vec<Triangle>) -> (Self, Vec<u32>) {
        // On trie les milieux, pas les triangles : c'est quatre fois moins à déplacer.
        let mut order: Vec<(Vec3, u32)> = triangles.iter().map(Triangle::centre).zip(0..).collect();
        let root = Node { bounds: Bounds::EMPTY, first: 0, count: triangles.len() as u32 };
        let mut nodes = vec![root];
        let mut index = 0;
        while let Some(&Node { first, count, .. }) = nodes.get(index) {
            if count as usize > LEAF {
                let start = first as usize;
                let mine = &mut order[start..start + count as usize];
                let spread = mine.iter().fold(Bounds::EMPTY, |bounds, (centre, _)| bounds.with(*centre));
                let axis = (spread.max - spread.min).max_position();
                let half = count / 2;
                mine.select_nth_unstable_by(half as usize, |(a, _), (b, _)| a[axis].total_cmp(&b[axis]));
                nodes[index] = Node { bounds: Bounds::EMPTY, first: nodes.len() as u32, count: 0 };
                nodes.push(Node { bounds: Bounds::EMPTY, first, count: half });
                nodes.push(Node { bounds: Bounds::EMPTY, first: first + half, count: count - half });
            }
            index += 1;
        }
        let order: Vec<u32> = order.into_iter().map(|(_, index)| index).collect();
        let triangles = order.iter().map(|index| triangles[*index as usize]).collect();
        let mut tree = Self { nodes, triangles };
        tree.fit();
        (tree, order)
    }

    /// Le même partage, ses triangles ailleurs : `corners` les donne dans l'ordre de l'arbre. Un rayon y trouve toujours le
    /// bon ; il n'essaie que quelques boîtes de plus qu'avec un arbre neuf.
    pub fn moved(&self, corners: impl Iterator<Item = [Vec3; 3]>) -> Self {
        let triangles = corners.zip(&self.triangles).map(|(corners, old)| Triangle::new(corners, old.zone)).collect();
        let mut tree = Self { nodes: self.nodes.clone(), triangles };
        tree.fit();
        tree
    }

    /// Ajuste les boîtes aux triangles. Les branches viennent après leur nœud : en remontant, elles ont déjà la leur.
    fn fit(&mut self) {
        for index in (0..self.nodes.len()).rev() {
            let Node { first, count, .. } = self.nodes[index];
            let first = first as usize;
            self.nodes[index].bounds = if count > 0 {
                Bounds::of(&self.triangles[first..first + count as usize])
            } else if self.triangles.is_empty() {
                Bounds::EMPTY
            } else {
                self.nodes[first].bounds.and(self.nodes[first + 1].bounds)
            };
        }
    }

    pub fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    /// Le premier triangle touché : sa distance et sa zone.
    pub fn ray(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Zone)> {
        if self.triangles.is_empty() {
            return None;
        }
        let inverse = direction.recip();
        let mut nearest = f32::INFINITY;
        let mut zone = None;
        // L'arbre est équilibré : sa profondeur, donc cette pile, ne dépasse pas le nombre de bits d'un indice.
        let mut waiting = [(0.0, 0); 32];
        let mut depth = 0;
        let mut current = self.nodes[0].bounds.ray(origin, inverse, nearest).map(|enter| (enter, 0));
        while let Some((enter, index)) = current {
            current = None;
            if enter <= nearest {
                let node = self.nodes[index as usize];
                if node.count > 0 {
                    for triangle in &self.triangles[node.first as usize..(node.first + node.count) as usize] {
                        if let Some(distance) = triangle.ray(origin, direction).filter(|distance| *distance < nearest) {
                            nearest = distance;
                            zone = Some(triangle.zone);
                        }
                    }
                } else {
                    let entry = |branch: u32| {
                        let enter = self.nodes[branch as usize].bounds.ray(origin, inverse, nearest)?;
                        Some((enter, branch))
                    };
                    // La plus proche d'abord : ce qu'elle touche dispense souvent d'ouvrir l'autre.
                    current = match (entry(node.first), entry(node.first + 1)) {
                        (Some(left), Some(right)) => {
                            let (near, far) = if left.0 <= right.0 { (left, right) } else { (right, left) };
                            waiting[depth] = far;
                            depth += 1;
                            Some(near)
                        }
                        (one, other) => one.or(other),
                    };
                }
            }
            if current.is_none() && depth > 0 {
                depth -= 1;
                current = Some(waiting[depth]);
            }
        }
        zone.map(|zone| (nearest, zone))
    }
}
