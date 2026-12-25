//! La forme d'un personnage : ce qu'une balle peut toucher, et ce qu'on en voit.
//!
//! Dans le repère du personnage : les pieds à l'origine, Y vers le haut, tourné vers +Z.

mod mannequin;
mod tree;

use std::sync::{Arc, LazyLock, OnceLock};

use glam::{Vec2, Vec3};

use crate::bench::AimHeight;
use crate::hit::Zone;
use tree::{Tree, Triangle};

/// Points de surface qui mesurent la part visible d'un corps.
const SURFACE_POINTS: usize = 64;
/// Directions dans lesquelles on garde le point le plus éloigné du corps.
const OUTLINE_DIRECTIONS: usize = 128;
/// Rayons par côté de la grille qui cherche la tête vue de face.
const HEAD_GRID: usize = 24;

/// Hauteurs de visée, en parts de la hauteur du corps. Mesurées sur les 29 personnages du jeu : ce sont celles des os du
/// torse, du bassin, des genoux et des chevilles, et un rayon au milieu du corps y touche le torse et le bassin de tous.
/// Plus bas que 0,55, il passerait entre les jambes de certains.
const CHEST: f32 = 0.71;
const PELVIS: f32 = 0.58;
const KNEES: f32 = 0.30;
const FEET: f32 = 0.06;

/// Un corps : ses triangles, rangés pour qu'un rayon trouve vite celui qu'il touche, et les repères qu'on en tire.
#[derive(Debug, Clone)]
pub struct Shape {
    points: Vec<Vec3>,
    /// Les triangles de l'arbre, dans son ordre, par leurs points.
    corners: Arc<[[u32; 3]]>,
    tree: Tree,
    /// Les repères d'un corps qu'on vient de poser ne se cherchent que si on s'en sert.
    landmarks: OnceLock<Landmarks>,
}

/// Ce qu'il faut savoir d'un corps sans lancer de rayon.
#[derive(Debug, Clone, Default)]
struct Landmarks {
    surface: Vec<Vec3>,
    outline: Vec<Vec3>,
    /// Les coins de la boîte qui contient tout le corps.
    corners: [Vec3; 8],
    head_outline: Vec<Vec3>,
    head: Head,
    height: f32,
    half_width: f32,
    reach: f32,
    aim: [Vec3; AimHeight::ALL.len()],
}

/// La tête telle qu'on la voit de face, sans les cheveux qui pendent derrière le cou.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Head {
    pub center: Vec3,
    /// Largeur et hauteur.
    pub size: Vec2,
}

impl Shape {
    /// `zones` donne la partie du corps de chaque triangle. Panique si un triangle cite un point absent.
    pub fn new(points: &[Vec3], triangles: &[[u32; 3]], zones: &[Zone]) -> Self {
        let made = triangles.iter().zip(zones).map(|(corners, zone)| Triangle::new(at(points, corners), *zone));
        let (tree, order) = Tree::new(made.collect());
        let corners = order.into_iter().map(|index| triangles[index as usize]).collect();
        let shape = Self { points: points.to_vec(), corners, tree, landmarks: OnceLock::new() };
        shape.landmarks();
        shape
    }

    /// Le même corps dans une autre pose : `points` dit où sont maintenant les siens, dans le même ordre. L'arbre garde son
    /// partage et n'ajuste que ses boîtes, ce qui va dix fois plus vite que de le refaire. Rien si ce ne sont pas les points
    /// de ce corps.
    pub fn posed(&self, points: Vec<Vec3>) -> Option<Self> {
        if points.len() != self.points.len() {
            return None;
        }
        let tree = self.tree.moved(self.corners.iter().map(|corners| at(&points, corners)));
        Some(Self { points, corners: self.corners.clone(), tree, landmarks: OnceLock::new() })
    }

    /// Un corps d'un mètre quatre-vingts, sans fichier : pour les tests, et à la place d'un personnage absent.
    pub fn mannequin() -> Self {
        mannequin::build(1)
    }

    /// Le mannequin, partagé : il remplace les personnages dont la forme manque.
    pub(crate) fn stand_in() -> Arc<Self> {
        static MANNEQUIN: LazyLock<Arc<Shape>> = LazyLock::new(|| Arc::new(Shape::mannequin()));
        MANNEQUIN.clone()
    }

    /// Ce que rencontre un rayon : la distance, en longueurs de `direction`, et la partie du corps.
    pub fn ray(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Zone)> {
        self.tree.ray(origin, direction)
    }

    /// Ses triangles, dans un ordre quelconque, avec la partie du corps de chacun : de quoi le dessiner.
    pub fn triangles(&self) -> impl Iterator<Item = ([Vec3; 3], Zone)> + '_ {
        self.tree.triangles().iter().map(|triangle| (triangle.corners(), triangle.zone))
    }

    /// Des pieds au sommet de la tête, en mètres.
    pub fn height(&self) -> f32 {
        self.landmarks().height
    }

    /// Du milieu du corps au point le plus écarté, bras compris.
    pub fn half_width(&self) -> f32 {
        self.landmarks().half_width
    }

    /// Le rayon au sol du cylindre qui contient tout le corps, où qu'il soit tourné.
    pub(crate) fn reach(&self) -> f32 {
        self.landmarks().reach
    }

    /// Où est la tête, et sa taille.
    pub fn head(&self) -> Head {
        self.landmarks().head
    }

    /// Où viser pour toucher à cette hauteur : au milieu du corps, ou sur une jambe là où il n'y a rien au milieu.
    pub fn aim_point(&self, height: AimHeight) -> Vec3 {
        self.landmarks().aim[height as usize]
    }

    /// Du milieu du corps au bord du premier vide, à cette hauteur : la demi-largeur du torse, bras compris chez ceux dont
    /// les bras le touchent.
    pub fn core_half_width(&self, height: f32) -> f32 {
        let edge = |side: f32| {
            let (mut inside, mut outside) = (0.0, self.half_width() + 0.01);
            for step in 1..=(outside / 0.01) as usize {
                let x = step as f32 * 0.01;
                if self.front(side * x, height).is_none() {
                    outside = x;
                    break;
                }
                inside = x;
            }
            for _ in 0..8 {
                let middle = (inside + outside) / 2.0;
                if self.front(side * middle, height).is_some() { inside = middle } else { outside = middle }
            }
            inside
        };
        if self.front(0.0, height).is_none() { 0.0 } else { (edge(-1.0) + edge(1.0)) / 2.0 }
    }

    /// Des points répartis sur toute la surface, à raison d'un par part égale de son aire.
    pub(crate) fn surface(&self) -> &[Vec3] {
        &self.landmarks().surface
    }

    /// Les points qui dépassent le plus, dans toutes les directions : le contour du corps en fait partie.
    pub(crate) fn outline(&self) -> &[Vec3] {
        &self.landmarks().outline
    }

    pub(crate) fn corners(&self) -> &[Vec3; 8] {
        &self.landmarks().corners
    }

    pub(crate) fn head_outline(&self) -> &[Vec3] {
        &self.landmarks().head_outline
    }

    /// Ce qu'on touche en regardant le corps bien en face.
    fn front(&self, x: f32, y: f32) -> Option<Zone> {
        self.ray(Vec3::new(x, y, 10.0), Vec3::NEG_Z).map(|(_, zone)| zone)
    }

    fn landmarks(&self) -> &Landmarks {
        self.landmarks.get_or_init(|| {
            let points = used(&self.points, self.corners.iter());
            let farthest = |distance: fn(&Vec3) -> f32| points.iter().map(distance).fold(0.0, f32::max);
            let mut found = Landmarks {
                surface: spread_over(self.tree.triangles()),
                outline: outline(&points),
                corners: box_corners(&points),
                height: farthest(|point| point.y),
                half_width: farthest(|point| point.x.abs()),
                reach: farthest(|point| point.x.hypot(point.z)),
                ..Landmarks::default()
            };
            self.find_head(&mut found);
            found.aim = AimHeight::ALL.map(|height| self.find_aim_point(&found, height));
            found
        })
    }

    fn find_head(&self, found: &mut Landmarks) {
        let zones = self.tree.triangles().iter().map(|triangle| triangle.zone);
        let head = self.corners.iter().zip(zones).filter(|(_, zone)| *zone == Zone::Head).map(|(corners, _)| corners);
        let points = used(&self.points, head);
        let (low, high) = bounds(&points);
        let cell = (high - low).truncate() / HEAD_GRID as f32;
        let seen: Vec<Vec2> = (0..HEAD_GRID * HEAD_GRID)
            .map(|index| {
                low.truncate() + cell * (Vec2::new((index % HEAD_GRID) as f32, (index / HEAD_GRID) as f32) + 0.5)
            })
            .filter(|point| self.front(point.x, point.y) == Some(Zone::Head))
            .collect();
        if seen.is_empty() {
            return;
        }
        let corner = seen.iter().copied().fold(Vec2::INFINITY, Vec2::min) - cell / 2.0;
        let opposite = seen.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max) + cell / 2.0;
        let inside: Vec<Vec3> = points
            .iter()
            .copied()
            .filter(|point| point.truncate().cmpge(corner).all() && point.truncate().cmple(opposite).all())
            .collect();
        let depth = inside.iter().map(|point| point.z).sum::<f32>() / inside.len().max(1) as f32;
        // Le milieu de ce qu'on voit de la tête, ou le point de la tête qui en est le plus près si c'est un creux.
        let middle = seen.iter().sum::<Vec2>() / seen.len() as f32;
        let nearest = seen.iter().copied().min_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle)));
        let middle =
            if self.front(middle.x, middle.y) == Some(Zone::Head) { middle } else { nearest.unwrap_or(middle) };
        found.head = Head { center: middle.extend(depth), size: opposite - corner };
        found.head_outline = outline(&inside);
    }

    fn find_aim_point(&self, found: &Landmarks, height: AimHeight) -> Vec3 {
        let part = match height {
            AimHeight::Head if found.head.size != Vec2::ZERO => return found.head.center,
            AimHeight::Head => 0.93,
            AimHeight::Chest => CHEST,
            AimHeight::Pelvis => PELVIS,
            AimHeight::Knees => KNEES,
            AimHeight::Feet => FEET,
        };
        let y = part * found.height;
        if self.front(0.0, y).is_some() {
            return Vec3::new(0.0, y, 0.0);
        }
        let mut hits = (1..=(found.half_width / 0.01) as usize)
            .map(|step| step as f32 * 0.01)
            .skip_while(|x| self.front(*x, y).is_none())
            .take_while(|x| self.front(*x, y).is_some());
        let first = hits.next().unwrap_or(0.0);
        Vec3::new((first + hits.last().unwrap_or(first)) / 2.0, y, 0.0)
    }
}

fn at(points: &[Vec3], corners: &[u32; 3]) -> [Vec3; 3] {
    corners.map(|index| points[index as usize])
}

/// Les points que citent ces triangles, une fois chacun.
fn used<'a>(positions: &[Vec3], triangles: impl Iterator<Item = &'a [u32; 3]>) -> Vec<Vec3> {
    let mut cited = vec![false; positions.len()];
    triangles.flatten().for_each(|index| cited[*index as usize] = true);
    positions.iter().zip(cited).filter_map(|(point, cited)| cited.then_some(*point)).collect()
}

/// Un point par part égale de l'aire totale. Les triangles étant rangés par voisinage, les points se répartissent.
fn spread_over(triangles: &[Triangle]) -> Vec<Vec3> {
    let total: f32 = triangles.iter().map(Triangle::area).sum();
    let share = total / SURFACE_POINTS as f32;
    let mut points = Vec::with_capacity(SURFACE_POINTS);
    let mut walked = 0.0;
    for triangle in triangles {
        walked += triangle.area();
        while points.len() < SURFACE_POINTS && walked > (points.len() as f32 + 0.5) * share {
            points.push(triangle.centre());
        }
    }
    points
}

/// Les points les plus éloignés dans des directions réparties sur la sphère (spirale de Fibonacci), sans doublon.
fn outline(points: &[Vec3]) -> Vec<Vec3> {
    let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    let mut kept: Vec<Vec3> = Vec::new();
    for index in 0..OUTLINE_DIRECTIONS {
        let y = 1.0 - 2.0 * (index as f32 + 0.5) / OUTLINE_DIRECTIONS as f32;
        let (sin, cos) = (golden * index as f32).sin_cos();
        let radius = (1.0 - y * y).sqrt();
        let direction = Vec3::new(radius * cos, y, radius * sin);
        let mut farthest = (f32::NEG_INFINITY, None);
        for point in points {
            let distance = point.dot(direction);
            if distance > farthest.0 {
                farthest = (distance, Some(*point));
            }
        }
        kept.extend(farthest.1.filter(|point| !kept.contains(point)));
    }
    kept
}

fn box_corners(points: &[Vec3]) -> [Vec3; 8] {
    let (low, high) = bounds(points);
    std::array::from_fn(|corner| {
        let side = |axis: usize| if corner >> axis & 1 == 0 { low[axis] } else { high[axis] };
        Vec3::new(side(0), side(1), side(2))
    })
}

fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), point| (low.min(*point), high.max(*point)))
}

#[cfg(test)]
mod tests {
    use rand::{RngExt, SeedableRng};
    use rand_pcg::Pcg32;

    use super::*;

    #[test]
    fn the_mannequin_has_the_proportions_of_a_body() {
        let body = Shape::mannequin();
        assert!((body.height() - 1.8).abs() < 0.01, "{}", body.height());
        assert!((0.35..0.42).contains(&body.half_width()), "{}", body.half_width());
        let head = body.head();
        assert!(head.center.abs_diff_eq(Vec3::new(0.0, 1.68, 0.01), 0.02), "{head:?}");
        assert!((head.size - Vec2::new(0.16, 0.22)).abs().max_element() < 0.03, "{head:?}");
        assert!((0.14..0.18).contains(&body.core_half_width(1.28)), "{}", body.core_half_width(1.28));
    }

    #[test]
    fn a_ray_meets_the_part_of_the_body_in_front_of_it() {
        let body = Shape::mannequin();
        assert_eq!(body.front(0.0, 1.68), Some(Zone::Head));
        assert_eq!(body.front(0.0, 1.2), Some(Zone::Body));
        assert_eq!(body.front(0.3, 1.14), Some(Zone::Arm));
        assert_eq!(body.front(0.0, 0.5), None, "entre les jambes");
        assert_eq!(body.front(0.0, 1.9), None, "au-dessus de la tête");
        let (distance, _) = body.ray(Vec3::new(0.0, 1.1, 5.0), Vec3::NEG_Z).unwrap();
        assert!((distance - 4.9).abs() < 0.01, "{distance}");
    }

    #[test]
    fn every_aim_point_is_on_the_body() {
        let body = Shape::mannequin();
        for height in AimHeight::ALL {
            let point = body.aim_point(height);
            assert!(body.front(point.x, point.y).is_some(), "{height:?} : {point}");
        }
        assert_eq!(body.aim_point(AimHeight::Chest).x, 0.0);
        assert!(body.aim_point(AimHeight::Knees).x > 0.05, "sur une jambe, pas entre les deux");
    }

    #[test]
    fn the_tree_finds_what_trying_every_triangle_finds() {
        let mut rng = Pcg32::seed_from_u64(1);
        let mut around = |size: f32| Vec3::from_array(std::array::from_fn(|_| rng.random_range(-size..size)));
        let triangles: Vec<Triangle> = (0..500)
            .map(|index| {
                let place = around(1.0);
                let zone = [Zone::Body, Zone::Head, Zone::Arm][index % 3];
                Triangle::new([place, place + around(0.2), place + around(0.2)], zone)
            })
            .collect();
        let tree = Tree::new(triangles.clone()).0;
        let mut hits = 0;
        for _ in 0..2000 {
            let origin = around(3.0);
            let direction = around(1.0) - origin;
            let slow = triangles
                .iter()
                .filter_map(|triangle| Some((triangle.ray(origin, direction)?, triangle.zone)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(tree.ray(origin, direction).map(|hit| hit.0), slow.map(|hit| hit.0));
            hits += usize::from(slow.is_some());
        }
        assert!(hits > 500, "{hits} rayons seulement ont touché : le test ne prouve rien");
    }

    #[test]
    fn a_ray_along_an_edge_does_not_slip_through() {
        let body = Shape::mannequin();
        for step in 0..1000 {
            let y = 0.86 + 0.6 * step as f32 / 1000.0;
            assert!(body.front(0.0, y).is_some(), "le milieu du corps est percé à {y} m");
        }
    }

    #[test]
    fn a_body_that_moves_is_touched_where_it_is() {
        let body = Shape::mannequin();
        // Il se penche : plus un point est haut, plus il avance.
        let lean = |point: &Vec3| Vec3::new(point.x, point.y - 0.1 * point.y * point.y, point.z + 0.4 * point.y);
        let points: Vec<Vec3> = body.points.iter().map(lean).collect();
        let (triangles, zones): (Vec<[u32; 3]>, Vec<Zone>) =
            body.corners.iter().zip(body.tree.triangles()).map(|(corners, triangle)| (*corners, triangle.zone)).unzip();
        let made = Shape::new(&points, &triangles, &zones);
        let posed = body.posed(points).unwrap();
        assert!(posed.height() < 0.9 * body.height(), "il est plus petit : {}", posed.height());
        assert_eq!((posed.height(), posed.head()), (made.height(), made.head()));
        let mut hits = 0;
        for step in 0..4000 {
            let (x, y) = ((step % 50) as f32 * 0.02 - 0.5, (step / 50) as f32 * 0.025);
            assert_eq!(posed.front(x, y), made.front(x, y), "{x} {y}");
            hits += usize::from(posed.front(x, y).is_some());
        }
        assert!(hits > 200, "{hits} rayons seulement l'ont touché : le test ne prouve rien");
        assert!(body.posed(vec![Vec3::ZERO; 3]).is_none(), "ce ne sont pas ses points");
    }

    #[test]
    fn its_triangles_make_the_same_shape_again() {
        let body = Shape::mannequin();
        let (corners, zones): (Vec<[Vec3; 3]>, Vec<Zone>) = body.triangles().unzip();
        let indices: Vec<u32> = (0..3 * corners.len() as u32).collect();
        let again = Shape::new(corners.as_flattened(), indices.as_chunks().0, &zones);
        assert!((again.height() - body.height()).abs() < 1e-6);
        assert_eq!(again.front(0.0, 1.68), Some(Zone::Head));
        assert_eq!(again.front(0.3, 1.14), Some(Zone::Arm));
    }

    #[test]
    fn an_empty_shape_is_never_touched() {
        let nothing = Shape::new(&[], &[], &[]);
        assert_eq!(nothing.ray(Vec3::Z, Vec3::NEG_Z), None);
        assert_eq!(nothing.height(), 0.0);
    }
}
