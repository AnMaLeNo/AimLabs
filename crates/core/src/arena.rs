//! L'arène : une rangée de murs, et derrière eux une cible qui en sort à des instants et en des lieux imprévisibles.

use glam::Vec3;

use crate::chance::Chance;
use crate::motion::Motion;
use crate::scene::{Target, Wall};
use crate::settings::Act;

const WALLS: usize = 3;
const WALL_SIZE: Vec3 = Vec3::new(3.0, 2.6, 0.3);
/// Largeur d'un passage entre deux murs.
const GAP: f32 = 2.0;
/// Des murs à la ligne sur laquelle marche la cible.
const BEHIND: f32 = 1.0;
/// Du bord de l'ombre d'un mur à l'endroit où la cible attend : ses bras vont à un demi-mètre de son milieu.
const HIDE: f32 = 1.0;

/// Le corps d'une cible abattue reste en vue ce temps-là, en secondes.
const BODY: f64 = 0.7;

/// Les lieux de l'arène, avec les murs à `distance` mètres du départ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arena {
    pub distance: f32,
}

/// Le bord d'un mur, là où son ombre (vue du départ) tombe sur la ligne de la cible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Edge {
    pub x: f32,
    /// Le côté découvert : 1 à droite, −1 à gauche.
    pub side: f32,
}

impl Edge {
    /// À tant de mètres du bord : à découvert, ou caché si c'est négatif.
    pub fn out(&self, metres: f32) -> f32 {
        self.x + self.side * metres
    }

    pub fn hidden(&self) -> f32 {
        self.out(-HIDE)
    }
}

impl Arena {
    pub fn walls(&self) -> Vec<Wall> {
        let center = |index: usize| (index as f32 - (WALLS - 1) as f32 / 2.0) * (WALL_SIZE.x + GAP);
        (0..WALLS)
            .map(|index| Wall { center: Vec3::new(center(index), WALL_SIZE.y / 2.0, -self.distance), size: WALL_SIZE })
            .collect()
    }

    /// Les bords, de gauche à droite.
    pub fn edges(&self) -> Vec<Edge> {
        let shadow = -self.lane() / self.distance;
        let edge = |wall: &Wall, side: f32| Edge { x: (wall.center.x + side * wall.size.x / 2.0) * shadow, side };
        self.walls().iter().flat_map(|wall| [edge(wall, -1.0), edge(wall, 1.0)]).collect()
    }

    /// Les passages, de gauche à droite : le bord d'un mur et celui du suivant.
    pub fn gaps(&self) -> Vec<[Edge; 2]> {
        self.edges()[1..].as_chunks().0.to_vec()
    }

    /// La profondeur (Z) de la ligne derrière les murs.
    pub fn lane(&self) -> f32 {
        -(self.distance + BEHIND)
    }
}

/// Fait jouer la cible.
#[derive(Debug, Clone)]
pub(crate) struct Director {
    arena: Arena,
    acts: Vec<Act>,
    chance: Chance,
    /// Ce qui l'attend, le plus proche à la fin.
    cues: Vec<(f64, Cue)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cue {
    Show,
    Hide,
    NextAct,
}

impl Director {
    pub fn new(arena: Arena, acts: &[Act], seed: u64, now: f64) -> Self {
        let acts = if acts.is_empty() { Act::ALL.to_vec() } else { acts.to_vec() };
        Self { arena, acts, chance: Chance::new(seed), cues: vec![(now, Cue::NextAct)] }
    }

    /// Le prochain instant où il a quelque chose à faire.
    pub fn wake(&self) -> Option<f64> {
        self.cues.last().map(|(at, _)| *at)
    }

    pub fn run(&mut self, now: f64, target: &mut Target) {
        match self.cues.pop() {
            Some((_, Cue::Show)) => target.shown = true,
            Some((_, Cue::Hide)) => target.shown = false,
            Some((_, Cue::NextAct)) => self.next_act(now, target),
            None => {}
        }
    }

    /// La cible est abattue : son corps reste un moment, puis plus rien jusqu'à ce qu'elle se relève.
    pub fn target_down(&mut self, now: f64) {
        self.cues = vec![(now + BODY, Cue::Hide)];
    }

    pub fn target_up(&mut self, now: f64) {
        self.cues = vec![(now, Cue::NextAct)];
    }

    fn next_act(&mut self, now: f64, target: &mut Target) {
        let chance = &mut self.chance;
        let place = |x: f32| Vec3::new(x, 0.0, self.arena.lane());
        let appears = now + chance.between(1.0, 3.5);
        let act = chance.pick(&self.acts);
        let (stops, over) = match act {
            Act::Peek => {
                let edge = chance.pick(&self.arena.edges());
                let speed = chance.between(2.0, 7.0);
                let out = edge.out(chance.between(0.4, 0.9) as f32);
                let walk = f64::from((out - edge.hidden()).abs()) / speed;
                let back = appears + walk + chance.between(0.3, 1.2);
                let stops = vec![
                    (appears, place(edge.hidden())),
                    (appears + walk, place(out)),
                    (back, place(out)),
                    (back + walk, place(edge.hidden())),
                ];
                (stops, back + walk)
            }
            Act::Cross => {
                let mut ends = chance.pick(&self.arena.gaps()).map(|edge| edge.hidden());
                if chance.side() < 0.0 {
                    ends.reverse();
                }
                let arrival = appears + f64::from((ends[1] - ends[0]).abs()) / chance.between(2.0, 8.0);
                (vec![(appears, place(ends[0])), (arrival, place(ends[1]))], arrival)
            }
            Act::PopUp => {
                let [left, right] = chance.pick(&self.arena.gaps());
                let x = chance.between(f64::from(left.out(0.5)), f64::from(right.out(0.5)));
                (vec![(appears, place(x as f32))], appears + chance.between(0.4, 1.2))
            }
        };
        target.motion = Motion::Legs(stops);
        target.shown = act != Act::PopUp;
        self.cues = vec![(over, Cue::NextAct)];
        if act == Act::PopUp {
            self.cues.extend([(over, Cue::Hide), (appears, Cue::Show)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walls_leave_two_gaps_the_target_can_be_seen_through() {
        let arena = Arena { distance: 12.0 };
        let walls = arena.walls();
        assert_eq!(walls.iter().map(|wall| wall.center.x).collect::<Vec<_>>(), [-5.0, 0.0, 5.0]);
        let gaps = arena.gaps();
        assert_eq!(gaps.len(), 2);
        for [left, right] in gaps {
            assert_eq!((left.side, right.side), (1.0, -1.0));
            // Deux mètres de passage, un peu plus sur la ligne qui est un mètre derrière.
            assert!((right.x - left.x - 2.0 * 13.0 / 12.0).abs() < 1e-5);
            assert!(left.hidden() < left.x && right.hidden() > right.x);
        }
    }
}
