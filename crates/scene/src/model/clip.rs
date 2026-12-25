//! Une animation : des images à cadence fixe, os par os. Elle peut venir d'un autre fichier que celui du squelette.

use aimlabs_assets::glb::{BoneKeys, Keys};
use glam::{Quat, Vec3};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Clip {
    /// Sa durée à vitesse normale.
    pub seconds: f32,
    /// Images par seconde.
    rate: f32,
    pub bones: Vec<Bone>,
}

/// Les mouvements d'un os, retrouvé par son nom dans le squelette qu'on anime.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Bone {
    pub name: String,
    pub translation: Track<Vec3>,
    pub rotation: Track<Quat>,
    pub scale: Track<Vec3>,
}

/// Une valeur par image du clip ; une seule si elle ne change pas ; aucune si le clip n'en dit rien.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Track<T> {
    values: Vec<T>,
    /// Passe d'une valeur à la suivante sans transition.
    jumps: bool,
}

/// Un instant d'un clip : une image, et le chemin fait vers la suivante, de 0 à 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moment {
    image: usize,
    part: f32,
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

impl<T> Default for Track<T> {
    fn default() -> Self {
        Self { values: Vec::new(), jumps: false }
    }
}

impl<T: Blend> Track<T> {
    /// Une valeur pour chacune des `images` d'un clip.
    fn new(keys: Keys<T>, images: usize, rate: f32) -> Self {
        let still = keys.values.windows(2).all(|pair| pair[0] == pair[1]);
        let count = if still { keys.values.len().min(1) } else { images };
        let on_time = |(image, time): (usize, &f32)| (time * rate - image as f32).abs() < 0.01;
        let values = if keys.values.len() == count && keys.times.iter().enumerate().all(on_time) {
            keys.values
        } else {
            (0..count).map(|image| value_at(&keys, image as f32 / rate)).collect()
        };
        Self { values, jumps: keys.jumps }
    }

    pub fn moves(&self) -> bool {
        self.values.len() > 1
    }

    /// Toutes ses valeurs, image après image.
    pub fn values(&self) -> &[T] {
        &self.values
    }

    /// Sa valeur de départ, qui est la seule si elle ne bouge pas.
    pub fn first(&self) -> Option<T> {
        self.values.first().copied()
    }

    pub fn at(&self, Moment { image, part }: Moment) -> Option<T> {
        match self.values.get(image..image + 2) {
            Some(&[value, next]) if !self.jumps => Some(value.blend(next, part)),
            Some(&[_, next]) if part >= 1.0 => Some(next),
            _ => self.values.get(image).or(self.values.last()).copied(),
        }
    }
}

fn value_at<T: Blend>(keys: &Keys<T>, seconds: f32) -> T {
    let next = keys.times.partition_point(|&time| time <= seconds).min(keys.values.len() - 1);
    let last = next.saturating_sub(1);
    let (from, to) = (keys.times[last], keys.times[next]);
    if keys.jumps || to <= from || seconds >= to {
        return keys.values[if seconds >= to { next } else { last }];
    }
    keys.values[last].blend(keys.values[next], ((seconds - from) / (to - from)).max(0.0))
}

impl Clip {
    pub fn new(bones: Vec<BoneKeys>) -> Self {
        // Les pistes qui ne bougent pas n'ont que deux instants : c'est la plus fournie qui donne la cadence.
        let times = bones.iter().flat_map(|bone| [&bone.translation.times, &bone.rotation.times, &bone.scale.times]);
        let finest = times.clone().max_by_key(|times| times.len());
        let seconds = times.filter_map(|times| times.last()).copied().fold(0.0, f32::max);
        let step = finest.filter(|times| times.len() > 1).map(|times| times[1] - times[0]).filter(|step| *step > 0.0);
        let rate = step.map_or(1.0, f32::recip);
        let images = (seconds * rate).round() as usize + 1;
        let bones = bones.into_iter().map(|bone| Bone {
            name: bone.name,
            translation: Track::new(bone.translation, images, rate),
            rotation: Track::new(bone.rotation, images, rate),
            scale: Track::new(bone.scale, images, rate),
        });
        Self { seconds, rate, bones: bones.collect() }
    }

    /// Un clip trop court garde sa dernière image.
    pub fn moment(&self, seconds: f32) -> Moment {
        let place = (seconds.clamp(0.0, self.seconds) * self.rate).max(0.0);
        let image = (place as usize).min(((self.seconds * self.rate).round() as usize).saturating_sub(1));
        Moment { image, part: (place - image as f32).min(1.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving(times: &[f32], values: &[f32], jumps: bool) -> Keys<Vec3> {
        Keys { times: times.to_vec(), values: values.iter().map(|&x| Vec3::X * x).collect(), jumps }
    }

    #[test]
    fn a_clip_is_read_between_its_images_and_keeps_its_last() {
        let bone = BoneKeys {
            name: "Root".into(),
            translation: moving(&[0.0, 0.25, 0.5], &[0.0, 1.0, 5.0], false),
            // Moins fournie que l'autre : elle est ramenée à la même cadence.
            scale: moving(&[0.0, 0.5], &[1.0, 3.0], false),
            ..BoneKeys::default()
        };
        let clip = Clip::new(vec![bone]);
        assert_eq!(clip.seconds, 0.5);
        let bone = &clip.bones[0];
        let at = |seconds| {
            let moment = clip.moment(seconds);
            (bone.translation.at(moment).unwrap().x, bone.scale.at(moment).unwrap().x)
        };
        for (seconds, expected) in [(0.0, (0.0, 1.0)), (0.125, (0.5, 1.5)), (0.375, (3.0, 2.5)), (9.0, (5.0, 3.0))] {
            let (translation, scale) = at(seconds);
            assert!((translation - expected.0).abs() < 1e-5 && (scale - expected.1).abs() < 1e-5, "à {seconds} s");
        }
        assert_eq!(bone.rotation.at(clip.moment(0.1)), None, "le clip n'en dit rien");
    }

    #[test]
    fn a_track_that_jumps_never_shows_what_is_between() {
        let bone = BoneKeys { scale: moving(&[0.0, 0.25, 0.5], &[0.0, 0.0, 1.0], true), ..BoneKeys::default() };
        let clip = Clip::new(vec![bone]);
        let seen: Vec<f32> = [0.0, 0.3, 0.49, 0.5].map(|t| clip.bones[0].scale.at(clip.moment(t)).unwrap().x).into();
        assert_eq!(seen, [0.0, 0.0, 0.0, 1.0]);
    }
}
