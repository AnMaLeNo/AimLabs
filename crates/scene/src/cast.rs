//! Ce que le jeu et le studio ont en commun : placer dans une image les personnages, les murs et les mains d'une vue.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_core::sim::Wall;
use glam::{Affine3A, Quat, Vec3};

use crate::gpu::Gpu;
use crate::hands::{self, Grip};
use crate::library::Library;
use crate::loader::Urgency;
use crate::look::Look;
use crate::mannequin;
use crate::model::Model;
use crate::picture::{Figure, Hands};
use crate::render::Layouts;
use crate::render::frame::{Ball, Camera, Drawn, Frame, Instance, Placement, Shadows, Tile, View, ViewUniform};
use crate::upload::Uploader;

/// Durée du rougissement d'un personnage touché, en secondes, et part de rouge à l'instant de la balle.
const FLASH: f32 = 0.18;
const FLASH_SHARE: f32 = 0.65;

/// Une boule qui contient un personnage debout, quelle que soit sa pose, et le rayon de celle d'une arme au sol.
const FIGURE: Ball = Ball { center: Vec3::new(0.0, 1.05, 0.0), radius: 1.35 };
const PROP_RADIUS: f32 = 0.8;

/// Une vue à composer.
pub(crate) struct Shot<'a> {
    /// L'horloge des animations.
    pub now: f64,
    pub camera: Camera,
    pub figures: &'a [Figure],
    pub walls: &'a [Wall],
    pub hands: Option<&'a Hands>,
    /// La tangente du demi-champ vertical de l'écran entier, dont dépend la place des bras : le studio n'en montre que le
    /// milieu.
    pub screen: f32,
    /// Combien de coups ont précédé celui en cours : un couteau en enchaîne plusieurs différents.
    pub strikes: usize,
    /// Où poser quelles armes.
    pub props: Vec<(String, Vec3)>,
    pub look: &'a Look,
}

impl Shot<'_> {
    /// Ce qui est dans cette boule est-il dans le champ ? Rien s'il n'y a pas à le dessiner du tout : son ombre n'y est pas
    /// non plus.
    fn shows(&self, ball: &Ball) -> Option<bool> {
        let seen = self.camera.sees(ball);
        (seen || self.camera.sees(&ball.with_shadow(self.look.toward_sun))).then_some(seen)
    }
}

/// Les modèles, et ce qu'on a déjà accordé entre eux.
pub(crate) struct Cast {
    pub library: Library,
    mannequin: Arc<Model>,
    /// Pour des bras et une arme, leurs os accordés.
    grips: HashMap<(String, String), Grip>,
}

impl Cast {
    pub fn new(catalog: Catalog, gpu: &Gpu, layouts: Arc<Layouts>) -> Self {
        let uploader = Uploader::new(gpu);
        let mannequin = mannequin::build(&uploader, &layouts).expect("de la place pour un premier modèle").into();
        Self { mannequin, library: Library::new(catalog, uploader, layouts), grips: HashMap::new() }
    }

    /// Libère les bras et les armes en main, sauf ceux de ces couples : un personnage, son arme.
    pub fn keep_hands(&mut self, kept: &VecDeque<(String, String)>) {
        self.library.keep_hands(kept);
        self.grips.retain(|names, _| kept.contains(names));
    }

    /// Ajoute une vue à l'image, dessinée dans `tile`, avec cette part de la carte des ombres, qui fait `map` cases. Rend la
    /// place du bout du canon, là où il paraît être.
    pub fn compose(
        &mut self,
        frame: &mut Frame,
        shot: &Shot,
        tile: Tile,
        shadows: Tile,
        map: [u32; 2],
    ) -> Option<Vec3> {
        let walls = frame.add_walls(shot.walls);
        let mut casters: Vec<Ball> = shot.walls.iter().map(around_wall).collect();

        // Les mains d'abord : c'est ce qu'on attend le plus.
        let mut muzzle = None;
        let mut hands = Vec::new();
        if let Some(pose) = shot.hands.and_then(|hands| self.pose_hands(hands, shot)) {
            muzzle = pose.muzzle;
            for (model, joints, placement, spares) in pose.models {
                let first_joint = frame.add_joints(&joints);
                let instance = frame.add(first_joint, placement, 0, 0.0);
                hands.push(Drawn { model, instance, seen: true, spares });
            }
        }

        // Tous ceux qui portent la même pose neutre partagent leurs os.
        let mut standing: HashMap<*const Model, u32> = HashMap::new();
        let mut figures = Vec::new();
        for (number, figure) in (0..).zip(shot.figures) {
            let placement = standing_at(figure);
            let around = FIGURE.placed(placement);
            let shows = shot.shows(&around);
            // Un personnage caché peut paraître à tout instant : on le charge comme s'il était là.
            let urgency = if shows == Some(true) { Urgency::InSight } else { Urgency::Elsewhere };
            let body = self.library.body(&figure.agent, urgency);
            if !figure.shown {
                continue;
            }
            casters.push(around);
            let Some(seen) = shows else { continue };
            let (model, first_joint) = match &body {
                Some(body) => match body.still(figure.pose) {
                    Some(joints) => {
                        let shared = standing.entry(Arc::as_ptr(&body.model));
                        (&body.model, *shared.or_insert_with(|| frame.add_joints(joints)))
                    }
                    None => (&body.model, frame.add_joints(&body.moving(shot.now))),
                },
                None => {
                    let shared = standing.entry(Arc::as_ptr(&self.mannequin));
                    (&self.mannequin, *shared.or_insert_with(|| frame.add_joints(&[Affine3A::IDENTITY])))
                }
            };
            let instance = frame.add(first_joint, placement, number, flash(figure));
            figures.push(Drawn { model: model.clone(), instance, seen, spares: false });
        }

        let mut props = Vec::new();
        for (weapon, place) in &shot.props {
            let around = Ball { center: *place, radius: PROP_RADIUS };
            let shows = shot.shows(&around);
            let urgency = if shows == Some(true) { Urgency::InSight } else { Urgency::Elsewhere };
            // Elle compte déjà dans la carte des ombres : celles des autres ne bougeront pas quand elle arrivera.
            casters.push(around);
            let Some((weapon, seen)) = self.library.laid_weapon(weapon, urgency).zip(shows) else { continue };
            let first_joint = frame.add_joints(&weapon.joints);
            let placement = Affine3A::from_translation(*place) * weapon.placement.affine();
            let instance = frame.add(first_joint, placement, 0, 0.0);
            props.push(Drawn { model: weapon.model.clone(), instance, seen, spares: false });
        }

        let shadow_map = Shadows::fit(shot.look.toward_sun, &casters, shadows, map);
        let stretch = hands::stretch(shot.screen);
        frame.views.push(View {
            uniform: ViewUniform::new(&shot.camera, tile, shot.look, stretch, shadow_map),
            tile,
            shadows,
            walls,
            figures,
            props,
            hands,
            sprites: 0..0,
        });
        muzzle
    }

    fn pose_hands(&mut self, hands: &Hands, shot: &Shot) -> Option<hands::Pose> {
        // Demandés tous les deux avant d'attendre l'un ou l'autre.
        let (arms, weapon) = (self.library.arms(&hands.agent), self.library.held_weapon(&hands.weapon));
        let (arms, weapon) = arms.zip(weapon)?;
        let names = (hands.agent.clone(), hands.weapon.clone());
        let grip = self.grips.entry(names).or_insert_with(|| Grip::new(arms, weapon));
        let since = (shot.now - hands.since).max(0.0) as f32;
        Some(grip.pose(hands.gesture, since, shot.strikes, &shot.camera, shot.screen))
    }
}

impl Frame {
    /// Ajoute les os d'un modèle, et rend la place du premier.
    fn add_joints(&mut self, joints: &[Affine3A]) -> u32 {
        let first = self.joints.len() as u32;
        self.joints.extend(joints.iter().map(|&joint| Placement::from(joint)));
        first
    }

    /// Ajoute un modèle, et rend le numéro de son instance.
    fn add(&mut self, first_joint: u32, placement: Affine3A, figure: u32, flash: f32) -> u32 {
        self.instances.push(Instance { placement: placement.into(), first_joint, figure, flash, unused: 0 });
        self.instances.len() as u32 - 1
    }

    fn add_walls(&mut self, walls: &[Wall]) -> Range<u32> {
        let first = self.instances.len() as u32;
        for wall in walls {
            self.add(0, Affine3A::from_scale_rotation_translation(wall.size, Quat::IDENTITY, wall.center), 0, 0.0);
        }
        first..self.instances.len() as u32
    }
}

/// Où est un personnage. Abattu, il bascule en arrière autour de ses talons, puis s'enfonce.
fn standing_at(figure: &Figure) -> Affine3A {
    let turn = Quat::from_rotation_y(figure.yaw) * Quat::from_rotation_x(-figure.tilt);
    Affine3A::from_rotation_translation(turn, figure.position - Vec3::Y * figure.sink)
}

fn flash(figure: &Figure) -> f32 {
    figure.since_hit.map_or(0.0, |since| FLASH_SHARE * (1.0 - since / FLASH).clamp(0.0, 1.0))
}

fn around_wall(wall: &Wall) -> Ball {
    Ball { center: wall.center, radius: wall.size.length() / 2.0 }
}

impl Ball {
    fn placed(self, placement: Affine3A) -> Self {
        Self { center: placement.transform_point3(self.center), ..self }
    }
}
