//! La vitesse limite : celle à laquelle un passage sur deux réussit, cherchée en peu de passages.
//!
//! On garde la vraisemblance d'un grand nombre d'explications : une façon de passer l'épreuve, la vitesse limite qui irait
//! avec, une part de passages ratés par accident. Chaque passage les départage, et le suivant se joue à la vitesse dont on
//! attend le plus. Un raté par malchance pèse donc ce qu'il vaut, au lieu de couper la recherche en deux.
//!
//! La réussite ne baisse pas régulièrement avec la vitesse. Qui tire 8 ms trop tard touche le bras à 10 m/s, le vide entre
//! le bras et le torse à 13, le torse de 15 à 50. Une recherche qui l'ignore s'arrête au bras, cinq fois trop bas, dès qu'un
//! passage rate au mauvais moment. Mais l'épreuve connaît le corps qui passe : pour les façons connues de la passer, la
//! réussite se calcule à chaque vitesse, vides compris. Les autres ont une courbe qui baisse simplement.

use super::Estimate;

/// Ce qui passe sous le réticule, dans un sens : le début et la fin de chaque morceau du corps, en mètres parcourus depuis le
/// premier contact.
pub(super) type Track = Vec<(f64, f64)>;

/// Ce qu'un passage juge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Judged {
    Shots,
    Marks,
}

/// Une façon de passer l'épreuve : sa réussite sur ce corps, selon le chemin que fait la cible pendant le temps qui la limite.
/// À cette vitesse-là ou à une autre, c'est ce chemin seul qui compte.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Habit {
    /// La balle part toujours avec le même retard, à cette dispersion près.
    Late(f64),
    /// La balle part quand le milieu du corps passe, à une erreur près.
    Centred,
    /// Une image de temps en temps : il suffit qu'une seule montre la cible sous le réticule.
    Glimpses,
    /// N'importe quoi d'autre : une courbe qui baisse, plus ou moins raide.
    Other(f64),
}

/// Combien on croit d'avance à chaque façon de tirer, et de signaler.
const SHOOTING: [(Habit, f64); 11] = [
    (Habit::Late(0.025), 0.08),
    (Habit::Late(0.05), 0.08),
    (Habit::Late(0.09), 0.08),
    (Habit::Late(0.16), 0.08),
    (Habit::Late(0.3), 0.08),
    (Habit::Centred, 0.3),
    (Habit::Other(0.08), 0.06),
    (Habit::Other(0.14), 0.06),
    (Habit::Other(0.24), 0.06),
    (Habit::Other(0.42), 0.06),
    (Habit::Other(0.7), 0.06),
];
const MARKING: [(Habit, f64); 4] =
    [(Habit::Glimpses, 0.7), (Habit::Other(0.14), 0.1), (Habit::Other(0.35), 0.1), (Habit::Other(0.7), 0.1)];
/// Parts d'accidents essayées, et combien on y croit d'avance.
const ACCIDENTS: [(f64, f64); 4] = [(0.01, 0.4), (0.04, 0.3), (0.1, 0.2), (0.2, 0.1)];

/// Les vitesses qu'on essaie, réparties en logarithme : au plus tant d'intervalles, et pas plus serrés que cela.
const MOST_SPEEDS: usize = 48;
const FINEST: f64 = 0.06;
/// Les limites possibles sont trois fois plus serrées. Il y en a aussi au-delà des vitesses permises, jusqu'à cet écart (en
/// logarithme) et ce nombre de pas : une limite peut être hors de portée de l'épreuve.
const LIMITS_PER_SPEED: usize = 3;
const MARGIN: f64 = 1.0;
const MOST_MARGIN: f64 = 100.0;
/// Combien de fois une balle peut dire où essayer. Au-delà, ce tireur-là n'est pas simplement en retard.
const MOST_HINTS: u32 = 4;

/// Tout ce qui se calcule avant le premier passage. Une explication est une façon de passer l'épreuve et une part d'accidents,
/// pour chacune des limites possibles.
#[derive(Debug, Clone)]
struct Explanations {
    /// Logarithme de la vitesse la plus lente.
    slowest: f64,
    /// Entre deux limites possibles, en logarithme. La première est de `margin` pas sous la vitesse la plus lente.
    step: f64,
    margin: usize,
    limits: usize,
    speeds: usize,
    /// Ce qu'on croit d'avance de chaque explication, à limite donnée.
    credit: Vec<f64>,
    /// Pour chaque sens, la réussite de chaque explication, d'une vitesse bien plus rapide que sa limite à une bien plus
    /// lente, pas à pas : toutes les limites à une vitesse donnée s'y suivent.
    success: [Vec<f32>; 2],
}

#[derive(Debug, Clone)]
pub(super) struct LimitSearch {
    known: Explanations,
    /// Vraisemblance de chaque explication, limite après limite ; leur somme vaut 1.
    belief: Vec<f64>,
    /// Le sens et la vitesse du prochain passage.
    way: usize,
    speed: usize,
    /// Là où le corps est le plus large, au plus loin : le torse, ou la seconde jambe. Pour chaque sens.
    heart: [(f64, f64); 2],
    /// Combien de fois encore une balle peut dire où essayer, tant qu'aucune n'est allée jusque-là.
    hints: u32,
    /// La plus lente des vitesses qui servent encore à quelque chose.
    least: usize,
}

impl Habit {
    /// Part de réussite quand la cible parcourt `path` pendant le temps qui limite celui qui passe l'épreuve.
    fn success(self, track: &Track, path: f64) -> f64 {
        let inside = |edge: &dyn Fn(f64) -> f64| track.iter().map(|(from, to)| edge(*to) - edge(*from)).sum();
        match self {
            Self::Late(spread) => {
                inside(&|place| if place <= 0.0 { 0.0 } else { logistic((place / path).ln() / spread) })
            }
            Self::Centred => {
                let middle = middle(widest(track));
                inside(&|place| logistic((place - middle) / path))
            }
            Self::Glimpses => glimpsed(track, path),
            Self::Other(width) => logistic(-path.ln() / width),
        }
    }
}

/// Chance qu'une image au moins montre la cible sous le réticule quand elle avance de `step` de l'une à l'autre.
fn glimpsed(track: &Track, step: f64) -> f64 {
    // Selon l'instant de la première image, elles tombent à `phase`, `phase + step`… : on ramène tout au premier pas.
    let mut phases: Vec<(f64, f64)> = Vec::new();
    for (from, to) in track {
        if to - from >= step {
            return 1.0;
        }
        let (from, to) = (from.rem_euclid(step), to.rem_euclid(step));
        if from <= to { phases.push((from, to)) } else { phases.extend([(from, step), (0.0, to)]) }
    }
    phases.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut covered, mut reached) = (0.0, 0.0_f64);
    for (from, to) in phases {
        covered += (to - from.max(reached)).max(0.0);
        reached = reached.max(to);
    }
    covered / step
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn middle((from, to): (f64, f64)) -> f64 {
    (from + to) / 2.0
}

/// Le plus large morceau : le torse.
fn widest(track: &Track) -> (f64, f64) {
    track.iter().copied().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))).unwrap_or_default()
}

/// Le dernier gros morceau : le torse, ou la seconde jambe.
fn last_big(track: &Track) -> (f64, f64) {
    let (from, to) = widest(track);
    track.iter().rev().copied().find(|part| part.1 - part.0 >= (to - from) / 2.0).unwrap_or_default()
}

impl Explanations {
    fn new(slowest: f32, fastest: f32, body: &[Track; 2], judged: Judged) -> Self {
        let slowest = f64::from(slowest).ln();
        let range = f64::from(fastest).ln() - slowest;
        let intervals = (range / FINEST).ceil().clamp(1.0, MOST_SPEEDS as f64) as usize;
        let step = range / (intervals * LIMITS_PER_SPEED) as f64;
        let margin = (MARGIN / step).ceil().min(MOST_MARGIN) as usize;
        let limits = intervals * LIMITS_PER_SPEED + 1 + 2 * margin;

        let habits: &[(Habit, f64)] = if judged == Judged::Shots { &SHOOTING } else { &MARKING };
        let fastest_over_limit = intervals * LIMITS_PER_SPEED + margin;
        let mut credit = Vec::new();
        let mut success = [Vec::new(), Vec::new()];
        for (accidents, usual) in ACCIDENTS {
            for (habit, weight) in habits {
                credit.push(usual * weight);
                let limit = limit_path(*habit, body, accidents);
                for (success, track) in success.iter_mut().zip(body) {
                    success.extend((0..intervals * LIMITS_PER_SPEED + limits).map(|slower| {
                        let path = limit * ((fastest_over_limit as f64 - slower as f64) * step).exp();
                        ((1.0 - accidents) * habit.success(track, path)) as f32
                    }));
                }
            }
        }
        Self { slowest, step, margin, limits, speeds: intervals + 1, credit, success }
    }

    /// Logarithme de cette vitesse, et de cette limite.
    fn speed(&self, index: usize) -> f64 {
        self.slowest + (index * LIMITS_PER_SPEED) as f64 * self.step
    }

    fn limit(&self, index: usize) -> f64 {
        self.slowest + (index as f64 - self.margin as f64) * self.step
    }

    /// La réussite attendue d'un passage dans ce sens, à cette vitesse : pour chaque explication, limite après limite.
    fn success(&self, way: usize, speed: usize) -> impl Iterator<Item = &[f32]> {
        let start = (self.speeds - 1 - speed) * LIMITS_PER_SPEED;
        let all = (self.speeds - 1) * LIMITS_PER_SPEED + self.limits;
        self.success[way].chunks_exact(all).map(move |curve| &curve[start..start + self.limits])
    }
}

/// Le chemin que fait la cible, à la vitesse limite, pendant le temps qui limite cette façon de passer l'épreuve : le dernier
/// pour lequel un passage sur deux réussit encore, en comptant les deux sens et les accidents.
fn limit_path(habit: Habit, body: &[Track; 2], accidents: f64) -> f64 {
    const STEP: f64 = 0.03;
    let success =
        |path: f64| (1.0 - accidents) * body.iter().map(|track| habit.success(track, path)).sum::<f64>() / 2.0;
    let mut path = body[0].last().map_or(1.0, |part| part.1).max(1.0) * 20.0;
    let mut beyond = success(path);
    while beyond < 0.5 && path > 1e-6 {
        let shorter = path * f64::exp(-STEP);
        let here = success(shorter);
        if here >= 0.5 {
            return shorter * (STEP * (here - 0.5) / (here - beyond)).exp();
        }
        (path, beyond) = (shorter, here);
    }
    path
}

impl LimitSearch {
    /// `body` : ce qui passe sous le réticule au premier passage, puis dans l'autre sens. Les passages alternent.
    pub fn new(slowest: f32, fastest: f32, body: &[Track; 2], judged: Judged) -> Self {
        let known = Explanations::new(slowest, fastest, body, judged);
        let evenly = |credit: &f64| std::iter::repeat_n(credit / known.limits as f64, known.limits);
        let belief = known.credit.iter().flat_map(evenly).collect();
        let heart = [0, 1].map(|way| last_big(&body[way]));
        let hints = if judged == Judged::Shots { MOST_HINTS } else { 0 };
        let mut search = Self { known, belief, way: 0, speed: 0, heart, hints, least: 0 };
        search.speed = search.most_telling();
        search
    }

    /// La vitesse du prochain passage, en m/s.
    pub fn speed(&self) -> f32 {
        self.known.speed(self.speed).exp() as f32
    }

    /// Le passage à cette vitesse a réussi, ou raté. `walked` : le chemin fait par la cible, depuis le premier contact, quand
    /// la seule balle du passage est partie.
    pub fn learn(&mut self, success: bool, walked: Option<f64>) {
        let Self { known, belief, .. } = self;
        for (belief, chances) in belief.chunks_exact_mut(known.limits).zip(known.success(self.way, self.speed)) {
            for (belief, chance) in belief.iter_mut().zip(chances) {
                *belief *= f64::from(if success { *chance } else { 1.0 - chance });
            }
        }
        let total: f64 = belief.iter().sum();
        belief.iter_mut().for_each(|belief| *belief /= total);

        // Une balle seule dit son retard, donc à quelle vitesse la même toucherait le torse. C'est là qu'il faut essayer si elle
        // est partie trop tard ; et si elle a touché le bras, qui passe avant, la vraie limite est bien plus loin. Ce n'est
        // qu'une piste : le retard n'entre pas dans la vraisemblance, car qui prévoit le passage n'en a pas.
        let (from, _) = self.heart[self.way];
        if success && walked.is_none_or(|walked| walked >= from) {
            self.hints = 0;
        }
        let speed = known.speed(self.speed);
        self.way = 1 - self.way;
        self.speed = self.most_telling();
        if let Some(walked) = walked.filter(|_| self.hints > 0) {
            self.hints -= 1;
            let lead = speed + (middle(self.heart[self.way]) / walked).ln() - self.known.slowest;
            let index = (lead / (LIMITS_PER_SPEED as f64 * self.known.step)).round();
            self.speed = index.clamp(self.least as f64, (self.known.speeds - 1) as f64) as usize;
        }
    }

    /// Le passage à cette vitesse a raté parce qu'elle était trop lente : le bot a touché la cible, puis tiré encore. Cela ne
    /// dit rien de la limite, sinon qu'il faut la chercher plus haut.
    pub fn too_slow(&mut self) {
        self.least = self.least.max(self.speed + 1).min(self.known.speeds - 1);
        self.way = 1 - self.way;
        self.speed = self.most_telling();
    }

    /// La limite la plus vraisemblable et l'intervalle qui la contient neuf fois sur dix, ramenés aux vitesses permises : une
    /// limite égale à une borne peut donc être au-delà.
    pub fn estimate(&self) -> Estimate {
        let known = &self.known;
        let weight = |limit: usize| self.belief.iter().skip(limit).step_by(known.limits).sum::<f64>();
        let weights: Vec<f64> = (0..known.limits).map(weight).collect();
        let speed = |part: f64| {
            let mut below = 0.0;
            let index = weights.iter().position(|weight| {
                below += weight;
                below >= part
            });
            // Entre deux limites possibles, à proportion.
            let index = index.unwrap_or(known.limits - 1);
            let place = index as f64 + 0.5 - (below - part) / weights[index].max(f64::MIN_POSITIVE);
            let limit = known.limit(0) + place * known.step;
            limit.clamp(known.speed(0), known.speed(known.speeds - 1)).exp() as f32
        };
        Estimate { value: speed(0.5), low: speed(0.05), high: speed(0.95) }
    }

    /// La vitesse après laquelle on s'attend à connaître la limite au plus près : celle dont la réponse, oui ou non, déplacera
    /// le plus ce qu'on en croit (la variance attendue après le passage est alors la plus petite).
    fn most_telling(&self) -> usize {
        let Self { known, belief, .. } = self;
        let limits: Vec<f64> = (0..known.limits).map(|index| known.limit(index)).collect();
        let explained = || belief.chunks_exact(known.limits);
        let mean: f64 =
            explained().flat_map(|beliefs| beliefs.iter().zip(&limits)).map(|(belief, limit)| belief * limit).sum();
        // Ce que pèse chaque limite, si le passage réussit.
        let mut weights = vec![0.0; known.limits];
        let mut gain = |speed: usize| {
            weights.fill(0.0);
            for (beliefs, chances) in explained().zip(known.success(self.way, speed)) {
                for ((weight, belief), success) in weights.iter_mut().zip(beliefs).zip(chances) {
                    *weight += belief * f64::from(*success);
                }
            }
            let chance: f64 = weights.iter().sum();
            let moment: f64 = weights.iter().zip(&limits).map(|(weight, limit)| weight * (limit - mean)).sum();
            moment * moment / (chance * (1.0 - chance)).max(1e-12)
        };
        let best = (self.least..known.speeds).map(|speed| (speed, gain(speed))).max_by(|a, b| a.1.total_cmp(&b.1));
        best.map_or(self.least, |(speed, _)| speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chance::Chance;

    /// Trois vrais corps, vus à dix mètres : la poitrine de Jett, le bassin d'Omen (trois fois plus de vide), les pieds de
    /// Jett (deux jambes, et rien entre elles).
    const CHEST: [(f64, f64); 3] = [(0.0, 0.093), (0.123, 0.435), (0.465, 0.558)];
    const PELVIS: [(f64, f64); 3] = [(0.0, 0.070), (0.277, 0.618), (0.822, 0.892)];
    const FEET: [(f64, f64); 2] = [(0.0, 0.100), (0.423, 0.522)];

    /// Quelqu'un dont on connaît la vraie réussite. Les temps sont en secondes.
    #[derive(Debug, Clone, Copy)]
    enum Way {
        /// Tire avec ce retard, à 12 % près.
        Late(f64),
        /// Prévoit le milieu du torse, à cette erreur près.
        Foresees(f64),
        /// Signale, avec une image toutes les tant de secondes.
        Glimpses(f64),
    }

    #[derive(Debug, Clone, Copy)]
    struct Subject {
        way: Way,
        accidents: f64,
    }

    fn both_ways(track: &[(f64, f64)]) -> [Track; 2] {
        let end = track[track.len() - 1].1;
        [track.to_vec(), track.iter().rev().map(|(from, to)| (end - to, end - from)).collect()]
    }

    fn on(track: &Track, walked: f64) -> bool {
        track.iter().any(|(from, to)| (*from..=*to).contains(&walked))
    }

    impl Way {
        /// Un passage sans accident, `luck` entre 0 et 1 : réussi ou non, et le chemin fait par la cible quand la balle part.
        fn pass(self, track: &Track, speed: f64, luck: f64) -> (bool, Option<f64>) {
            match self {
                Self::Late(delay) => {
                    let walked = speed * delay * (0.88 + 0.24 * luck);
                    (on(track, walked), Some(walked))
                }
                Self::Foresees(error) => {
                    // Un écart de la loi normale, à un pour cent près.
                    let away = 4.91 * (luck.powf(0.14) - (1.0 - luck).powf(0.14));
                    let walked = middle(widest(track)) + speed * error * away;
                    (on(track, walked), Some(walked).filter(|walked| *walked > 0.0))
                }
                Self::Glimpses(period) => {
                    let (step, end) = (period * speed, track[track.len() - 1].1);
                    let images = (0..=(end / step) as u32).map(|image| (luck + f64::from(image)) * step);
                    (images.clone().any(|walked| on(track, walked)), None)
                }
            }
        }
    }

    impl Subject {
        /// La vitesse la plus rapide où un passage sur deux réussit encore, dans un sens ou dans l'autre.
        fn limit(&self, body: &[Track; 2]) -> f64 {
            let share = |speed: f64| {
                let lucks = (0..400).map(|part| (f64::from(part) + 0.5) / 400.0);
                let succeeded =
                    lucks.zip(body.iter().cycle()).filter(|(luck, track)| self.way.pass(track, speed, *luck).0);
                (1.0 - self.accidents) * succeeded.count() as f64 / 400.0
            };
            let mut speeds = (0..420).rev().map(|step| 0.3 * 1.02_f64.powi(step));
            speeds.find(|speed| share(*speed) >= 0.5).unwrap_or(0.0)
        }

        fn search(&self, body: &[Track; 2], passes: usize, chance: &mut Chance) -> Estimate {
            let judged = if matches!(self.way, Way::Glimpses(_)) { Judged::Marks } else { Judged::Shots };
            let mut search = LimitSearch::new(0.5, 1000.0, body, judged);
            for track in body.iter().cycle().take(passes) {
                let absent = chance.between(0.0, 1.0) < self.accidents;
                let luck = chance.between(0.0, 1.0);
                let seen = self.way.pass(track, f64::from(search.speed()), luck);
                let (success, walked) = if absent { (false, None) } else { seen };
                search.learn(success, walked);
            }
            search.estimate()
        }
    }

    /// Combien de fois l'intervalle contient la vraie limite, et la valeur rapportée à elle, de la plus basse à la plus haute.
    fn judge(track: &[(f64, f64)], passes: usize, runs: usize, way: impl Fn(&mut Chance) -> Way) -> (f64, Vec<f64>) {
        let body = both_ways(track);
        let mut chance = Chance::new(1);
        let (mut inside, mut ratios) = (0, Vec::new());
        while ratios.len() < runs {
            let subject = Subject { way: way(&mut chance), accidents: chance.between(0.0, 0.1) };
            let limit = subject.limit(&body);
            if (1.0..900.0).contains(&limit) {
                let estimate = subject.search(&body, passes, &mut chance);
                inside += usize::from((estimate.low..=estimate.high).contains(&(limit as f32)));
                ratios.push(f64::from(estimate.value) / limit);
            }
        }
        ratios.sort_by(f64::total_cmp);
        (inside as f64 / runs as f64, ratios)
    }

    fn spread(chance: &mut Chance, low: f64, high: f64) -> f64 {
        chance.between(low.ln(), high.ln()).exp()
    }

    /// Sur toute l'étendue de l'épreuve, de 1 à 900 m/s, pour toutes les façons de la passer, et avec jusqu'à un passage raté
    /// sur dix : l'intervalle annoncé à 90 % contient la vraie limite, et la valeur en est proche.
    #[test]
    fn the_estimate_is_accurate_and_its_interval_honest() {
        for (passes, runs) in [(24, 40), (10, 60)] {
            let late = judge(&CHEST, passes, runs, |chance| Way::Late(spread(chance, 0.000_6, 0.5)));
            let foresees = judge(&CHEST, passes, runs, |chance| Way::Foresees(spread(chance, 0.000_2, 0.15)));
            let glimpses = judge(&CHEST, passes, runs, |chance| Way::Glimpses(spread(chance, 0.001, 0.5)));
            for (name, (inside, ratios)) in [("en retard", late), ("prévoit", foresees), ("signale", glimpses)] {
                let (low, middle, high) = (ratios[runs / 10], ratios[runs / 2], ratios[runs * 9 / 10]);
                let told = format!("{name}, {passes} passages : {inside} dedans, valeur/vraie {low} {middle} {high}");
                assert!(inside >= 0.8, "{told}");
                // En dix passages, on ne sait qu'à un facteur deux près, et la valeur penche un peu vers le haut.
                let (usual, tail) = if passes == 24 { (0.9..1.12, 0.65..1.7) } else { (0.85..1.25, 0.5..2.4) };
                assert!(usual.contains(&middle) && tail.contains(&low) && tail.contains(&high), "{told}");
            }
        }
    }

    /// Un tireur en retard touche aussi le bras, ou la première jambe, à des vitesses cinq fois plus lentes. Une recherche qui
    /// ne connaîtrait pas le corps s'y arrêterait une fois sur douze au bassin, et trois fois sur quatre aux pieds.
    #[test]
    fn a_gap_in_the_body_does_not_trap_the_search() {
        for (name, track, most) in [("bassin", &PELVIS[..], 0.02), ("pieds", &FEET[..], 0.15)] {
            let (inside, ratios) = judge(track, 24, 60, |chance| Way::Late(spread(chance, 0.001, 0.1)));
            let trapped = ratios.iter().filter(|ratio| **ratio < 0.5).count() as f64 / 60.0;
            assert!(trapped <= most && inside > 0.8, "{name} : {trapped} piégées, {inside} dedans");
        }
    }

    /// Un raté par malchance ne doit pas gâcher la mesure, où qu'il tombe.
    #[test]
    fn one_unlucky_pass_does_not_spoil_the_search() {
        for unlucky in 0..12 {
            let mut search = LimitSearch::new(0.5, 1000.0, &both_ways(&CHEST), Judged::Shots);
            for pass in 0..24 {
                let success = search.speed() < 40.0 && pass != unlucky;
                search.learn(success, None);
            }
            let estimate = search.estimate();
            assert!((33.0..46.0).contains(&estimate.value), "raté au passage {unlucky} : {estimate:?}");
        }
    }

    #[test]
    fn a_limit_out_of_reach_is_given_as_the_bound() {
        for (always, bound) in [(true, 1000.0), (false, 0.5)] {
            let mut search = LimitSearch::new(0.5, 1000.0, &both_ways(&CHEST), Judged::Shots);
            for _ in 0..12 {
                search.learn(always, None);
            }
            assert!((search.estimate().value / bound - 1.0).abs() < 1e-5, "{always} : {:?}", search.estimate());
        }
    }

    /// Un bot qui réagit en 300 ms : sa première balle part bien après la cible, et dit où il faut essayer.
    #[test]
    fn a_bullet_that_leaves_too_late_tells_where_to_try() {
        let mut search = LimitSearch::new(0.5, 1000.0, &both_ways(&CHEST), Judged::Shots);
        search.learn(false, Some(0.3 * f64::from(search.speed())));
        let walked = 0.3 * search.speed();
        assert!((0.123..0.435).contains(&walked), "elle partirait après {walked} m : dans le torse");
    }

    /// Qui tire encore tant que la cible est là rate tous les passages lents. Il en rate aussi de trop rapides : la limite est
    /// au bout de la bande où il réussit, et non sous elle.
    #[test]
    fn passes_that_were_too_slow_send_the_search_higher() {
        let mut search = LimitSearch::new(0.5, 1000.0, &both_ways(&CHEST), Judged::Shots);
        for _ in 0..24 {
            let speed = search.speed();
            if speed < 5.0 { search.too_slow() } else { search.learn(speed < 9.0, Some(0.06 * f64::from(speed))) }
        }
        let estimate = search.estimate();
        assert!((7.5..10.5).contains(&estimate.value), "{estimate:?}");
        assert!(search.speed() >= 5.0);
    }

    /// Des vitesses presque égales ne demandent pas une table immense.
    #[test]
    fn a_tiny_range_of_speeds_stays_small() {
        let mut search = LimitSearch::new(5.0, 5.0001, &both_ways(&CHEST), Judged::Shots);
        search.learn(true, None);
        assert!(search.belief.len() < 20_000 && (search.estimate().value - 5.0).abs() < 1e-3);
    }

    /// Un corps que le réticule ne touche jamais n'arrête pas le calcul.
    #[test]
    fn nothing_under_the_reticle_is_no_trouble() {
        for judged in [Judged::Shots, Judged::Marks] {
            let mut search = LimitSearch::new(0.5, 1000.0, &[Track::new(), Track::new()], judged);
            for _ in 0..10 {
                search.learn(false, None);
            }
            let Estimate { value, low, high } = search.estimate();
            assert!(0.5 <= low && low <= value && value <= high && high <= 1000.0);
        }
    }
}
