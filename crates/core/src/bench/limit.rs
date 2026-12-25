//! La vitesse limite : celle à laquelle un passage sur deux réussit, cherchée en peu de passages.
//!
//! On suppose que la réussite baisse avec la vitesse selon une courbe logistique du logarithme de la vitesse, et qu'une
//! petite part des passages rate par accident, à toute vitesse. On garde la vraisemblance de chaque courbe possible (sa
//! limite, sa raideur, sa part d'accidents) ; chaque passage l'affine, et le suivant se joue à la vitesse dont on attend le
//! plus. Un passage raté par malchance pèse donc ce qu'il vaut, au lieu de couper la recherche en deux.
//!
//! Il y a un piège : entre le bras et le torse d'un personnage, il y a du vide. Un programme qui tire toujours avec le
//! même retard peut y envoyer sa balle à 5 m/s, et toucher le torse à 20. Une recherche qui rate d'abord à 5 ne
//! remonterait jamais. On commence donc par le plus rapide, en descendant par grands pas jusqu'à la première réussite :
//! mesuré sur les vraies formes, cela supprime ces erreurs sans rien coûter à la précision.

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
/// Les grands pas du début (en logarithme) : 1,7 fois moins vite à chaque fois. Le torse finit trois fois plus loin que le
/// vide qui le précède : deux pas au moins tombent donc sur lui.
const STRIDE: f64 = 0.55;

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
    /// Les grands pas qui restent à essayer, le plus rapide à la fin. Vide dès qu'un passage a réussi.
    strides: Vec<usize>,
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
        Self::on(Arc::new(Curves::new(slowest, fastest)))
    }

    /// La même recherche, à reprendre de zéro.
    pub fn afresh(&self) -> Self {
        Self::on(self.curves.clone())
    }

    fn on(curves: Arc<Curves>) -> Self {
        let count = ((curves.fastest / curves.slowest).ln() / STRIDE).ceil();
        let stride = |index: usize| ((index as f64 + 0.5) / count * (SPEEDS - 1) as f64).round() as usize;
        let strides = (0..count as usize).map(stride).collect();
        let mut search = Self { belief: curves.prior.clone(), curves, speed: 0, strides };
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
        if success {
            self.strides.clear();
        }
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
        if let Some(stride) = self.strides.pop() {
            self.speed = stride;
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chance::Chance;

    /// Quelqu'un dont on connaît la vraie courbe.
    struct Subject {
        limit: f64,
        width: f64,
        accidents: f64,
    }

    impl Subject {
        fn passes(&self, speed: f32, chance: &mut Chance) -> bool {
            let centre = self.limit.ln() - self.width * (1.0 - 2.0 * self.accidents).ln();
            let success = (1.0 - self.accidents) / (1.0 + ((f64::from(speed).ln() - centre) / self.width).exp());
            chance.between(0.0, 1.0) < success
        }
    }

    fn search(from: &LimitSearch, subject: &Subject, passes: usize, chance: &mut Chance) -> Estimate {
        let mut search = from.afresh();
        for _ in 0..passes {
            let success = subject.passes(search.speed(), chance);
            search.learn(success);
        }
        search.estimate()
    }

    /// L'intervalle annoncé à 90 % doit contenir la vraie limite neuf fois sur dix, et la valeur ne pencher d'aucun côté,
    /// pour des courbes plus ou moins raides et plus ou moins sujettes aux accidents.
    #[test]
    fn the_estimate_is_accurate_and_its_interval_honest() {
        let fresh = LimitSearch::new(0.5, 100.0);
        let mut chance = Chance::new(1);
        let (mut inside, mut errors) = (0, Vec::new());
        const RUNS: usize = 150;
        for _ in 0..RUNS {
            let subject = Subject {
                limit: chance.between(1.0_f64.ln(), 60.0_f64.ln()).exp(),
                width: chance.between(0.06_f64.ln(), 0.5_f64.ln()).exp(),
                accidents: chance.between(0.0, 0.1),
            };
            let estimate = search(&fresh, &subject, 24, &mut chance);
            let limit = subject.limit as f32;
            inside += usize::from((estimate.low..=estimate.high).contains(&limit));
            errors.push(f64::from(estimate.value / limit).ln());
        }
        let covered = inside as f64 / RUNS as f64;
        let bias = errors.iter().sum::<f64>() / RUNS as f64;
        errors.iter_mut().for_each(|error| *error = error.abs());
        errors.sort_by(f64::total_cmp);
        let (median, high) = (errors[RUNS / 2], errors[RUNS * 9 / 10]);
        assert!((0.85..=0.98).contains(&covered), "l'intervalle contient la vraie limite {covered} fois sur 1");
        assert!(bias.abs() < 0.04, "biais de {bias}");
        assert!(median < 0.10 && high < 0.30, "erreur médiane de {median}, neuvième décile {high}");
    }

    /// Un raté par malchance ne doit pas gâcher la mesure, où qu'il tombe.
    #[test]
    fn one_unlucky_pass_does_not_spoil_the_search() {
        for unlucky in 0..12 {
            let mut search = LimitSearch::new(0.5, 100.0);
            for pass in 0..24 {
                let success = search.speed() < 40.0 && pass != unlucky;
                search.learn(success);
            }
            let estimate = search.estimate();
            assert!((34.0..45.0).contains(&estimate.value), "raté au passage {unlucky} : {estimate:?}");
        }
    }

    /// Il touche le bras à moins de 4 m/s, passe entre le bras et le torse jusqu'à 9, et touche le torse jusqu'à 30.
    #[test]
    fn a_gap_in_the_body_does_not_trap_the_search() {
        let mut search = LimitSearch::new(0.5, 100.0);
        for _ in 0..24 {
            let speed = search.speed();
            search.learn(speed < 4.0 || (9.0..30.0).contains(&speed));
        }
        assert!((27.0..33.0).contains(&search.estimate().value), "{:?}", search.estimate());
    }

    #[test]
    fn a_limit_out_of_reach_is_given_as_the_bound() {
        for (success, bound) in [(true, 100.0), (false, 0.5)] {
            let mut search = LimitSearch::new(0.5, 100.0);
            for _ in 0..24 {
                search.learn(success);
            }
            assert!((search.estimate().value - bound).abs() < 1e-3, "{:?}", search.estimate());
            assert!((search.speed() - bound).abs() < 0.2 * bound, "{}", search.speed());
        }
    }
}
