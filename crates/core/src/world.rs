//! Le monde à un instant : le joueur, son arme, ce qu'il a devant lui, et ce qu'il en voit.
//!
//! Il avance de façon continue. Il s'arrête de lui-même à l'instant exact où quelque chose change pour le joueur (le
//! réticule arrive sur une cible ou la quitte, une cible sort de derrière un mur), pour qu'on puisse en tenir compte à cet
//! instant-là et pas à la fin du pas.

use glam::Vec2;

use crate::bench::AimHeight;
use crate::gun::Gun;
use crate::hit::Zone;
use crate::player::{Player, wrapped};
use crate::scene::Scene;
use crate::view::{VERTICAL_FOV_DEGREES, angles_of};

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
    /// Le jeu tient lui-même la vue sur la poitrine de cette cible, à tout instant : ce qu'aucune main ne fait.
    pub glued: Option<usize>,
    /// Ce que voit le joueur a changé, et personne n'en a encore tenu compte.
    changed: bool,
    /// Tangentes des demi-champs de l'écran, en largeur et en hauteur.
    screen: Vec2,
    /// Change quand les murs ou les cibles sont refaits.
    pub revision: u64,
}

/// Ce que le joueur a sous le réticule et en vue.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sight {
    pub under: Option<(usize, Zone)>,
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
            glued: None,
            changed: false,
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
        self.scene.place(self.now);
        self.glued = None;
        self.revision += 1;
        self.sight = Sight::default();
        self.note();
    }

    /// Avance jusqu'à `until`. S'arrête à l'instant où ce que voit le joueur change, et rend alors faux : il faut en tenir
    /// compte ([`World::take_change`]) avant de repartir.
    pub fn advance(&mut self, until: f64) -> bool {
        while self.now < until && !self.changed {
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
        }
        !self.changed
    }

    /// À appeler après tout changement brusque : la vue tourne, une cible apparaît, tombe ou change de trajet.
    pub fn look(&mut self) {
        self.scene.place(self.now);
        self.stick();
        if !self.sees_the_same() {
            self.note();
        }
    }

    /// Vrai une fois après chaque changement de ce que voit le joueur.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Où est le réticule sur la cible qui est dessous, en demi-largeurs depuis l'axe du corps ; positif à droite.
    pub fn place_on_target(&self) -> Option<f32> {
        let target = &self.scene.targets[self.sight.under?.0];
        let view = self.player.view();
        let way = (target.position - view.eye).with_y(0.0);
        // Un lacet positif va à gauche : si l'axe est à gauche du réticule, le réticule est à droite de l'axe.
        let axis = wrapped(f64::from(angles_of(way).0 - view.yaw));
        Some(axis.tan() as f32 * way.length() / target.shape.half_width())
    }

    /// Le monde à l'instant `at`, le joueur partant de l'état `player` à l'instant `start`.
    fn move_to(&mut self, at: f64, start: f64, player: Player) {
        self.now = at;
        self.player = player;
        self.player.advance(at - start, &self.scene.walls);
        self.scene.place(at);
        self.stick();
    }

    fn stick(&mut self) {
        if let Some(target) = self.glued.and_then(|index| self.scene.targets.get(index)) {
            let (yaw, pitch) = self.player.view().angles_to(target.aim_point(AimHeight::Chest));
            self.player.look(f64::from(yaw), f64::from(pitch));
        }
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
        self.sight.under = self.scene.under(view);
        let followed = if self.scene.walls.is_empty() { 0 } else { self.scene.targets.len() };
        self.sight.in_view.resize(followed, None);
        for (index, since) in self.sight.in_view.iter_mut().enumerate() {
            let visible = self.scene.in_sight(index, view, self.screen);
            *since = visible.then(|| since.unwrap_or(self.now));
        }
        self.changed = true;
    }
}

/// Le prochain instant où regarder.
fn after(now: f64) -> f64 {
    let next = ((now / GLANCE).floor() + 1.0) * GLANCE;
    if next > now { next } else { next + GLANCE }
}
