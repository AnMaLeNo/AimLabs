//! La vitesse limite : celle à laquelle un passage sur deux réussit, cherchée en peu de passages.
//!
//! On suppose que la réussite baisse avec la vitesse selon une courbe logistique du logarithme de la vitesse, et qu'une
//! petite part des passages rate par accident, à toute vitesse. On garde la vraisemblance de chaque courbe possible (sa
//! limite, sa raideur, sa part d'accidents) ; chaque passage l'affine, et le suivant se joue à la vitesse dont on attend le
//! plus. Un passage raté par malchance pèse donc ce qu'il vaut, au lieu de couper la recherche en deux.

use std::sync::Arc;

use super::Estimate;

/// Raideurs essayées : pour un facteur e^(2 × raideur) sur la vitesse, on passe de 88 % à 50 % de réussite.
const WIDTHS: [f64; 6] = [0.06, 0.10, 0.16, 0.26, 0.42, 0.68];
/// Parts d'accidents essayées, et combien on y croit d'avance.
const ACCIDENTS: [(f64, f64); 4] = [(0.01, 0.4), (0.04, 0.3), (0.1, 0.2), (0.2, 0.1)];
/// Limites essayées, réparties en logarithme, et courbes qui ont chacune pour limite.
const LIMITS: usize = 161;
const PER_LIMIT: usize = WIDTHS.len() * ACCIDENTS.len();
/// Elles débordent d'autant des vitesses permises (en logarithme) : une limite peut être hors de portée de l'épreuve.
const MARGIN: f64 = 1.0;
/// Vitesses entre lesquelles on choisit celle du passage suivant.
const SPEEDS: usize = 49;

/// Ce qui ne dépend que des bornes : les courbes, et leur réussite à chaque vitesse.
#[derive(Debug)]
struct Curves {
    slowest: f64,
    fastest: f64,
    /// Logarithme de la vitesse à laquelle chaque courbe passe par une réussite sur deux.
    halfway: Vec<f64>,
    prior: Vec<f64>,
    /// Réussite de chaque courbe à chaque vitesse : `SPEEDS` lignes d'autant de courbes.
    success: Vec<f32>,
}

#[derive(Debug, Clone)]
pub(super) struct LimitSearch {
    curves: Arc<Curves>,
    /// Vraisemblance de chaque courbe ; leur somme vaut 1.
    belief: Vec<f64>,
    speed: usize,
}

impl Curves {
    fn speed(&self, index: usize) -> f64 {
        self.slowest.ln() + (self.fastest / self.slowest).ln() * index as f64 / (SPEEDS - 1) as f64
    }

    fn new(slowest: f32, fastest: f32) -> Self {
        let mut curves = Self {
            slowest: f64::from(slowest),
            fastest: f64::from(fastest),
            halfway: Vec::new(),
            prior: Vec::new(),
            success: Vec::new(),
        };
        let (low, high) = (curves.slowest.ln() - MARGIN, curves.fastest.ln() + MARGIN);
        let mut shapes = Vec::new();
        for limit in (0..LIMITS).map(|index| low + (high - low) * index as f64 / (LIMITS - 1) as f64) {
            for width in WIDTHS {
                for (accidents, weight) in ACCIDENTS {
                    // La courbe est décalée pour que sa réussite, accidents compris, vaille un sur deux à `limit`.
                    let centre = limit - width * (1.0 - 2.0 * accidents).ln();
                    curves.halfway.push(limit);
                    curves.prior.push(weight / (LIMITS * WIDTHS.len()) as f64);
                    shapes.push((centre, width, accidents));
                }
            }
        }
        curves.success = (0..SPEEDS)
            .map(|index| curves.speed(index))
            .flat_map(|speed| {
                shapes.iter().map(move |(centre, width, accidents)| {
                    ((1.0 - accidents) / (1.0 + ((speed - centre) / width).exp())) as f32
                })
            })
            .collect();
        curves
    }

    fn at(&self, speed: usize) -> &[f32] {
        let count = self.halfway.len();
        &self.success[speed * count..(speed + 1) * count]
    }
}

impl LimitSearch {
    pub fn new(slowest: f32, fastest: f32) -> Self {
        let curves = Arc::new(Curves::new(slowest, fastest));
        let mut search = Self { belief: curves.prior.clone(), curves, speed: 0 };
        search.choose();
        search
    }

    /// La même recherche, à reprendre de zéro.
    pub fn afresh(&self) -> Self {
        let mut search = Self { belief: self.curves.prior.clone(), ..self.clone() };
        search.choose();
        search
    }

    /// La vitesse du passage suivant, en m/s.
    pub fn speed(&self) -> f32 {
        self.curves.speed(self.speed).exp() as f32
    }

    /// Le passage à cette vitesse a réussi, ou raté.
    pub fn learn(&mut self, success: bool) {
        for (belief, chance) in self.belief.iter_mut().zip(self.curves.at(self.speed)) {
            *belief *= f64::from(if success { *chance } else { 1.0 - chance });
        }
        let total: f64 = self.belief.iter().sum();
        self.belief.iter_mut().for_each(|belief| *belief /= total);
        self.choose();
    }

    /// La limite la plus vraisemblable et l'intervalle qui la contient neuf fois sur dix, ramenés aux vitesses permises :
    /// une limite égale à une borne peut donc être au-delà.
    pub fn estimate(&self) -> Estimate {
        let quantile = |part: f64| {
            // Les courbes sont rangées par limite croissante, par paquets de même limite.
            let mut below = 0.0;
            let mut before = self.curves.halfway[0];
            for (index, beliefs) in self.belief.as_chunks::<PER_LIMIT>().0.iter().enumerate() {
                let here = self.curves.halfway[index * PER_LIMIT];
                let weight: f64 = beliefs.iter().sum();
                if below + weight >= part {
                    // Entre deux limites essayées, à proportion.
                    let step = here - before;
                    return here - step / 2.0 + step * (part - below) / weight;
                }
                below += weight;
                before = here;
            }
            before
        };
        let speed = |part| quantile(part).exp().clamp(self.curves.slowest, self.curves.fastest) as f32;
        Estimate { value: speed(0.5), low: speed(0.05), high: speed(0.95) }
    }

    /// La vitesse après laquelle on s'attend à connaître la limite au plus près : celle dont la réponse, oui ou non,
    /// déplacera le plus ce qu'on en croit (la variance attendue après le passage est alors la plus petite).
    fn choose(&mut self) {
        let mean: f64 = self.belief.iter().zip(&self.curves.halfway).map(|(belief, limit)| belief * limit).sum();
        let gain = |speed: usize| {
            let (mut chance, mut moment) = (0.0, 0.0);
            for ((belief, limit), success) in self.belief.iter().zip(&self.curves.halfway).zip(self.curves.at(speed)) {
                let weight = belief * f64::from(*success);
                chance += weight;
                moment += weight * (limit - mean);
            }
            moment * moment / (chance * (1.0 - chance)).max(1e-12)
        };
        let best = (0..SPEEDS).map(|speed| (speed, gain(speed))).max_by(|a, b| a.1.total_cmp(&b.1));
        self.speed = best.map_or(0, |(speed, _)| speed);
    }
}
