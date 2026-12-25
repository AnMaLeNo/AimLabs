//! Où tourner la vue, et quand tirer.

use std::collections::VecDeque;

use aimlabs_bridge::{Angles, Viewpoint};
use aimlabs_tracking::{Part, People, Person, Sighting};

/// Secondes pendant lesquelles on attend une cible qu'on ne voit plus, avant d'en choisir une autre.
const PATIENCE: f64 = 0.030;
/// On ne vise que ce que le détecteur reconnaît à ce point.
const SURE: f32 = 0.5;
/// On tire à moins de cette part du chemin qui va du milieu de la zone à son bord.
const SAFE: f32 = 0.7;
/// Le retard supposé tant qu'on ne l'a pas mesuré, en secondes.
const LIKELY_LATENCY: f64 = 0.004;
/// La vue est arrivée où on l'a envoyée, à tant de degrés près.
const ARRIVED: f32 = 0.01;
/// Ce qu'une nouvelle mesure du retard change à la moyenne.
const LEARNING: f64 = 0.05;

/// Les réglages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    pub part: Part,
    pub fire: bool,
    /// Degrés par seconde, au plus. Zéro : aucune limite.
    pub fastest: f32,
}

/// Ce qu'il faut demander au jeu.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Decision {
    /// Regarder par là.
    pub aim: Option<Angles>,
    /// Puis tirer.
    pub fire: bool,
}

#[derive(Default)]
pub struct Aimer {
    people: People,
    /// La cible, et quand on l'a vue pour la dernière fois.
    target: Option<(u32, f64)>,
    /// Les directions demandées : l'instant de l'image sur laquelle on les a décidées, et la direction.
    asked: VecDeque<(f64, Angles)>,
    /// Secondes de l'instant que montre une image à celui où la décision prise dessus agit, si on l'a mesuré.
    latency: Option<f64>,
    seen_at: f64,
}

impl Aimer {
    /// `on_it` : la zone voulue est sous le réticule, sur cette image.
    pub fn look(
        &mut self,
        time: f64,
        view: &Viewpoint,
        sightings: &[Sighting],
        on_it: bool,
        tuning: Tuning,
    ) -> Decision {
        if time < self.seen_at {
            *self = Self::default(); // le jeu a été relancé : son horloge est repartie de zéro
        }
        let period = (time - std::mem::replace(&mut self.seen_at, time)).clamp(0.0, 0.02);
        self.people.see(time, view, sightings);
        self.learn_latency(time, view.aim);
        let latency = self.latency.unwrap_or(LIKELY_LATENCY);

        // La vue telle qu'elle sera quand cette décision arrivera : celles qui sont en route auront agi.
        let arrived = self.asked.iter().rev().find(|(decided_at, _)| decided_at + latency <= time);
        let last = self.asked.back().filter(|(decided_at, _)| decided_at + latency > time);
        let heading = match (last, arrived) {
            (Some((_, last)), Some((_, arrived))) => moved(view.aim, arrived.turn_to(*last)),
            (Some((_, last)), None) => *last,
            (None, _) => view.aim,
        };

        let Some(person) = self.choose(time, heading) else { return Decision::default() };
        let target = person.id;
        // Elle bouge encore pendant que la décision voyage, et jusqu'à la suivante : on vise le milieu de ce temps-là.
        let then = time + latency + period / 2.0;
        let wanted = person.zone(tuning.part, then);
        let zone = wanted.or_else(|| person.zone(Part::Body, then)).unwrap_or_else(|| person.body(then));
        let way = heading.turn_to(zone.heart());
        let far = way[0].hypot(way[1]);
        let reach = if tuning.fastest > 0.0 { tuning.fastest * period as f32 } else { f32::INFINITY };
        let aim = if far > reach { moved(heading, way.map(|way| way * reach / far)) } else { zone.heart() };
        let fire = tuning.fire && on_it && wanted.is_some_and(|zone| zone.miss(aim) < SAFE);
        self.target = Some((target, time));
        self.asked.push_back((time, aim));
        Decision { aim: Some(aim), fire }
    }

    /// Celle qu'on visait, tant qu'on la voit ; sinon la plus proche du réticule.
    fn choose(&self, time: f64, heading: Angles) -> Option<&Person> {
        let sure = || self.people.seen().filter(|person| person.confidence() >= SURE);
        if let Some((target, seen_at)) = self.target {
            if let Some(person) = sure().find(|person| person.id == target) {
                return Some(person);
            }
            if time - seen_at < PATIENCE {
                return None;
            }
        }
        let far = |person: &Person| {
            let [right, up] = heading.turn_to(person.body(time).top);
            right.hypot(up)
        };
        // Une image ne suffit pas pour tourner la vue : le détecteur se trompe parfois, rarement deux fois de suite.
        let confirmed = sure().filter(|person| person.speed().is_some());
        confirmed.map(|person| (far(person), person)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, person)| person)
    }

    /// Une image qui montre la vue là où on l'a envoyée dit depuis combien de temps au moins la décision a agi ; que la
    /// suivante n'ait pas encore agi dit depuis combien de temps au plus. La vérité est entre les deux.
    fn learn_latency(&mut self, time: f64, aim: Angles) {
        let there = |asked: Angles| {
            let [right, up] = asked.turn_to(aim);
            right.hypot(up) < ARRIVED
        };
        let shown = (1..self.asked.len()).rev().find(|index| there(self.asked[*index].1));
        if let Some(index) = shown
            && !there(self.asked[index - 1].1)
        {
            let next = self.asked.get(index + 1).map_or(time, |(decided_at, _)| *decided_at);
            let measured = time - (self.asked[index].0 + next) / 2.0;
            let latency = self.latency.get_or_insert(measured);
            *latency += LEARNING * (measured - *latency);
        }
        while self.asked.len() > 4 && time - self.asked[0].0 > 0.1 {
            self.asked.pop_front();
        }
    }
}

fn moved(from: Angles, [right, up]: [f32; 2]) -> Angles {
    Angles { yaw: from.yaw - right, pitch: from.pitch + up }
}
