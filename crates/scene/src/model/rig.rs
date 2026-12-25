//! Un squelette et ses mouvements. Rien ici ne touche à la carte graphique.

use glam::{Affine3A, Quat, Vec3};

/// Un clip est fait d'images à cadence fixe, mais ses pistes n'ont pas toutes les mêmes : on cherche alors l'image.
const UNEVEN: f32 = 1e-3;

/// À cette distance de sa place, en mètres, une pièce n'est plus portée. Aucun membre ne s'en écarte autant.
const PUT_AWAY: f32 = 1.2;

/// Où est un nœud par rapport à celui dont il dépend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Local {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Local {
    pub fn affine(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// Les valeurs d'une piste. Celle qui ne bouge pas n'en a qu'une ; celle qui n'existe pas n'en a aucune.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Keys<T> {
    times: Vec<f32>,
    values: Vec<T>,
    /// Images par seconde, si elles sont régulières.
    rate: Option<f32>,
    /// Passe d'une valeur à la suivante sans transition.
    jumps: bool,
}

impl<T> Default for Keys<T> {
    fn default() -> Self {
        Self { times: Vec::new(), values: Vec::new(), rate: None, jumps: false }
    }
}

pub(crate) trait Blend: Copy + PartialEq {
    fn blend(self, next: Self, part: f32) -> Self;
}

impl Blend for Vec3 {
    fn blend(self, next: Self, part: f32) -> Self {
        self.lerp(next, part)
    }
}

impl Blend for Quat {
    /// D'une image à la suivante l'angle est petit : la ligne droite vaut l'arc.
    fn blend(self, next: Self, part: f32) -> Self {
        self.lerp(next, part)
    }
}

impl<T: Blend> Keys<T> {
    pub fn new(mut times: Vec<f32>, mut values: Vec<T>, jumps: bool) -> Self {
        times.truncate(values.len());
        values.truncate(times.len());
        if values.windows(2).all(|pair| pair[0] == pair[1]) {
            values.truncate(1);
            times.truncate(1);
        }
        let step =
            times.last().zip(times.first()).map(|(last, first)| (last - first) / (times.len() - 1).max(1) as f32);
        let rate = step.filter(|&step| {
            step > 0.0 && times.iter().enumerate().all(|(i, t)| (t - times[0] - i as f32 * step).abs() < UNEVEN * step)
        });
        Self { rate: rate.map(f32::recip), times, values, jumps }
    }

    pub fn at(&self, seconds: f32) -> Option<T> {
        let last = self.values.len().checked_sub(1)?;
        if last == 0 {
            return Some(self.values[0]);
        }
        let place = match self.rate {
            Some(rate) => ((seconds - self.times[0]) * rate).clamp(0.0, last as f32),
            None => {
                let next = self.times.partition_point(|&time| time <= seconds).clamp(1, last);
                let (from, to) = (self.times[next - 1], self.times[next]);
                (next - 1) as f32 + ((seconds - from) / (to - from)).clamp(0.0, 1.0)
            }
        };
        let from = (place as usize).min(last - 1);
        let part = place - from as f32;
        let (value, next) = (self.values[from], self.values[from + 1]);
        Some(match self.jumps {
            true if part < 1.0 => value,
            true => next,
            false => value.blend(next, part),
        })
    }

    fn end(&self) -> f32 {
        self.times.last().copied().unwrap_or(0.0)
    }
}

/// Les mouvements d'un os, retrouvé par son nom dans le squelette qu'on anime.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bone {
    pub name: String,
    pub translation: Keys<Vec3>,
    pub rotation: Keys<Quat>,
    pub scale: Keys<Vec3>,
}

impl Bone {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), translation: Keys::default(), rotation: Keys::default(), scale: Keys::default() }
    }
}

/// Une animation. Elle peut venir d'un autre fichier que celui du squelette.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Clip {
    /// Sa durée à vitesse normale.
    pub seconds: f32,
    bones: Vec<Bone>,
}

impl Clip {
    pub fn new(bones: Vec<Bone>) -> Self {
        let ends = bones.iter().flat_map(|bone| [bone.translation.end(), bone.rotation.end(), bone.scale.end()]);
        Self { seconds: ends.fold(0.0, f32::max), bones }
    }

    /// Réduit à rien les pièces que ce clip garde du début à la fin loin de leur place dans `neutral` : le masque que Yoru
    /// vient d'enlever, l'arc que Sova a rangé. Dans l'écran pour lequel il a été fait, elles sont hors champ.
    pub fn hide_what_is_put_away(&mut self, neutral: &Clip) {
        for bone in &mut self.bones {
            let home = neutral.bones.iter().find(|other| other.name == bone.name);
            let home = home.and_then(|home| home.translation.at(0.0));
            let away = home.is_some_and(|home| bone.translation.values.iter().all(|at| at.distance(home) > PUT_AWAY));
            if away {
                bone.scale = Keys::new(vec![0.0], vec![Vec3::ZERO], false);
            }
        }
    }
}

/// Un squelette : des nœuds, chacun après celui dont il dépend.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rig {
    names: Vec<String>,
    /// Les nœuds du squelette principal, les seuls que les clips animent.
    animated: Vec<bool>,
    above: Vec<Option<u16>>,
    resting: Vec<Local>,
    /// Ce qui porte les sommets : un nœud, et ce qui y ramène un sommet.
    carriers: Vec<(u16, Affine3A)>,
}

/// Les nœuds d'un squelette que visent les os d'un clip.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Binding(Vec<Option<u16>>);

/// Un nœud à ranger : son nom, celui dont il dépend, sa place au repos.
pub(crate) struct Node<'a> {
    pub name: &'a str,
    pub above: Option<usize>,
    pub local: Local,
    /// Il fait partie du squelette principal, où les noms sont uniques.
    pub animated: bool,
}

impl Rig {
    /// `nodes` dans n'importe quel ordre ; ne garde que ceux dont dépendent `carriers` et `wanted`.
    pub fn new(nodes: &[Node], carriers: &[(usize, Affine3A)], wanted: &[usize]) -> Self {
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
            resting: order.iter().map(|&node| nodes[node].local).collect(),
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
        Binding(clip.bones.iter().map(|bone| self.bone(&bone.name).map(|place| place as u16)).collect())
    }

    /// La position de chaque nœud dans le repère du modèle, `clip` étant à `seconds`.
    pub fn pose(&self, clip: Option<(&Clip, &Binding)>, seconds: f32) -> Pose {
        let mut locals = self.resting.clone();
        for (bone, place) in clip.iter().flat_map(|(clip, binding)| clip.bones.iter().zip(&binding.0)) {
            let Some(place) = place else { continue };
            let local = &mut locals[usize::from(*place)];
            local.translation = bone.translation.at(seconds).unwrap_or(local.translation);
            local.rotation = bone.rotation.at(seconds).unwrap_or(local.rotation);
            local.scale = bone.scale.at(seconds).unwrap_or(local.scale);
        }
        let mut nodes: Vec<Affine3A> = Vec::with_capacity(locals.len());
        for (local, above) in locals.iter().zip(&self.above) {
            let local = local.affine();
            nodes.push(above.map_or(local, |above| nodes[usize::from(above)] * local));
        }
        Pose(nodes)
    }

    /// Ce qui place les sommets : un placement par os qui en porte.
    pub fn carry<'a>(&'a self, pose: &'a Pose) -> impl ExactSizeIterator<Item = Affine3A> + 'a {
        self.carriers.iter().map(|&(node, bind)| pose.0[usize::from(node)] * bind)
    }
}

/// Un squelette dans une position : celle de chacun de ses nœuds dans le repère du modèle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pose(pub Vec<Affine3A>);
