//! Ce qu'une partie enregistrée dit de la façon de jouer : une personne, ou un programme ?
//!
//! Deux jugements indépendants, multipliés l'un par l'autre quand on a les deux :
//!
//! * **Les réactions**, sans rien à quoi se comparer. Dans l'arène, une cible apparaît quand on ne s'y attend pas, et le jeu
//!   sait depuis quand un point en est visible. Personne n'appuie moins de 100 ms après (le temps de réaction visuel
//!   simple est de 213 à 231 ms en moyenne chez l'adulte), et rarement moins de 150 ms après.
//! * **La ressemblance** à des parties jouées par des personnes. Les appuis sont pris par groupes de quinze ; chaque groupe
//!   donne onze mesures, chacune comparée à la médiane et à la dispersion des mêmes mesures dans ces parties.

use std::collections::BTreeMap;

use super::{
    BehaviorReport, Conditions, DOUBTFUL_MS, IMPOSSIBLE_MS, Measure, MeasureId, MeasureReference, Moment, Reactions,
    Recording, Reference, SessionSummary,
};
use crate::settings::Stage;

/// Appuis par groupe.
const GROUP: usize = 15;
/// Il en faut autant pour une dispersion ou une médiane qui veuille dire quelque chose.
const FEWEST_PRESSES: usize = 4;
/// Réactions qu'il faut pour en juger.
const FEWEST_REACTIONS: usize = 5;
/// Groupes qu'il faut pour qu'une mesure serve de référence.
const FEWEST_GROUPS: usize = 3;

/// Deux appuis plus espacés (secondes) ne se suivent pas.
const FOLLOWING: f64 = 2.0;
/// Une cible perdue de vue moins longtemps n'est pas une nouvelle apparition : le joueur la suivait déjà.
const LOST: f64 = 0.5;
/// Des appuis plus rapprochés font une rafale : le premier l'a décidée, pas ce qui apparaît en route.
const BURST: f64 = 0.5;

/// La vue est mesurée autour de l'appui, et un peu plus tôt (secondes par rapport à lui).
const AT_PRESS: (f64, f64) = (-0.02, 0.02);
const EARLIER: (f64, f64) = (-0.15, -0.05);
/// En dessous de cette vitesse (°/s), la main ne visait pas : elle n'a rien à ralentir.
const MOVING: f64 = 5.0;

/// Un écart à la référence compte au plus autant de dispersions.
const FARTHEST: f64 = 5.0;

type Measures = BTreeMap<MeasureId, f64>;

/// L'analyse d'une partie. `reference` vide : seules les réactions sont jugées.
pub fn report(id: &str, started_at: u64, recording: &Recording, reference: &Reference) -> BehaviorReport {
    let play = Play::of(recording);
    let groups = play.groups();
    let reactions = play.reactions(&recording.conditions);

    // Les valeurs montrées : la médiane des groupes, ou à défaut celles de tous les appuis ensemble.
    let whole = if groups.is_empty() { vec![measure(&play.presses)] } else { groups.clone() };
    let measures = MeasureId::ALL.map(|id| {
        let value = median(whole.iter().filter_map(|group| group.get(&id).copied()));
        let reference = reference.measures.get(&id).copied();
        let deviation = value.zip(reference).filter(|_| !groups.is_empty()).map(|(value, by)| deviation(value, by));
        Measure {
            id,
            value: value.map(|value| value as f32),
            reference,
            deviation: deviation.map(|value| value as f32),
        }
    });

    // La moyenne et non la médiane : un programme qui n'aide qu'un tiers du temps doit se voir.
    let likeness = mean(groups.iter().filter_map(|group| likeness(group, reference)));
    let parts: Vec<f64> = [reactions.score.map(f64::from), likeness].into_iter().flatten().collect();
    let score = (!parts.is_empty()).then(|| parts.iter().map(|part| part / 100.0).product::<f64>() * 100.0);

    let conditions = &recording.conditions;
    BehaviorReport {
        session: SessionSummary {
            id: id.to_owned(),
            started_at,
            seconds: play.seconds as f32,
            stage: conditions.stage,
            weapon: conditions.weapon.clone(),
            bot: conditions.bot.clone(),
            shots: play.shots,
            hits: play.hits.len() as u32,
            score: score.map(|score| score as f32),
            in_reference: reference.sessions.iter().any(|session| session == id),
            ongoing: false,
        },
        reactions,
        measures: measures.to_vec(),
        likeness: likeness.map(|likeness| likeness as f32),
    }
}

impl Reference {
    /// Ce que donnent ces parties, qu'on sait jouées par des personnes.
    pub fn from_sessions(sessions: impl IntoIterator<Item = (String, Recording)>) -> Self {
        let mut names = Vec::new();
        let mut groups = Vec::new();
        for (id, recording) in sessions {
            names.push(id);
            groups.extend(Play::of(&recording).groups());
        }
        let measures = MeasureId::ALL.iter().filter_map(|id| {
            let values: Vec<f64> = groups.iter().filter_map(|group| group.get(id).copied()).collect();
            let middle = median(values.iter().copied()).filter(|_| values.len() >= FEWEST_GROUPS)?;
            // L'écart absolu médian, ramené à l'échelle d'un écart type. Un plancher évite qu'une mesure presque
            // constante dans la référence ne condamne un écart minuscule.
            let spread = median(values.iter().map(|value| (value - middle).abs()))? * 1.4826;
            let spread = spread.max(0.05 * middle.abs()).max(1e-3);
            Some((*id, MeasureReference { median: middle as f32, spread: spread as f32 }))
        });
        Self { sessions: names, windows: groups.len() as u32, measures: measures.collect() }
    }
}

/// De 0 à 100 : 100 tant que les écarts sont ceux d'une personne de la référence (leur carré vaut 1 en moyenne).
fn likeness(group: &Measures, reference: &Reference) -> Option<f64> {
    let squares = group.iter().filter_map(|(id, value)| {
        let deviation = deviation(*value, *reference.measures.get(id)?);
        Some(deviation.clamp(-FARTHEST, FARTHEST).powi(2))
    });
    mean(squares).map(|distance| 100.0 * (-(distance - 1.0).max(0.0) / 2.0).exp())
}

fn deviation(value: f64, reference: MeasureReference) -> f64 {
    (value - f64::from(reference.median)) / f64::from(reference.spread)
}

// ---------------------------------------------------------------------------------------------- la partie remise en ordre

/// Une partie, remise en ordre pour être mesurée. Rien n'y enjambe une pause.
#[derive(Debug, Default)]
struct Play {
    seconds: f64,
    presses: Vec<Press>,
    shots: u32,
    /// Les balles qui ont touché : leur instant et la cible.
    hits: Vec<(f64, u32)>,
    appearances: Vec<Appearance>,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    at: f64,
    /// Durée de l'appui, en secondes.
    held: f64,
    /// Où était le réticule sur la cible, en demi-largeurs. Rien : il n'était sur aucune.
    place: Option<f32>,
    /// Depuis quand le réticule était sur elle, si on l'a vu arriver ; et la durée de ce passage, si on l'a vu finir.
    on_target_for: Option<f64>,
    crossing: Option<f64>,
    slow_down: Option<f64>,
    /// Temps écoulé depuis l'appui précédent, dans la même période de jeu.
    gap: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
struct Appearance {
    target: u32,
    from: f64,
    to: f64,
}

/// Le réticule sur une cible, d'un instant à un autre.
#[derive(Debug, Clone, Copy)]
struct Passage {
    from: f64,
    to: f64,
    /// On ne l'a pas vu commencer, ou finir : la partie s'est arrêtée.
    cut_start: bool,
    cut_end: bool,
}

/// Une période sans pause.
#[derive(Debug, Default)]
struct Stretch {
    from: f64,
    /// Instant, orientation, et chemin parcouru par la vue depuis le début, en degrés.
    looks: Vec<(f64, [f32; 2], f64)>,
    passages: Vec<Passage>,
    /// Appui, relâchement, place sur la cible.
    presses: Vec<(f64, f64, Option<f32>)>,
    appearances: Vec<Appearance>,
    /// Les cibles en vue, depuis quand, et si on les a vues apparaître.
    in_view: BTreeMap<u32, (f64, bool)>,
}

impl Play {
    fn of(recording: &Recording) -> Self {
        let mut play = Self::default();
        let mut stretch: Option<Stretch> = None;
        let mut down = [None; 2];
        let end = recording.events.last().map_or(0.0, |(at, _)| *at);
        for (at, moment) in recording.events.iter().copied().chain([(end, Moment::Paused)]) {
            if moment == Moment::Playing {
                stretch = Some(Stretch { from: at, ..Stretch::default() });
                down = [None; 2];
            }
            let Some(now) = &mut stretch else { continue };
            match moment {
                Moment::Playing => {}
                Moment::Paused => {
                    if let Some(stretch) = stretch.take() {
                        play.add(stretch, at);
                    }
                }
                Moment::Look { yaw, pitch, .. } => now.look(at, [yaw, pitch]),
                Moment::Press { by, place } => down[by as usize] = Some((at, place)),
                Moment::Release { by } => {
                    now.presses.extend(down[by as usize].take().map(|(since, place)| (since, at, place)));
                }
                Moment::Under(target) => now.under(at, target.is_some()),
                Moment::Appears(target) => {
                    now.in_view.insert(target, (at, at > now.from));
                }
                Moment::Vanishes(target) => now.vanish(at, target),
                Moment::Shot { hit, .. } => {
                    play.shots += 1;
                    play.hits.extend(hit.map(|(target, _)| (at, target)));
                }
            }
        }
        play
    }

    fn add(&mut self, mut stretch: Stretch, end: f64) {
        self.seconds += end - stretch.from;
        if let Some(passage) = stretch.passages.last_mut().filter(|passage| passage.to == f64::INFINITY) {
            (passage.to, passage.cut_end) = (end, true);
        }
        for target in stretch.in_view.keys().copied().collect::<Vec<_>>() {
            stretch.vanish(end, target);
        }
        self.appearances.append(&mut stretch.appearances);

        // Deux boutons (celui du joueur, celui du programme) : les appuis se rangent par instant.
        stretch.presses.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut before = None;
        for (at, until, place) in stretch.presses.iter().copied() {
            let on =
                place.and_then(|_| stretch.passages.iter().find(|passage| (passage.from..=passage.to).contains(&at)));
            self.presses.push(Press {
                at,
                held: until - at,
                place,
                on_target_for: on.filter(|on| !on.cut_start).map(|on| at - on.from),
                crossing: on.filter(|on| !on.cut_start && !on.cut_end).map(|on| on.to - on.from),
                slow_down: stretch.slow_down(at),
                gap: before.map(|before| at - before),
            });
            before = Some(at);
        }
    }

    fn groups(&self) -> Vec<Measures> {
        self.presses.as_chunks::<GROUP>().0.iter().map(|group| measure(group)).collect()
    }

    /// Les délais entre l'apparition d'une cible et l'appui qui l'a touchée. Seulement dans l'arène : au stand, une cible
    /// se relève toujours au même endroit et après le même temps, et on peut l'attendre.
    fn reactions(&self, conditions: &Conditions) -> Reactions {
        let mut reactions = Reactions::default();
        if conditions.stage != Stage::Arena {
            return reactions;
        }
        for appearance in &self.appearances {
            reactions.appearances += 1;
            let hit = self
                .hits
                .iter()
                .find(|(at, target)| *target == appearance.target && (appearance.from..=appearance.to).contains(at));
            let Some((hit_at, _)) = hit else { continue };
            reactions.hit += 1;
            let Some(last) = self.presses.partition_point(|press| press.at <= *hit_at).checked_sub(1) else { continue };
            // On remonte au début de la rafale : c'est lui qui a été décidé.
            let mut first = last;
            while first > 0 && self.presses[first].gap.is_some_and(|gap| gap < BURST) {
                first -= 1;
            }
            if self.presses[first].at < appearance.from {
                reactions.prefired += 1;
            } else {
                reactions.delays_ms.push(((self.presses[last].at - appearance.from) * 1e3) as f32);
            }
        }
        let count = reactions.delays_ms.len();
        let share = |of: &dyn Fn(f32) -> bool| {
            reactions.delays_ms.iter().filter(|delay| of(**delay)).count() as f32 / count.max(1) as f32
        };
        let (impossible, doubtful) =
            (share(&|delay| delay < IMPOSSIBLE_MS), share(&|delay| (IMPOSSIBLE_MS..DOUBTFUL_MS).contains(&delay)));
        reactions.impossible = impossible;
        reactions.doubtful = doubtful;
        reactions.score = (count >= FEWEST_REACTIONS).then_some(100.0 * (1.0 - impossible - doubtful / 2.0));
        reactions
    }
}

impl Stretch {
    fn look(&mut self, at: f64, view: [f32; 2]) {
        let path = self.looks.last().map_or(0.0, |(_, before, path)| {
            let [across, up] = [0, 1].map(|axis| f64::from(view[axis] - before[axis]));
            let across = across - 360.0 * (across / 360.0).round();
            path + across.hypot(up)
        });
        self.looks.push((at, view, path));
    }

    fn under(&mut self, at: f64, on_target: bool) {
        if let Some(passage) = self.passages.last_mut().filter(|passage| passage.to == f64::INFINITY) {
            passage.to = at;
        }
        if on_target {
            let cut_start = at <= self.from;
            self.passages.push(Passage { from: at, to: f64::INFINITY, cut_start, cut_end: false });
        }
    }

    /// Une cible cesse d'être en vue. Celles qui l'étaient déjà quand la partie a repris n'ont surpris personne.
    fn vanish(&mut self, at: f64, target: u32) {
        let Some((from, seen_appearing)) = self.in_view.remove(&target) else { return };
        let before = self.appearances.iter_mut().rev().find(|before| before.target == target);
        match before {
            Some(before) if from - before.to < LOST => before.to = at,
            _ if seen_appearing => self.appearances.push(Appearance { target, from, to: at }),
            _ => {}
        }
    }

    /// Vitesse de la vue à l'appui, rapportée à celle d'un instant plus tôt.
    fn slow_down(&self, press: f64) -> Option<f64> {
        let earlier = self.speed(press + EARLIER.0, press + EARLIER.1)?;
        let at_press = self.speed(press + AT_PRESS.0, press + AT_PRESS.1)?;
        (earlier > MOVING).then_some(at_press / earlier)
    }

    /// Vitesse moyenne de la vue entre deux instants, en °/s.
    fn speed(&self, from: f64, to: f64) -> Option<f64> {
        Some((self.path_at(to)? - self.path_at(from)?) / (to - from))
    }

    fn path_at(&self, at: f64) -> Option<f64> {
        let next = self.looks.partition_point(|(look_at, ..)| *look_at < at);
        let (after_at, _, after) = self.looks.get(next)?;
        let (before_at, _, before) = self.looks.get(next.checked_sub(1)?)?;
        Some(before + (after - before) * (at - before_at) / (after_at - before_at))
    }
}

// ---------------------------------------------------------------------------------------------- les mesures

/// Les mesures d'un groupe d'appuis ; celles qu'il ne permet pas de faire manquent.
fn measure(presses: &[Press]) -> Measures {
    if presses.len() < FEWEST_PRESSES {
        return Measures::new();
    }
    let sorted = |of: &dyn Fn(&Press) -> Option<f64>| {
        let mut values: Vec<f64> = presses.iter().filter_map(of).collect();
        values.sort_by(f64::total_cmp);
        (values.len() >= FEWEST_PRESSES).then_some(values)
    };
    let mut measures = Measures::new();
    if let Some(held) = sorted(&|press| Some(press.held * 1e3)) {
        measures.insert(MeasureId::PressDuration, quantile(&held, 0.5));
        measures.insert(MeasureId::PressDurationSpread, relative_spread(&held));
    }
    if let Some(gaps) = sorted(&|press| press.gap.filter(|gap| *gap < FOLLOWING).map(|gap| gap * 1e3)) {
        measures.insert(MeasureId::PressGap, quantile(&gaps, 0.5));
        measures.insert(MeasureId::PressGapSpread, relative_spread(&gaps));
    }
    if let Some(times) = sorted(&|press| press.on_target_for.map(|time| time * 1e3)) {
        measures.insert(MeasureId::TimeOnTarget, quantile(&times, 0.5));
        measures.insert(MeasureId::TimeOnTargetLow, quantile(&times, 0.1));
        measures.insert(MeasureId::TimeOnTargetSpread, spread(&times));
    }
    let on_target = presses.iter().filter(|press| press.place.is_some()).count();
    measures.insert(MeasureId::PressesOnTarget, on_target as f64 / presses.len() as f64);
    if let Some(places) = sorted(&|press| press.place.map(f64::from)) {
        measures.insert(MeasureId::PositionSpread, spread(&places));
    }
    if let Some(crossings) = sorted(&|press| press.crossing.map(|crossing| crossing * 1e3)) {
        measures.insert(MeasureId::CrossingDuration, quantile(&crossings, 0.5));
    }
    if let Some(ratios) = sorted(&|press| press.slow_down) {
        measures.insert(MeasureId::SlowDown, quantile(&ratios, 0.5));
    }
    measures
}

/// La valeur sous laquelle se trouve cette part des valeurs, déjà rangées, en interpolant entre deux voisines.
fn quantile(sorted: &[f64], part: f64) -> f64 {
    let place = part * (sorted.len() - 1) as f64;
    let (low, high) = (sorted[place as usize], sorted[place.ceil() as usize]);
    low + (high - low) * place.fract()
}

/// L'écart interquartile.
fn spread(sorted: &[f64]) -> f64 {
    quantile(sorted, 0.75) - quantile(sorted, 0.25)
}

fn relative_spread(sorted: &[f64]) -> f64 {
    spread(sorted) / quantile(sorted, 0.5).max(1e-6)
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    (!values.is_empty()).then(|| quantile(&values, 0.5))
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chance::Chance;
    use crate::hit::Zone;
    use crate::sim::Shooter;

    fn recording(stage: Stage, mut events: Vec<(f64, Moment)>) -> Recording {
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let conditions =
            Conditions { stage, weapon: "classic".into(), automatic: false, bot: None, degrees_per_count: 0.07 };
        Recording { conditions, events }
    }

    fn click(at: f64, held: f64, place: Option<f32>) -> [(f64, Moment); 2] {
        let by = Shooter::Player;
        [(at, Moment::Press { by, place }), (at + held, Moment::Release { by })]
    }

    /// Une cible passe `count` fois devant un réticule immobile, 200 ms à chaque fois. Un appui par passage, `wait` après
    /// l'arrivée du réticule sur elle, tenu `held` (secondes).
    fn passes(count: usize, chance: &mut Chance, wait: (f64, f64), held: (f64, f64)) -> Recording {
        let mut events = vec![(0.0, Moment::Playing)];
        let mut arrival = 1.0;
        for _ in 0..count {
            events.extend([(arrival, Moment::Under(Some(0))), (arrival + 0.2, Moment::Under(None))]);
            let wait = chance.normal(wait.0, wait.1).clamp(0.0, 0.199);
            let press = arrival + wait;
            events.extend(click(press, chance.normal(held.0, held.1).max(0.001), Some((wait * 10.0 - 1.0) as f32)));
            arrival += 1.0 + chance.between(0.2, 0.6);
        }
        recording(Stage::Range, events)
    }

    fn person(count: usize, seed: u64) -> Recording {
        passes(count, &mut Chance::new(seed), (0.110, 0.030), (0.095, 0.022))
    }

    fn program(count: usize) -> Recording {
        passes(count, &mut Chance::new(9), (0.004, 0.0015), (0.060, 0.0))
    }

    fn reference() -> Reference {
        Reference::from_sessions([("a".to_owned(), person(120, 1)), ("b".to_owned(), person(120, 2))])
    }

    fn value(report: &BehaviorReport, id: MeasureId) -> Option<f32> {
        report.measures.iter().find(|measure| measure.id == id)?.value
    }

    #[test]
    fn the_measures_find_back_how_it_was_played() {
        let report = report("x", 0, &person(300, 3), &Reference::default());
        let measured = |id| value(&report, id).unwrap();
        assert!((measured(MeasureId::PressDuration) - 95.0).abs() < 5.0);
        assert!((measured(MeasureId::TimeOnTarget) - 110.0).abs() < 6.0);
        assert!((measured(MeasureId::CrossingDuration) - 200.0).abs() < 0.1);
        assert_eq!(measured(MeasureId::PressesOnTarget), 1.0);
        // L'écart interquartile d'une loi normale vaut 1,35 écart type.
        assert!((measured(MeasureId::TimeOnTargetSpread) - 1.35 * 30.0).abs() < 8.0);
        assert_eq!(value(&report, MeasureId::SlowDown), None, "la vue n'a pas bougé");
        assert_eq!(report.likeness, None, "sans référence, on ne compare pas");
    }

    #[test]
    fn a_person_is_like_the_reference_and_a_program_is_not() {
        let reference = reference();
        assert_eq!((reference.windows, reference.sessions.len()), (16, 2));
        let person = report("c", 0, &person(60, 4), &reference);
        let program = report("d", 0, &program(60), &reference);
        assert!(person.likeness.unwrap() > 60.0, "{person:?}");
        assert!(program.likeness.unwrap() < 5.0, "{program:?}");
        let odd = program
            .measures
            .iter()
            .max_by(|a, b| a.deviation.unwrap_or(0.0).abs().total_cmp(&b.deviation.unwrap_or(0.0).abs()));
        let odd = odd.unwrap().id;
        assert!(
            [MeasureId::TimeOnTarget, MeasureId::TimeOnTargetLow, MeasureId::PressDurationSpread].contains(&odd),
            "{odd:?}"
        );
    }

    /// Une aide qui ne sert qu'un tiers du temps se voit : la médiane des groupes la manquerait.
    #[test]
    fn a_program_used_now_and_then_shows() {
        let mut mixed = person(120, 5);
        let end = mixed.events.last().unwrap().0 + 1.0;
        let helped = program(60).events.into_iter().filter(|(_, moment)| *moment != Moment::Playing);
        mixed.events.extend(helped.map(|(at, moment)| (end + at, moment)));
        let likeness = report("e", 0, &mixed, &reference()).likeness.unwrap();
        assert!((40.0..75.0).contains(&likeness), "{likeness}");
    }

    #[test]
    fn too_few_presses_give_no_likeness_rather_than_an_invented_one() {
        let report = report("f", 0, &person(14, 6), &reference());
        assert_eq!(report.likeness, None);
        assert_eq!(report.session.score, None);
        assert!(value(&report, MeasureId::PressDuration).is_some(), "les mesures se montrent quand même");
    }

    /// `count` apparitions d'une seconde dans l'arène, chacune touchée par un appui `delay` après.
    fn appearances(count: usize, delay: f64) -> Vec<(f64, Moment)> {
        let mut events = vec![(0.0, Moment::Playing)];
        for number in 0..count {
            let start = 2.0 + 3.0 * number as f64;
            events.extend([(start, Moment::Appears(0)), (start + 1.0, Moment::Vanishes(0))]);
            events.extend(click(start + delay, 0.05, Some(0.0)));
            events.push((start + delay, Moment::Shot { by: Shooter::Player, hit: Some((0, Zone::Body)) }));
        }
        events
    }

    fn reactions(stage: Stage, events: Vec<(f64, Moment)>) -> Reactions {
        report("x", 0, &recording(stage, events), &Reference::default()).reactions
    }

    #[test]
    fn nobody_reacts_in_fifty_milliseconds() {
        for (delay, score) in [(0.05, 0.0), (0.12, 50.0), (0.25, 100.0)] {
            let reactions = reactions(Stage::Arena, appearances(8, delay));
            assert_eq!((reactions.appearances, reactions.hit, reactions.prefired), (8, 8, 0));
            assert!(reactions.delays_ms.iter().all(|measured| (measured - delay as f32 * 1e3).abs() < 0.1));
            assert_eq!(reactions.score, Some(score), "à {delay} s");
        }
        assert_eq!(reactions(Stage::Arena, appearances(4, 0.25)).score, None, "trop peu pour juger");
    }

    /// Au stand, une cible se relève toujours au même endroit, trois secondes après sa chute : l'attendre n'est pas tricher.
    #[test]
    fn a_target_that_stands_up_again_surprises_nobody() {
        let reactions = reactions(Stage::Range, appearances(8, 0.02));
        assert_eq!((reactions.appearances, reactions.score), (0, None));
    }

    /// Qui clique sans arrêt touchera parfois une cible 20 ms après qu'elle est apparue : par chance, pas en réagissant.
    #[test]
    fn a_burst_begun_before_the_target_appeared_is_not_a_reaction() {
        let mut events = appearances(6, 0.02);
        for number in 0..6 {
            let start = 2.0 + 3.0 * f64::from(number);
            events.extend((1..5).flat_map(|back| click(start + 0.02 - 0.2 * f64::from(back), 0.05, None)));
        }
        let reactions = reactions(Stage::Arena, events);
        assert_eq!((reactions.hit, reactions.prefired, reactions.delays_ms.len()), (6, 6, 0));
    }

    /// Une cible qui passe derrière un poteau n'apparaît pas une seconde fois.
    #[test]
    fn a_target_lost_for_an_instant_has_not_appeared_again() {
        let mut events = appearances(6, 0.4);
        for number in 0..6 {
            let start = 2.0 + 3.0 * f64::from(number);
            events.extend([(start + 0.3, Moment::Vanishes(0)), (start + 0.35, Moment::Appears(0))]);
        }
        let reactions = reactions(Stage::Arena, events);
        assert_eq!(reactions.appearances, 6);
        assert!(reactions.delays_ms.iter().all(|delay| (delay - 400.0).abs() < 0.1), "{reactions:?}");
    }

    /// Le réticule reste sur une cible pendant que le joueur est dans l'interface : ce temps-là ne compte pas.
    #[test]
    fn nothing_is_measured_across_a_pause() {
        let mut events = vec![(0.0, Moment::Playing), (0.5, Moment::Under(Some(0))), (1.0, Moment::Paused)];
        events.extend([(61.0, Moment::Playing), (61.0, Moment::Under(Some(0))), (61.0, Moment::Appears(0))]);
        for number in 0..5 {
            events.extend(click(61.2 + f64::from(number), 0.05, Some(0.0)));
        }
        events.push((66.0, Moment::Paused));
        let report = report("x", 0, &recording(Stage::Arena, events), &Reference::default());
        assert_eq!(value(&report, MeasureId::TimeOnTarget), None);
        assert_eq!(value(&report, MeasureId::CrossingDuration), None);
        assert_eq!(report.reactions.appearances, 0, "elle était déjà là à la reprise");
        assert!((report.session.seconds - 6.0).abs() < 1e-4, "{}", report.session.seconds);
    }

    #[test]
    fn a_hand_that_brakes_before_pressing_slows_the_view_down() {
        let mut events = vec![(0.0, Moment::Playing)];
        // 100 °/s, puis 25 °/s à partir de 30 ms avant chaque appui, un par seconde.
        let mut yaw = 0.0;
        for step in 0..1250 {
            let at = f64::from(step) * 0.004;
            let before_press = 0.5 - at.rem_euclid(1.0);
            yaw += if (-0.03..0.03).contains(&before_press) { 0.1 } else { 0.4 };
            events.push((at, Moment::Look { yaw: (yaw + 180.0) % 360.0 - 180.0, pitch: 0.0, mouse: [0.0; 2] }));
        }
        events.extend((0..5).flat_map(|number| click(0.5 + f64::from(number), 0.05, None)));
        let report = report("x", 0, &recording(Stage::Range, events), &Reference::default());
        let slow_down = value(&report, MeasureId::SlowDown).unwrap();
        assert!((slow_down - 0.25).abs() < 0.02, "{slow_down}");
    }
}
