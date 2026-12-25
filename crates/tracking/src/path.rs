//! La trajectoire de quelque chose dans le monde, relevée d'image en image.

use std::collections::VecDeque;

use aimlabs_bridge::Angles;

/// Relevés gardés, au plus.
const KEPT: usize = 48;
/// Une main change d'allure : plus vieux que cela, en secondes, son mouvement ne dit plus rien du suivant. Sauf s'il en
/// reste trop peu.
const RECENT: f64 = 0.025;
const PLENTY: usize = 8;
/// Une accélération passe par trois points, quels qu'ils soient : il en faut davantage pour qu'elle dise quelque chose.
const ENOUGH_TO_CURVE: usize = 6;

/// Où c'était, à quelle vitesse, où ce sera.
///
/// On n'en retient que la plus longue suite récente qu'une même loi explique. Quand la cible change d'allure, les relevés
/// d'avant cessent de coller et s'en vont d'eux-mêmes : la mesure est précise tant que rien ne change, et vive quand tout
/// change.
#[derive(Debug, Clone)]
pub struct Path {
    law: Law,
    /// Les angles se comptent à partir de là, vers la droite et vers le haut : ils ne font pas le tour.
    origin: Angles,
    samples: VecDeque<(f64, [f64; 2])>,
    /// Pour la droite et pour le haut : la place, la vitesse et la demi-accélération au dernier relevé.
    fit: [[f64; 3]; 2],
    doubt: f64,
}

/// Ce qu'on suppose du mouvement entre quelques images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Law {
    /// À vitesse constante : quelqu'un qui marche.
    Steady,
    /// Avec une accélération constante : une main sur une souris.
    Accelerating,
}

impl Path {
    pub fn new(law: Law) -> Self {
        Self {
            law,
            origin: Angles { yaw: 0.0, pitch: 0.0 },
            samples: VecDeque::new(),
            fit: [[0.0; 3]; 2],
            doubt: f64::INFINITY,
        }
    }

    /// Un relevé de plus. Les instants vont croissant. `within` : l'erreur, en degrés, qu'un relevé ne dépasse presque
    /// jamais. Au-delà, c'est que l'allure a changé.
    pub fn add(&mut self, time: f64, direction: Angles, within: f64) {
        if self.samples.is_empty() {
            self.origin = direction;
        }
        let stale = self.law == Law::Accelerating && self.samples.len() > PLENTY && time - self.samples[0].0 > RECENT;
        if stale || self.samples.len() == KEPT {
            self.samples.pop_front();
        }
        self.samples.push_back((time, self.origin.turn_to(direction).map(f64::from)));
        loop {
            self.doubt = within / self.spread().sqrt();
            self.fit = [0, 1].map(|axis| self.adjust(axis));
            if self.samples.len() <= 2 || self.worst_miss() <= within {
                return;
            }
            self.samples.pop_front();
        }
    }

    /// Nombre de relevés qui comptent.
    pub fn count(&self) -> usize {
        self.samples.len()
    }

    /// L'instant du dernier relevé.
    pub fn last(&self) -> Option<f64> {
        self.samples.back().map(|(time, _)| *time)
    }

    /// Où c'est à cet instant, passé ou à venir. Rien tant qu'il n'y a aucun relevé.
    pub fn at(&self, time: f64) -> Option<Angles> {
        let (last, _) = self.samples.back()?;
        let [right, up] = self.fit.map(|fit| value(fit, time - last) as f32);
        Some(Angles { yaw: self.origin.yaw - right, pitch: self.origin.pitch + up })
    }

    /// Vers la droite et vers le haut, en degrés par seconde, au dernier relevé.
    pub fn speed(&self) -> [f64; 2] {
        self.fit.map(|[_, speed, _]| speed)
    }

    /// La vitesse que les erreurs de relevé suffiraient à donner, en degrés par seconde. À l'infini avec un seul relevé.
    pub fn doubt(&self) -> f64 {
        self.doubt
    }

    /// De combien les relevés s'étalent dans le temps : la somme des carrés de leurs écarts à l'instant moyen.
    fn spread(&self) -> f64 {
        let count = self.samples.len() as f64;
        let middle = self.samples.iter().map(|(time, _)| time / count).sum::<f64>();
        self.samples.iter().map(|(time, _)| (time - middle).powi(2)).sum()
    }

    fn worst_miss(&self) -> f64 {
        let last = self.samples.back().map_or(0.0, |(time, _)| *time);
        let miss = |(time, place): &(f64, [f64; 2])| {
            let [right, up] = [0, 1].map(|axis| place[axis] - value(self.fit[axis], time - last));
            right.hypot(up)
        };
        self.samples.iter().map(miss).fold(0.0, f64::max)
    }

    /// La loi qui passe au plus près des relevés, aux moindres carrés.
    fn adjust(&self, axis: usize) -> [f64; 3] {
        let last = self.last().unwrap_or(0.0);
        // En millisecondes : les puissances du temps se ressemblent davantage.
        let samples = || self.samples.iter().map(|(time, place)| ((time - last) * 1e3, place[axis]));
        if self.law == Law::Accelerating && self.samples.len() >= ENOUGH_TO_CURVE {
            let mut system = [[0.0; 4]; 3];
            for (since, place) in samples() {
                let powers = [1.0, since, since * since];
                for row in 0..3 {
                    for column in 0..3 {
                        system[row][column] += powers[row] * powers[column];
                    }
                    system[row][3] += powers[row] * place;
                }
            }
            let [place, speed, half_acceleration] = solve(system);
            return [place, speed * 1e3, half_acceleration * 1e6];
        }
        let count = self.samples.len() as f64;
        let (middle, center) = samples().fold((0.0, 0.0), |sum, (since, place)| (sum.0 + since, sum.1 + place));
        let (middle, center) = (middle / count, center / count);
        let spread = self.spread();
        if spread < 1e-15 {
            return [center, 0.0, 0.0];
        }
        let speed = samples().map(|(since, place)| (since - middle) * (place - center)).sum::<f64>() * 1e-3 / spread;
        // Ce que les erreurs de relevé suffiraient à donner n'est pas une vitesse.
        let speed = speed * speed * speed / (speed * speed + self.doubt * self.doubt);
        [center - speed * middle * 1e-3, speed, 0.0]
    }
}

fn value([place, speed, half_acceleration]: [f64; 3], since: f64) -> f64 {
    place + (speed + half_acceleration * since) * since
}

/// Résout trois équations à trois inconnues, par élimination.
fn solve(mut system: [[f64; 4]; 3]) -> [f64; 3] {
    for pivot in 0..3 {
        for row in pivot + 1..3 {
            let share = system[row][pivot] / system[pivot][pivot];
            for column in pivot..4 {
                system[row][column] -= share * system[pivot][column];
            }
        }
    }
    let mut unknowns = [0.0; 3];
    for row in (0..3).rev() {
        let known: f64 = (row + 1..3).map(|column| system[row][column] * unknowns[column]).sum();
        unknowns[row] = (system[row][3] - known) / system[row][row];
    }
    unknowns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(law: Law, places: impl IntoIterator<Item = (f64, f64)>) -> Path {
        let mut path = Path::new(law);
        for (time, right) in places {
            path.add(time, Angles { yaw: -right as f32, pitch: 1.0 }, 0.06);
        }
        path
    }

    fn assert_right(path: &Path, time: f64, expected: f64, within: f64) {
        let found = -f64::from(path.at(time).unwrap().yaw);
        assert!((found - expected).abs() < within, "{found} au lieu de {expected} à {time}");
    }

    fn every_millisecond(from: u32, to: u32) -> impl Iterator<Item = f64> {
        (from..to).map(|index| f64::from(index) * 1e-3)
    }

    #[test]
    fn a_walk_is_continued() {
        let path = path(Law::Steady, every_millisecond(0, 20).map(|time| (time, 40.0 * time)));
        assert_right(&path, 0.030, 1.2, 0.01);
        assert!((path.speed()[0] - 40.0).abs() < 0.5 && path.speed()[1].abs() < 0.1);
    }

    #[test]
    fn a_hand_that_speeds_up_is_continued() {
        let path =
            path(Law::Accelerating, every_millisecond(0, 15).map(|time| (time, 100.0 * time + 8000.0 * time * time)));
        assert_right(&path, 0.018, 1.8 + 2.592, 0.01);
    }

    #[test]
    fn a_view_put_elsewhere_does_not_swing_back() {
        let place = |time: f64| if time < 0.010 { 0.0 } else { 20.0 };
        let path = path(Law::Accelerating, every_millisecond(0, 13).map(|time| (time, place(time))));
        assert_right(&path, 0.030, 20.0, 0.01);
    }

    #[test]
    fn noise_is_averaged_out() {
        let noise = [0.04, -0.03, 0.01, -0.05, 0.03, 0.02, -0.02];
        let places =
            every_millisecond(0, 35).zip(noise.iter().cycle()).map(|(time, noise)| (time, 10.0 * time + noise));
        let path = path(Law::Steady, places);
        assert_eq!(path.count(), 35);
        assert_right(&path, 0.037, 0.37, 0.02);
    }

    #[test]
    fn a_change_of_pace_is_noticed_within_a_few_images() {
        // Immobile pendant cinquante images, puis il part à 200°/s.
        let place = |time: f64| (time - 0.050).max(0.0) * 200.0;
        let path = path(Law::Steady, every_millisecond(0, 54).map(|time| (time, place(time))));
        assert_right(&path, 0.060, 2.0, 0.1);
    }

    #[test]
    fn a_wrong_look_is_not_a_speed() {
        // Immobile, mais vu un vingtième de degré trop à droite la deuxième fois : à 2 ms d'écart, ce serait 25°/s.
        let path = path(Law::Steady, [(0.0, 0.0), (0.002, 0.05)]);
        assert!(path.speed()[0] < 10.0, "{:?}", path.speed());
    }

    #[test]
    fn one_or_two_samples_already_say_something() {
        assert_eq!(Path::new(Law::Steady).at(1.0), None);
        assert_right(&path(Law::Accelerating, [(1.0, 5.0)]), 2.0, 5.0, 1e-6);
        assert_right(&path(Law::Accelerating, [(1.0, 5.0), (1.5, 6.0)]), 2.0, 7.0, 0.02);
    }

    #[test]
    fn the_same_instant_twice_does_not_break_the_measure() {
        assert_right(&path(Law::Steady, [(1.0, 5.0), (1.0, 5.0), (1.0, 5.0)]), 2.0, 5.0, 1e-6);
    }

    #[test]
    fn going_round_does_not_jump() {
        let mut path = Path::new(Law::Steady);
        for step in 0..10 {
            let yaw = 178.5 + 0.5 * step as f32;
            path.add(
                f64::from(step) * 0.01,
                Angles { yaw: if yaw > 180.0 { yaw - 360.0 } else { yaw }, pitch: 0.0 },
                0.05,
            );
        }
        let ahead = path.at(0.10).unwrap();
        let [right, _] = ahead.turn_to(Angles { yaw: -176.5, pitch: 0.0 });
        assert!(right.abs() < 0.01, "{ahead:?}");
    }
}
