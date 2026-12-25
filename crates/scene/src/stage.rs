//! La mise en scène : ce que décrit une [`Picture`], traduit en ce que la carte graphique doit dessiner.

use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::Wall;
use glam::{Affine3A, Quat, Vec2, Vec3};

use crate::gpu::Gpu;
use crate::hands::{Grasp, stretch};
use crate::library::Library;
use crate::look::Look;
use crate::mannequin;
use crate::model::Model;
use crate::picture::{Figure, Picture};
use crate::render::Layouts;
use crate::render::frame::{Ball, Camera, Drawn, Frame, Instance, Placement, Shadows, Tile, View, ViewUniform};

/// Durée du rougissement d'un personnage touché, en secondes, et part de rouge à l'instant de la balle.
const FLASH: f32 = 0.18;
const FLASH_SHARE: f32 = 0.65;

/// Une boule qui contient un personnage debout, quelle que soit sa pose.
const FIGURE_CENTER: f32 = 1.05;
const FIGURE_RADIUS: f32 = 1.35;

pub(crate) struct Stage {
    library: Library,
    mannequin: Arc<Model>,
    grasp: Grasp,
    look: Look,
}

impl Stage {
    pub fn new(catalog: Catalog, gpu: &Gpu, layouts: Arc<Layouts>) -> Self {
        Self {
            mannequin: Arc::new(mannequin::build(gpu, &layouts)),
            library: Library::new(catalog, gpu, layouts),
            grasp: Grasp::default(),
            look: Look::default(),
        }
    }

    pub fn loading(&self) -> usize {
        self.library.loading()
    }

    pub fn posed_shape(&self, picture: &Picture, figure: usize, neutral: &Shape) -> Option<Shape> {
        let figure = picture.figures.get(figure)?;
        (figure.pose == crate::picture::Pose::Neutral).then(|| neutral.clone())
    }

    /// Une image de `size` pixels, avec toute la carte des ombres pour elle.
    pub fn frame(&mut self, picture: &Picture, size: [u32; 2], shadow_map: [u32; 2]) -> Frame {
        let mut frame = Frame::default();
        let half_height = (picture.view.vertical_fov / 2.0).tan();
        let camera = Camera {
            eye: picture.view.eye,
            rotation: picture.view.rotation(),
            half_field: Vec2::new(half_height * size[0] as f32 / size[1] as f32, half_height),
        };
        let walls = frame.add_walls(&picture.walls);
        let mut casters: Vec<Ball> = picture.walls.iter().map(around_wall).collect();
        let mut figures = Vec::new();
        for (number, figure) in (0..).zip(&picture.figures).filter(|(_, figure)| figure.shown) {
            let placement = standing(figure);
            let center = placement.transform_point3(Vec3::Y * FIGURE_CENTER);
            casters.push(Ball { center, radius: FIGURE_RADIUS });
            let flash = flash(figure);
            let (model, instance) = match self.library.body(&figure.agent) {
                Some(body) => {
                    let joints = body.joints(figure.pose, picture.now);
                    (body.model.clone(), frame.add(&joints, placement, number, flash))
                }
                None => (self.mannequin.clone(), frame.add(&[Affine3A::IDENTITY], placement, number, flash)),
            };
            figures.push(Drawn { model, instance, spares: false });
        }
        let eye = Affine3A::from_rotation_translation(camera.rotation, camera.eye);
        let hands = picture
            .hands
            .as_ref()
            .and_then(|hands| self.grasp.pose(&mut self.library, hands, picture.now, eye, picture.view.vertical_fov));
        let hands = hands.map(|pose| {
            let arms = frame.add(&pose.arms_joints, pose.arms_placement, 0, 0.0);
            let weapon = frame.add(&pose.weapon_joints, pose.weapon_placement, 0, 0.0);
            vec![
                Drawn { model: pose.arms.model.clone(), instance: arms, spares: false },
                Drawn { model: pose.weapon.model.clone(), instance: weapon, spares: pose.spares },
            ]
        });
        let whole = |[width, height]: [u32; 2]| Tile { x: 0, y: 0, width, height };
        let shadows = Shadows::fit(self.look.toward_sun, &casters, whole(shadow_map), shadow_map);
        frame.views.push(View {
            uniform: ViewUniform::new(&camera, &self.look, stretch(picture.view.vertical_fov), shadows),
            tile: whole(size),
            shadows: whole(shadow_map),
            walls,
            figures,
            props: Vec::new(),
            hands: hands.unwrap_or_default(),
        });
        frame
    }
}

impl Frame {
    /// Ajoute un modèle dont les os sont là, et rend le numéro de son instance.
    fn add(&mut self, joints: &[Affine3A], placement: Affine3A, figure: u32, flash: f32) -> u32 {
        let first_joint = self.joints.len() as u32;
        self.joints.extend(joints.iter().map(|&joint| Placement::from(joint)));
        self.instances.push(Instance { placement: placement.into(), first_joint, figure, flash, unused: 0 });
        self.instances.len() as u32 - 1
    }

    fn add_walls(&mut self, walls: &[Wall]) -> std::ops::Range<u32> {
        let first = self.instances.len() as u32;
        self.instances.extend(walls.iter().map(|wall| Instance {
            placement: Affine3A::from_scale_rotation_translation(wall.size, Quat::IDENTITY, wall.center).into(),
            first_joint: 0,
            figure: 0,
            flash: 0.0,
            unused: 0,
        }));
        first..self.instances.len() as u32
    }
}

/// Où est un personnage. Abattu, il bascule en arrière autour de ses talons, puis s'enfonce.
fn standing(figure: &Figure) -> Affine3A {
    let position = figure.position - Vec3::Y * figure.sink;
    Affine3A::from_rotation_translation(
        Quat::from_rotation_y(figure.yaw) * Quat::from_rotation_x(-figure.tilt),
        position,
    )
}

fn flash(figure: &Figure) -> f32 {
    figure.since_hit.map_or(0.0, |since| FLASH_SHARE * (1.0 - since / FLASH).clamp(0.0, 1.0))
}

fn around_wall(wall: &Wall) -> Ball {
    Ball { center: wall.center, radius: wall.size.length() / 2.0 }
}
