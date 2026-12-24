//! Le monde à un instant : le joueur, son arme, ce qu'il a devant lui, et ce qu'il en voit.
//!
//! Il avance de façon continue. Il s'arrête de lui-même à l'instant exact où quelque chose change pour le joueur (le
//! réticule arrive sur une cible ou la quitte, une cible sort de derrière un mur), pour qu'on puisse en tenir compte à cet
//! instant-là et pas à la fin du pas.

use glam::Vec2;

use crate::gun::Gun;
use crate::hit::Zone;
use crate::player::Player;
use crate::scene::Scene;
use crate::view::VERTICAL_FOV_DEGREES;

/// On regarde ce qui est sous le réticule à chacun de ses multiples (secondes)…
const GLANCE: f64 = 0.001;
/// …et un changement entre deux regards est daté à ceci près.
const INSTANT: f64 = 1e-6;

#[derive(Debug, Clone)]
pub(crate) struct World {
    pub now: f64,
    pub player: Player,
    pub gun: Gun,
    pub scene: Scene,
    pub sight: Sight,
    /// Tangentes des demi-champs de l'écran, en largeur et en hauteur.
    screen: Vec2,
    /// Change quand les murs ou les cibles sont refaits.
    pub revision: u64,
}

/// Ce que le joueur a sous le réticule et en vue, et depuis quand.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sight {
    pub under: Option<(usize, Zone)>,
    pub under_since: f64,
    /// Pour chaque cible, depuis quand un point au moins en est visible. Suivi seulement s'il y a des murs : sans eux,
    /// une cible montrée est en vue.
    pub in_view: Vec<Option<f64>>,
}

impl World {
    pub fn new() -> Self {
        let mut world = Self {
            now: 0.0,
            player: Player::default(),
            gun: Gun::default(),
            scene: Scene::default(),
            sight: Sight::default(),
            screen: Vec2::ZERO,
            revision: 0,
        };
        world.set_aspect(16.0 / 9.0);
        world
    }

    /// Largeur de l'écran divisée par sa hauteur.
    pub fn set_aspect(&mut self, aspect: f32) {
        let half_height = (VERTICAL_FOV_DEGREES / 2.0).to_radians().tan();
        self.screen = Vec2::new(half_height * aspect, half_height);
    }

    /// Remplace tout le décor.
    pub fn rebuild(&mut self, scene: Scene) {
        self.scene = scene;
        self.revision += 1;
        self.sight = Sight::default();
        self.look();
    }

    /// Avance jusqu'à `until`, ou s'arrête avant si ce que voit le joueur change : rend faux, et `now` dit quand.
    pub fn advance(&mut self, until: f64) -> bool {
        while self.now < until {
            let (start, player) = (self.now, self.player);
            let next = after(start).min(until);
            self.move_to(next, start, player);
            if self.sees_the_same() {
                continue;
            }
            let (mut same, mut changed) = (start, next);
            while changed - same > INSTANT {
                let middle = (same + changed) / 2.0;
                self.move_to(middle, start, player);
                if self.sees_the_same() { same = middle } else { changed = middle }
            }
            self.move_to(changed, start, player);
            self.note();
            return false;
        }
        true
    }

    /// À appeler après tout changement brusque (la vue tourne, une cible apparaît). Rend vrai si le joueur voit autre
    /// chose qu'avant.
    pub fn look(&mut self) -> bool {
        self.scene.place(self.now);
        let changed = !self.sees_the_same();
        self.note();
        changed
    }

    /// Le monde à l'instant `at`, le joueur partant de l'état `player` à l'instant `start`.
    fn move_to(&mut self, at: f64, start: f64, player: Player) {
        self.now = at;
        self.player = player;
        self.player.advance(at - start, &self.scene.walls);
        self.scene.place(at);
    }

    /// Les mêmes cibles que la dernière fois, sous le réticule et en vue ; la partie du corps, elle, est mise à jour.
    fn sees_the_same(&mut self) -> bool {
        let view = self.player.view();
        let under = self.scene.under(view);
        if under.map(|(index, _)| index) != self.sight.under.map(|(index, _)| index) {
            return false;
        }
        self.sight.under = under;
        let (scene, screen) = (&self.scene, self.screen);
        let mut in_view = self.sight.in_view.iter().enumerate();
        in_view.all(|(index, since)| since.is_some() == scene.in_sight(index, view, screen))
    }

    fn note(&mut self) {
        let view = self.player.view();
        let under = self.scene.under(view);
        if under.map(|(index, _)| index) != self.sight.under.map(|(index, _)| index) {
            self.sight.under_since = self.now;
        }
        self.sight.under = under;
        let hidden_things = !self.scene.walls.is_empty();
        self.sight.in_view.resize(if hidden_things { self.scene.targets.len() } else { 0 }, None);
        for index in 0..self.sight.in_view.len() {
            let since = self.sight.in_view[index];
            let visible = self.scene.in_sight(index, view, self.screen);
            self.sight.in_view[index] = visible.then(|| since.unwrap_or(self.now));
        }
    }
}

/// Le prochain instant où regarder.
fn after(now: f64) -> f64 {
    let next = ((now / GLANCE).floor() + 1.0) * GLANCE;
    if next > now { next } else { next + GLANCE }
}
