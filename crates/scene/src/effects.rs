//! Ce que laisse un tir, d'une image à l'autre : la traînée de la balle, l'éclair au bout du canon, la marque sur le décor.

use std::collections::VecDeque;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::picture::ShotTrace;

/// Durées, en secondes. Une marque reste nette, puis s'efface.
const STREAK: f64 = 0.08;
const BLAZE: f64 = 0.04;
const MARK: f64 = 8.0;
const FADE: f64 = 2.0;

/// Demi-largeurs, en mètres.
const STREAK_SIZE: f32 = 0.0075;
const BLAZE_SIZE: f32 = 0.16;
const MARK_SIZE: f32 = 0.045;

/// Une balle partie de si près de ce qu'elle touche n'a pas de traînée.
const SHORTEST: f32 = 0.2;

/// Au-delà, la plus ancienne disparaît : le tampon de la carte graphique n'a jamais à grandir en pleine partie.
const MOST_SHOTS: usize = 128;
/// Ce qu'une image peut en montrer au plus : de quoi dimensionner ce tampon.
pub(crate) const MOST_SPRITES: usize = 3 * MOST_SHOTS;

/// `Sprite` dans `effects.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Sprite {
    start: Vec3,
    size: f32,
    end: Vec3,
    kind: u32,
    strength: f32,
    unused: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Shot {
    at: f64,
    /// Le bout du canon à l'instant du tir.
    from: Vec3,
    trace: ShotTrace,
}

/// Les derniers tirs, du plus ancien au plus récent.
#[derive(Debug, Default)]
pub(crate) struct Effects(VecDeque<Shot>);

impl Effects {
    /// Ajoute les balles qui viennent de partir du bout du canon, et donne ce qui se voit encore à l'instant `now`.
    pub fn show(&mut self, now: f64, muzzle: Vec3, shots: &[ShotTrace]) -> Vec<Sprite> {
        self.0.retain(|shot| (0.0..MARK).contains(&(now - shot.at)));
        self.0.extend(shots.iter().map(|&trace| Shot { at: now, from: muzzle, trace }));
        self.0.drain(..self.0.len().saturating_sub(MOST_SHOTS));
        // Les marques d'abord : la lumière passe par-dessus.
        let marks = self.0.iter().filter_map(|shot| shot.mark(now));
        let streaks = self.0.iter().filter_map(|shot| shot.streak(now));
        // L'éclair suit le canon, et le dernier tir remplace celui d'avant.
        let blaze = self.0.back().and_then(|shot| shot.blaze(now, muzzle));
        marks.chain(streaks).chain(blaze).collect()
    }

    /// Plus aucune trace : on a changé de terrain.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Shot {
    fn mark(&self, now: f64) -> Option<Sprite> {
        let normal = self.trace.scenery?;
        let strength = ((MARK - (now - self.at)) / FADE).min(1.0) as f32;
        // Juste au-dessus de la surface, d'autant plus qu'on la voit de loin.
        let lifted = self.trace.to + normal * (0.002 + 0.0005 * self.from.distance(self.trace.to));
        Some(Sprite::new(2, lifted, normal, MARK_SIZE, strength))
    }

    fn streak(&self, now: f64) -> Option<Sprite> {
        let strength = fading(now - self.at, STREAK)?;
        let long_enough = self.from.distance(self.trace.to) > SHORTEST;
        long_enough.then(|| Sprite::new(0, self.from, self.trace.to, STREAK_SIZE, strength))
    }

    fn blaze(&self, now: f64, muzzle: Vec3) -> Option<Sprite> {
        let strength = fading(now - self.at, BLAZE)?;
        // Un angle différent à chaque tir, mais toujours le même pour ce tir-là.
        let turn = (self.at * 1000.0).fract() as f32 * std::f32::consts::TAU;
        Some(Sprite::new(1, muzzle, Vec3::X * turn, BLAZE_SIZE, strength))
    }
}

impl Sprite {
    fn new(kind: u32, start: Vec3, end: Vec3, size: f32, strength: f32) -> Self {
        Self { start, size, end, kind, strength, unused: [0.0; 3] }
    }
}

/// De 1 à 0 en `lasts` secondes, puis rien.
fn fading(age: f64, lasts: f64) -> Option<f32> {
    (age < lasts).then_some((1.0 - age / lasts) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIT: ShotTrace = ShotTrace { to: Vec3::new(0.0, 1.0, -10.0), scenery: Some(Vec3::Z) };

    fn kinds(sprites: &[Sprite]) -> Vec<u32> {
        sprites.iter().map(|sprite| sprite.kind).collect()
    }

    #[test]
    fn a_shot_leaves_a_mark_that_outlives_its_light() {
        let mut effects = Effects::default();
        assert_eq!(kinds(&effects.show(1.0, Vec3::ZERO, &[HIT])), [2, 0, 1]);
        assert_eq!(kinds(&effects.show(1.05, Vec3::ZERO, &[])), [2, 0], "l'éclair est passé");
        let later = effects.show(6.0, Vec3::ZERO, &[]);
        assert_eq!((kinds(&later), later[0].strength), (vec![2], 1.0));
        assert!(effects.show(8.0, Vec3::ZERO, &[])[0].strength < 0.6, "elle s'efface");
        assert!(effects.show(9.5, Vec3::ZERO, &[]).is_empty());
    }

    #[test]
    fn a_long_burst_never_outgrows_the_buffer() {
        let mut effects = Effects::default();
        let most = (0..2000).map(|shot| effects.show(f64::from(shot) * 0.001, Vec3::ZERO, &[HIT]).len()).max();
        assert!(most.unwrap() <= MOST_SPRITES);
    }
}
