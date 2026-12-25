//! Le jeu : ce que décrit une [`Picture`], et ce qui reste des images d'avant.

use std::collections::VecDeque;

use aimlabs_core::settings::Stage as Terrain;
use aimlabs_core::shape::Shape;
use glam::{Vec2, Vec3};

use crate::cast::{Cast, Shot};
use crate::effects::Effects;
use crate::loader::Readiness;
use crate::look::Look;
use crate::picture::{Gesture, Hands, Picture};
use crate::render::frame::{Camera, Frame, Tile};

/// Les armes de la vitrine : à combien de mètres elles sont alignées, et l'écart entre deux.
const WEAPONS_DISTANCE: f32 = 6.0;
const WEAPONS_SPACING: f32 = 1.1;

/// Combien de bras et d'armes en main restent chargés : ce sont les plus lourds, jusqu'à 200 Mo la paire, et on peut les
/// essayer toutes.
const HANDS_KEPT: usize = 4;

/// Sans arme dessinée, une balle part d'un peu plus bas que l'œil.
const HIP: Vec3 = Vec3::new(0.12, -0.14, -0.6);

pub(crate) struct Stage {
    cast: Cast,
    look: Look,
    effects: Effects,
    strikes: Strikes,
    /// Les bras et les armes pris en main, du plus récent au plus ancien.
    recent: VecDeque<(String, String)>,
    /// Le terrain de l'image précédente.
    terrain: Option<Terrain>,
}

/// Les coups portés avec l'arme en main.
#[derive(Default)]
struct Strikes {
    count: usize,
    /// Quand le dernier a commencé.
    last: Option<f64>,
}

impl Stage {
    pub fn new(cast: Cast) -> Self {
        let (look, effects, strikes) = (Look::default(), Effects::default(), Strikes::default());
        Self { cast, look, effects, strikes, recent: VecDeque::new(), terrain: None }
    }

    /// Où en sont les modèles que demande la dernière image.
    pub fn readiness(&self) -> Readiness {
        self.cast.library.readiness()
    }

    pub fn retry(&mut self) {
        self.cast.library.retry();
    }

    pub fn take_troubles(&self) -> Vec<String> {
        self.cast.library.take_troubles()
    }

    /// Une image de `size` pixels, avec toute la carte des ombres pour elle.
    pub fn frame(&mut self, picture: &Picture, size: [u32; 2], shadow_map: [u32; 2]) -> Frame {
        let half_height = (picture.view.vertical_fov / 2.0).tan();
        let camera = Camera {
            eye: picture.view.eye,
            rotation: picture.view.rotation(),
            half_field: Vec2::new(size[0] as f32 / size[1] as f32, 1.0) * half_height,
            off_axis: Vec2::ZERO,
        };
        let changed = self.terrain.replace(picture.stage) != Some(picture.stage);
        if changed {
            self.effects.clear();
        }
        if let Some(hands) = &picture.hands {
            self.take_in_hand(hands);
        }
        let shot = Shot {
            now: picture.now,
            camera,
            figures: &picture.figures,
            walls: &picture.walls,
            hands: picture.hands.as_ref(),
            screen: half_height,
            strikes: self.strikes.follow(picture.hands.as_ref()),
            props: if picture.stage == Terrain::Showcase { self.laid_weapons() } else { Vec::new() },
            look: &self.look,
        };
        let whole = |[width, height]: [u32; 2]| Tile { x: 0, y: 0, width, height };
        let mut frame = Frame::default();
        self.cast.library.begin_image();
        let muzzle = self.cast.compose(&mut frame, &shot, whole(size), whole(shadow_map), shadow_map);
        let muzzle = muzzle.unwrap_or_else(|| camera.eye + camera.rotation * HIP);
        frame.sprites = self.effects.show(picture.now, muzzle, &picture.shots);
        frame.views[0].sprites = 0..frame.sprites.len() as u32;
        frame
    }

    pub fn posed_shape(&self, picture: &Picture, figure: usize, neutral: &Shape) -> Option<Shape> {
        let figure = picture.figures.get(figure)?;
        let body = self.cast.library.ready_body(&figure.agent)?;
        match body.still(figure.pose) {
            Some(_) => Some(neutral.clone()),
            None => neutral.posed(body.posed(&body.moving(picture.now))),
        }
    }

    fn take_in_hand(&mut self, hands: &Hands) {
        if self.recent.front().is_some_and(|(agent, weapon)| *agent == hands.agent && *weapon == hands.weapon) {
            return;
        }
        let taken = (hands.agent.clone(), hands.weapon.clone());
        self.recent.retain(|other| *other != taken);
        self.recent.push_front(taken);
        self.recent.truncate(HANDS_KEPT);
        self.cast.keep_hands(&self.recent);
    }

    /// Toutes les armes, alignées entre le joueur et les personnages de la vitrine.
    fn laid_weapons(&self) -> Vec<(String, Vec3)> {
        let weapons = &self.cast.library.catalog().weapons;
        let left = (weapons.len() as f32 - 1.0) / 2.0 * WEAPONS_SPACING;
        let place = |index: u16| Vec3::new(f32::from(index) * WEAPONS_SPACING - left, 0.0, -WEAPONS_DISTANCE);
        weapons.keys().cloned().zip((0..).map(place)).collect()
    }
}

impl Strikes {
    /// Combien de coups ont précédé celui que montrent les mains.
    fn follow(&mut self, hands: Option<&Hands>) -> usize {
        if let Some(hands) = hands.filter(|hands| hands.gesture == Gesture::Fire)
            && self.last.replace(hands.since).is_some_and(|last| last != hands.since)
        {
            self.count += 1;
        }
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_strike_is_counted_once() {
        let mut strikes = Strikes::default();
        let hands = |gesture, since| Hands { agent: String::new(), weapon: String::new(), gesture, since };
        let mut seen = |gesture, since| strikes.follow(Some(&hands(gesture, since)));
        assert_eq!([seen(Gesture::Idle, 0.0), seen(Gesture::Fire, 1.0), seen(Gesture::Fire, 1.0)], [0, 0, 0]);
        assert_eq!([seen(Gesture::Fire, 1.5), seen(Gesture::Idle, 2.0), seen(Gesture::Fire, 3.0)], [1, 1, 2]);
    }
}
