//! Les trajets des cibles, donnés en fonction du temps : rien ne s'accumule d'un pas à l'autre, une cible est au même
//! endroit au même instant quelle que soit la façon dont le temps a été découpé.

use std::f64::consts::TAU;

use glam::Vec3;

use crate::settings::Path;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Motion {
    Still(Vec3),
    /// Un trajet du stand, parcouru sans fin depuis l'instant `since`.
    Lap {
        path: Path,
        size: f32,
        speed: f32,
        centre: Vec3,
        since: f64,
    },
    /// D'un lieu au suivant en ligne droite, chacun à son instant ; immobile avant le premier et après le dernier.
    Legs(Vec<(f64, Vec3)>),
}

impl Motion {
    pub fn at(&self, now: f64) -> Vec3 {
        match self {
            Self::Still(place) => *place,
            Self::Lap { path, size, speed, centre, since } => {
                *centre + offset(*path, f64::from(*size), f64::from(*speed) * (now - since))
            }
            Self::Legs(stops) => {
                let next = stops.partition_point(|(at, _)| *at <= now);
                match (next.checked_sub(1).map(|last| stops[last]), stops.get(next)) {
                    (Some((left_at, from)), Some((due_at, to))) => {
                        from.lerp(*to, ((now - left_at) / (due_at - left_at)) as f32)
                    }
                    (Some((_, place)), None) => place,
                    (None, Some((_, place))) => *place,
                    (None, None) => Vec3::ZERO,
                }
            }
        }
    }
}

/// Où on est, par rapport au centre du trajet, après avoir parcouru `walked` mètres.
fn offset(path: Path, size: f64, walked: f64) -> Vec3 {
    if size <= 0.0 {
        return Vec3::ZERO;
    }
    let half = size / 2.0;
    let (x, z) = match path {
        Path::Still => (0.0, 0.0),
        Path::Line => {
            let along = walked.rem_euclid(2.0 * size);
            (along.min(2.0 * size - along) - half, 0.0)
        }
        // Le côté du fond de gauche à droite, puis on revient vers le joueur, et ainsi de suite.
        Path::Square => {
            let along = walked.rem_euclid(4.0 * size);
            let on_side = along % size - half;
            match (along / size) as u32 {
                0 => (on_side, -half),
                1 => (half, on_side),
                2 => (-on_side, half),
                _ => (-half, -on_side),
            }
        }
        Path::Circle => {
            let (sin, cos) = (walked / size).rem_euclid(TAU).sin_cos();
            (sin * size, cos * size)
        }
    };
    Vec3::new(x as f32, 0.0, z as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lap(path: Path) -> Motion {
        Motion::Lap { path, size: 4.0, speed: 2.0, centre: Vec3::new(0.0, 0.0, -10.0), since: 5.0 }
    }

    #[test]
    fn the_line_goes_there_and_back() {
        let line = lap(Path::Line);
        assert_eq!(line.at(5.0), Vec3::new(-2.0, 0.0, -10.0));
        assert_eq!(line.at(7.0), Vec3::new(2.0, 0.0, -10.0));
        assert_eq!(line.at(8.0), Vec3::new(0.0, 0.0, -10.0));
        assert_eq!(line.at(9.0), line.at(5.0));
    }

    #[test]
    fn every_path_is_centred_and_walked_at_its_speed() {
        for path in [Path::Line, Path::Square, Path::Circle] {
            let motion = lap(path);
            let period = if path == Path::Circle { 4.0 * TAU / 2.0 } else { 8.0 };
            let places: Vec<Vec3> = (0..8000).map(|step| motion.at(f64::from(step) / 8000.0 * period)).collect();
            let middle = places.iter().sum::<Vec3>() / places.len() as f32;
            assert!(middle.abs_diff_eq(Vec3::new(0.0, 0.0, -10.0), 0.01), "{path:?} : {middle}");
            let walked: f32 = places.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
            assert!((walked - 2.0 * period as f32).abs() < 0.02, "{path:?} : {walked}");
        }
    }

    #[test]
    fn legs_are_reached_on_time_and_kept() {
        let legs = Motion::Legs(vec![(1.0, Vec3::ZERO), (2.0, Vec3::X), (3.0, Vec3::X), (4.0, Vec3::Z)]);
        assert_eq!(legs.at(0.0), Vec3::ZERO);
        assert_eq!(legs.at(1.25), Vec3::X * 0.25);
        assert_eq!(legs.at(2.7), Vec3::X);
        assert_eq!(legs.at(9.0), Vec3::Z);
    }
}
