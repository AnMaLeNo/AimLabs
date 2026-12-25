//! La trajectoire de quelque chose dans le monde, relevée d'image en image.

use std::collections::VecDeque;

use aimlabs_bridge::Angles;

/// Relevés gardés, au plus.
const KEPT: usize = 48;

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
        Self { law, origin: Angles { yaw: 0.0, pitch: 0.0 }, samples: VecDeque::new(), fit: [[0.0; 3]; 2] }
    }

    /// Un relevé de plus. Les instants vont croissant. `within` : à combien de degrés près la loi doit coller aux relevés.
    pub fn add(&mut self, time: f64, direction: Angles, within: f64) {
        if self.samples.is_empty() {
            self.origin = direction;
        }
        if self.samples.len() == KEPT {
            self.samples.pop_front();
        }
        self.samples.push_back((time, self.origin.turn_to(direction).map(f64::from)));
        loop {
            self.fit = [0, 1].map(|axis| self.adjust(axis));
            if self.samples.len() <= 2 || self.worst_miss() <= within {
                return;
            }
            self.samples.pop_front();
        }
    }

    /// Nombre de relevés qui comptent.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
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
        let last = self.samples.back().map_or(0.0, |(time, _)| *time);
        let terms = match self.law {
            Law::Steady => 2,
            Law::Accelerating => 3,
        };
        let terms = terms.min(self.samples.len());
        // Les équations normales, en millisecondes pour que leurs nombres se ressemblent.
        let mut system = [[0.0; 4]; 3];
        for (time, place) in &self.samples {
            let since = (time - last) * 1e3;
            let powers = [1.0, since, since * since];
            for row in 0..terms {
                for column in 0..terms {
                    system[row][column] += powers[row] * powers[column];
                }
                system[row][3] += powers[row] * place[axis];
            }
        }
        let [place, speed, half_acceleration] = solve(system, terms);
        [place, speed * 1e3, half_acceleration * 1e6]
    }
}

fn value([place, speed, half_acceleration]: [f64; 3], since: f64) -> f64 {
    place + (speed + half_acceleration * since) * since
}

/// Résout les `count` premières équations, par élimination. Une inconnue que rien ne détermine vaut zéro.
fn solve(mut system: [[f64; 4]; 3], count: usize) -> [f64; 3] {
    for pivot in 0..count {
        for row in pivot + 1..count {
            let share = if system[pivot][pivot] > 1e-12 { system[row][pivot] / system[pivot][pivot] } else { 0.0 };
            for column in pivot..4 {
                system[row][column] -= share * system[pivot][column];
            }
        }
    }
    let mut unknowns = [0.0; 3];
    for row in (0..count).rev() {
        let known: f64 = (row + 1..count).map(|column| system[row][column] * unknowns[column]).sum();
        if system[row][row] > 1e-12 {
            unknowns[row] = (system[row][3] - known) / system[row][row];
        }
    }
    unknowns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(law: Law, places: impl IntoIterator<Item = (f64, f64)>) -> Path {
        let mut path = Path::new(law);
        for (time, right) in places {
            path.add(time, Angles { yaw: -right as f32, pitch: 1.0 }, 0.08);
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
        assert_right(&path, 0.030, 1.2, 1e-3);
        assert!((path.speed()[0] - 40.0).abs() < 0.1 && path.speed()[1].abs() < 0.1);
    }

    #[test]
    fn a_hand_that_speeds_up_is_continued() {
        let path =
            path(Law::Accelerating, every_millisecond(0, 15).map(|time| (time, 100.0 * time + 8000.0 * time * time)));
        assert_right(&path, 0.018, 1.8 + 2.592, 0.01);
    }

    #[test]
    fn noise_is_averaged_out() {
        let noise = [0.04, -0.03, 0.01, -0.05, 0.03, 0.02, -0.02];
        let places =
            every_millisecond(0, 35).zip(noise.iter().cycle()).map(|(time, noise)| (time, 10.0 * time + noise));
        let path = path(Law::Steady, places);
        assert_eq!(path.len(), 35);
        assert_right(&path, 0.037, 0.37, 0.02);
    }

    #[test]
    fn a_change_of_pace_is_noticed_within_a_few_images() {
        // Immobile pendant cinquante images, puis il part à 200°/s.
        let place = |time: f64| (time - 0.050).max(0.0) * 200.0;
        let path = path(Law::Steady, every_millisecond(0, 54).map(|time| (time, place(time))));
        assert_right(&path, 0.060, 2.0, 0.05);
    }

    #[test]
    fn one_or_two_samples_already_say_something() {
        assert_eq!(Path::new(Law::Steady).at(1.0), None);
        assert_right(&path(Law::Accelerating, [(1.0, 5.0)]), 2.0, 5.0, 1e-6);
        assert_right(&path(Law::Accelerating, [(1.0, 5.0), (1.5, 6.0)]), 2.0, 7.0, 1e-5);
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
