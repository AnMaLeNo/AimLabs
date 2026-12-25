//! Quand tirer.

use aimlabs_bridge::{Angles, Viewpoint};
use aimlabs_tracking::{Law, Part, Path, People, Person, Sighting};

/// Secondes prévues d'avance. Un milieu plus lointain ne s'attend pas.
const HORIZON: f64 = 0.050;
/// On tire à moins de cette part du chemin qui va du milieu de la zone à son bord.
const SAFE: f32 = 0.8;
/// Attendre d'être mieux placé a un prix : tant de demi-largeurs par seconde.
const HASTE: f32 = 10.0;
/// La probabilité, sous le réticule, à partir de laquelle il y a vraiment quelqu'un : plus bas, c'est peut-être son bord.
const CERTAIN: f32 = 0.95;
/// Le réticule reste sur quelqu'un s'il s'y déplace de moins de cette part de sa demi-hauteur, un centimètre environ, le
/// temps qu'une balle parte.
const STILL: f32 = 0.01;
/// Le réticule a quitté quelqu'un quand il sort du rectangle qu'on en voit, agrandi d'autant.
const AWAY: f32 = 1.3;
/// Une souris parle toutes les millisecondes, par à-coups : la vue s'écarte d'autant du mouvement de la main. En degrés, et
/// en secondes de ce mouvement.
const HAND_TOLERANCE: f64 = 0.05;
const HAND_JITTER: f64 = 0.000_7;
/// Une main n'accélère pas davantage, en degrés par seconde et par seconde.
const HAND_STRENGTH: f64 = 60_000.0;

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
    /// Le jeu écoute : sinon, il oublie ce qu'on lui demande.
    pub armed: bool,
    /// L'arme est prête à tirer.
    pub ready: bool,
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
        self.follow_hand(look.time, look.view.aim);
        self.people.see(look.time, &look.view, look.people);
        if !look.armed {
            (self.planned, self.served) = (None, None);
            return Decision::Keep;
        }

        if let Some(fired) = self.planned.take_if(|plan| plan.at <= look.time) {
            self.served = Some(fired.who);
        }
        let near = |person: &Person| {
            let body = person.body(look.time);
            let [right, up] = body.top.turn_to(look.view.aim);
            (right / body.half[0]).abs().max((up / body.half[1]).abs()) < AWAY
        };
        // Une image qui ne le montre pas ne veut pas dire que le réticule l'a quitté : le détecteur a pu le manquer.
        self.served = self.served.filter(|who| self.people.known().any(|person| person.id == *who && near(person)));

        let soonest = look.time + look.latency;
        if self.planned.is_some_and(|plan| plan.at <= soonest) {
            return Decision::Keep; // trop tard pour changer d'avis
        }
        let plan = if look.ready { self.plan(soonest, look, tuning) } else { None };
        let changed = plan.is_some() || self.planned.is_some();
        self.planned = plan;
        match plan {
            Some(plan) => Decision::FireAt(plan.at),
            None if changed => Decision::Hold,
            None => Decision::Keep,
        }
    }

    fn follow_hand(&mut self, time: f64, aim: Angles) {
        let speed = self.hand.speed().into_iter().fold(0.0, f64::hypot);
        if let (Some(last), Some(expected)) = (self.hand.last(), self.hand.at(time)) {
            let surprise = expected.turn_to(aim).into_iter().fold(0.0, f32::hypot);
            let reach = 0.5 + 0.002 * speed + 0.5 * HAND_STRENGTH * (time - last).powi(2);
            if self.hand.count() > 1 && f64::from(surprise) > reach {
                self.hand = Path::new(Law::Accelerating); // la vue a été posée ailleurs
            }
        }
        self.hand.add(time, aim, HAND_TOLERANCE + HAND_JITTER * speed);
    }

    fn plan(&self, soonest: f64, look: &Look<'_>, tuning: Tuning) -> Option<Plan> {
        let sure = || self.people.seen().filter(|person| person.confidence() >= tuning.confidence);
        let unserved = |person: &&Person| !tuning.single || self.served != Some(person.id);
        if tuning.anticipate {
            let middles = sure().filter(unserved).filter_map(|person| self.middle(person, soonest, tuning.part));
            let good = middles.filter(|plan| plan.miss < SAFE).min_by(|a, b| a.at.total_cmp(&b.at));
            if good.is_some() {
                return good;
            }
        }
        // Pas de milieu à portée ; mais le réticule est peut-être sur un bras ou une épaule, et il y reste.
        let aim = self.hand.at(soonest)?;
        let miss = |person: &Person| person.body(soonest).miss(aim);
        let under = sure().min_by(|a, b| miss(a).total_cmp(&miss(b))).filter(unserved)?;
        let on_it = if tuning.anticipate {
            look.center >= CERTAIN
                && self.stays_on(under, look, soonest)
                && self.middle(under, soonest, tuning.part).is_none()
        } else {
            look.center >= tuning.confidence
        };
        on_it.then(|| Plan { at: soonest, who: under.id, miss: miss(under) })
    }

    /// D'ici à `soonest`, le réticule ne se déplacera presque pas sur cette personne.
    fn stays_on(&self, person: &Person, look: &Look<'_>, soonest: f64) -> bool {
        let Some(aim) = self.hand.at(soonest) else { return false };
        let (now, then) = (person.body(look.time), person.body(soonest));
        let ([x0, y0], [x1, y1]) = (now.top.turn_to(look.view.aim), then.top.turn_to(aim));
        let unknown = (person.doubt() * look.latency) as f32;
        (x1 - x0).hypot(y1 - y0) + unknown < STILL * now.half[1]
    }

    /// L'instant où le réticule sera le mieux placé sur cette personne, si ce n'est pas déjà passé.
    fn middle(&self, person: &Person, soonest: f64, part: Part) -> Option<Plan> {
        person.speed()?;
        let miss = |at: f64| Some(person.zone(part, at)?.miss(self.hand.at(at)?));
        let cost = |at: f64| Some(miss(at)? + HASTE * (at - soonest) as f32);
        let best = |instants: &mut dyn Iterator<Item = f64>| {
            let costs = instants.filter_map(|at| Some((at, cost(at)?)));
            costs.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(at, _)| at)
        };
        // D'abord à la milliseconde, puis au cinquantième.
        let rough = best(&mut (0..=(HORIZON * 1e3) as u32).map(|step| soonest + f64::from(step) * 1e-3))?;
        let at = best(&mut (-50..=50).map(|step| (rough + f64::from(step) * 2e-5).max(soonest)))?;
        let plan = Plan { at, who: person.id, miss: miss(at)? };
        (at > soonest || plan.miss < SAFE).then_some(plan)
    }
}
