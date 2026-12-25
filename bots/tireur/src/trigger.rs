//! Quand tirer.

use aimlabs_bridge::Viewpoint;
use aimlabs_tracking::{Law, Part, Path, People, Person, Sighting};

/// Secondes prévues d'avance. Un milieu plus lointain ne s'attend pas.
const HORIZON: f64 = 0.050;
/// On tire à moins de cette part du chemin qui va du milieu de la zone à son bord.
const SAFE: f32 = 0.8;
/// Attendre d'être mieux placé a un prix : tant de demi-largeurs par seconde.
const HASTE: f32 = 10.0;
/// Au-delà de tant de demi-largeurs de tête, le réticule a quitté quelqu'un.
const AWAY: f32 = 4.0;
/// Une souris parle toutes les millisecondes, par à-coups : la vue s'écarte d'autant du mouvement de la main.
const HAND_TOLERANCE: f64 = 0.05;
const HAND_JITTER: f64 = 0.000_7;

/// Ce qu'il faut demander au jeu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decision {
    /// Rien : ce qui a été demandé tient toujours.
    Keep,
    /// Tirer à cet instant, à l'horloge du jeu.
    FireAt(f64),
    /// Oublier le tir prévu.
    Hold,
}

/// Les réglages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    pub part: Part,
    /// Prévoir le passage ; sinon, on attend d'être dessus.
    pub anticipate: bool,
    /// Ne tire pas sur quelqu'un dont le détecteur est moins sûr.
    pub confidence: f32,
    /// Une seule balle par passage sur quelqu'un.
    pub single: bool,
}

/// Ce que montre une image.
pub struct Look<'a> {
    pub time: f64,
    pub view: Viewpoint,
    pub people: &'a [Sighting],
    /// La probabilité que la zone voulue soit sous le réticule.
    pub center: f32,
    /// Secondes de `time` à l'instant où le jeu recevra ce qu'on décide maintenant.
    pub latency: f64,
}

pub struct Trigger {
    people: People,
    /// Là où pointe le réticule, d'image en image.
    hand: Path,
    planned: Option<Plan>,
    /// Celui qui a eu sa balle, tant que le réticule ne l'a pas quitté.
    served: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Plan {
    at: f64,
    who: u32,
    /// De combien le réticule passera à côté du milieu de la zone, en demi-largeurs.
    miss: f32,
}

impl Trigger {
    pub fn new() -> Self {
        Self { people: People::default(), hand: Path::new(Law::Accelerating), planned: None, served: None }
    }

    pub fn look(&mut self, look: &Look<'_>, tuning: Tuning) -> Decision {
        let [right, up] = self.hand.speed();
        self.hand.add(look.time, look.view.aim, HAND_TOLERANCE + HAND_JITTER * right.hypot(up));
        self.people.see(look.time, &look.view, look.people);

        if let Some(fired) = self.planned.take_if(|plan| plan.at <= look.time) {
            self.served = Some(fired.who);
        }
        let near =
            |person: &&Person| person.zone(tuning.part, look.time).is_some_and(|zone| zone.miss(look.view.aim) < AWAY);
        self.served = self.served.filter(|who| self.people.seen().filter(near).any(|person| person.id == *who));

        let soonest = look.time + look.latency;
        if self.planned.is_some_and(|plan| plan.at <= soonest) {
            return Decision::Keep; // trop tard pour changer d'avis
        }
        let wanted = self.people.seen().filter(|person| person.confidence() >= tuning.confidence);
        let wanted = wanted.filter(|person| !tuning.single || self.served != Some(person.id));
        let plans = wanted.filter_map(|person| self.plan(person, soonest, look, tuning));
        let plan = plans.min_by(|a, b| a.at.total_cmp(&b.at));
        let changed = plan.is_some() || self.planned.is_some();
        self.planned = plan;
        match plan {
            Some(plan) => Decision::FireAt(plan.at),
            None if changed => Decision::Hold,
            None => Decision::Keep,
        }
    }

    /// Le meilleur instant pour tirer sur cette personne, s'il y en a un de bon.
    fn plan(&self, person: &Person, soonest: f64, look: &Look<'_>, tuning: Tuning) -> Option<Plan> {
        let now = Plan { at: soonest, who: person.id, miss: 0.0 };
        if !tuning.anticipate {
            return (look.center >= tuning.confidence).then_some(now);
        }
        person.speed()?;
        let miss = |at: f64| Some(person.zone(tuning.part, at)?.miss(self.hand.at(at)?));
        let cost = |at: f64| Some(miss(at)? + HASTE * (at - soonest) as f32);
        // D'abord à la milliseconde, puis au cinquantième.
        let best = |instants: &mut dyn Iterator<Item = f64>| {
            let costs = instants.filter_map(|at| Some((at, cost(at)?)));
            costs.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(at, _)| at)
        };
        let rough = best(&mut (0..=(HORIZON * 1e3) as u32).map(|step| soonest + f64::from(step) * 1e-3))?;
        let at = best(&mut (-50..=50).map(|step| (rough + f64::from(step) * 2e-5).max(soonest)))?;
        let plan = Plan { at, miss: miss(at)?, ..now };
        if plan.miss < SAFE {
            return Some(plan);
        }
        // Le milieu ne viendra pas, mais le réticule est sur la cible et y reste : un bras, une épaule valent un tir.
        let still = (miss(soonest)? - miss(look.time)?).abs() < 0.3;
        (still && look.center >= tuning.confidence && miss(soonest)? < AWAY).then_some(now)
    }
}
