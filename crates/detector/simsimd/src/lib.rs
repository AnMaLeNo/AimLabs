//! Le peu de [SimSIMD](https://crates.io/crates/simsimd) dont Turso a besoin, sans C.
//!
//! CubeCL garde les noyaux qu'il compile dans une base de données, Turso, qui sait aussi comparer des vecteurs, et compile
//! pour cela une bibliothèque C qu'on ne peut pas refuser. Rien ici ne compare de vecteurs. `[patch.crates-io]`, à la racine
//! du projet, met ce crate à sa place : les mêmes réponses, avec les boucles les plus simples.

pub type Distance = f64;

/// Des comparaisons entre deux vecteurs. Rien si leurs longueurs diffèrent.
pub trait SpatialSimilarity: Copy + Into<f64> {
    fn dot(a: &[Self], b: &[Self]) -> Option<Distance> {
        sum(a, b, |a, b| a * b)
    }

    fn euclidean(a: &[Self], b: &[Self]) -> Option<Distance> {
        sum(a, b, |a, b| (a - b).powi(2)).map(f64::sqrt)
    }

    /// Un moins le cosinus de leur angle. Un vecteur nul est identique à un autre, et le plus loin possible du reste.
    fn cosine(a: &[Self], b: &[Self]) -> Option<Distance> {
        let (dot, lengths) = (Self::dot(a, b)?, (Self::dot(a, a)? * Self::dot(b, b)?).sqrt());
        Some(match (dot, lengths) {
            _ if lengths > 0.0 => (1.0 - dot / lengths).max(0.0),
            _ if Self::dot(a, a) == Self::dot(b, b) => 0.0,
            _ => 1.0,
        })
    }
}

impl SpatialSimilarity for f32 {}
impl SpatialSimilarity for f64 {}

fn sum<T: Copy + Into<f64>>(a: &[T], b: &[T], term: impl Fn(f64, f64) -> f64) -> Option<Distance> {
    (a.len() == b.len()).then(|| a.iter().zip(b).map(|(a, b)| term((*a).into(), (*b).into())).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors_are_compared_as_expected() {
        let (a, b) = ([3.0_f32, 0.0], [0.0_f32, 4.0]);
        assert_eq!((f32::dot(&a, &b), f32::dot(&a, &a)), (Some(0.0), Some(9.0)));
        assert_eq!(f32::euclidean(&a, &b), Some(5.0));
        assert_eq!((f32::cosine(&a, &b), f32::cosine(&a, &a)), (Some(1.0), Some(0.0)));
        assert_eq!((f64::cosine(&[0.0], &[0.0]), f64::cosine(&[0.0], &[2.0])), (Some(0.0), Some(1.0)));
        assert_eq!(f64::dot(&[1.0], &[]), None);
    }
}
