//! Les terrains : ce qu'on y met au départ.

use glam::Vec3;

use crate::arena::Arena;
use crate::motion::Motion;
use crate::roster::Roster;
use crate::scene::{Scene, Target};
use crate::settings::{ArenaSettings, RangeSettings};

/// La vitrine : à combien de mètres sont alignés les personnages, et l'écart entre deux.
const LINE_DISTANCE: f32 = 12.0;
const LINE_SPACING: f32 = 2.0;

/// Le joueur ne peut pas demander une cible plus près : il serait dedans.
const NEAREST: f32 = 1.0;

/// Tous les personnages en ligne. Les armes au sol sont l'affaire du rendu : elles ne se touchent pas.
pub(crate) fn showcase(roster: &Roster) -> Scene {
    let left = roster.agents.len().saturating_sub(1) as f32 / 2.0 * LINE_SPACING;
    let targets = roster.agents.iter().enumerate().map(|(index, (agent, shape))| {
        let place = Vec3::new(index as f32 * LINE_SPACING - left, 0.0, -LINE_DISTANCE);
        Target { faces_start: false, ..Target::new(agent, shape.clone(), Motion::Still(place)) }
    });
    Scene { walls: Vec::new(), targets: targets.collect() }
}

pub(crate) fn range(roster: &Roster, range: &RangeSettings, now: f64) -> Scene {
    let target = Target::new(&range.target, roster.shape(&range.target), lap(range, now));
    Scene { walls: Vec::new(), targets: vec![target] }
}

/// Le trajet de la cible du stand, parcouru depuis l'instant `since`.
pub(crate) fn lap(range: &RangeSettings, since: f64) -> Motion {
    Motion::Lap {
        path: range.path,
        size: range.size,
        speed: range.speed,
        centre: Vec3::new(0.0, 0.0, -range.distance.max(NEAREST)),
        since,
    }
}

/// Les murs, et la cible qui attend son premier acte.
pub(crate) fn arena(roster: &Roster, settings: &ArenaSettings) -> (Scene, Arena) {
    let arena = Arena { distance: settings.distance.max(NEAREST) };
    let waiting = Motion::Still(Vec3::new(0.0, 0.0, arena.lane()));
    let target = Target { shown: false, ..Target::new(&settings.target, roster.shape(&settings.target), waiting) };
    (Scene { walls: arena.walls(), targets: vec![target] }, arena)
}
