//! La scène dans une application Bevy : la [`Picture`] courante devient, à chaque `App::update`, une texture.

use std::ops::Deref;
use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_core::shape::Shape;
use bevy::app::{App, Last, Plugin, PluginGroup, PluginGroupBuilder, PostUpdate, TaskPoolPlugin};
use bevy::asset::{AssetEventSystems, AssetPlugin, Assets, Handle, RenderAssetUsages};
use bevy::diagnostic::FrameCountPlugin;
use bevy::ecs::prelude::*;
use bevy::ecs::schedule::{Schedules, SingleThreadedExecutor};
use bevy::image::{Image, ImagePlugin};
use bevy::log::LogPlugin;
use bevy::math::UVec2;
use bevy::mesh::MeshPlugin;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Texture, TextureUsages, TextureView, TextureViewDescriptor};
use bevy::render::renderer::{
    PendingCommandBuffers, RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue,
};
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderPlugin, RenderSystems};
use bevy::time::TimePlugin;
use bevy::transform::TransformPlugin;
use bevy::window::{ExitCondition, WindowPlugin};

use crate::cast::Cast;
use crate::gpu::Gpu;
use crate::loader::Readiness;
use crate::picture::Picture;
use crate::render::frame::Frame;
use crate::render::{COLOR, Layouts, OUTPUT, Renderer};
use crate::stage::Stage;

/// La carte des ombres, en cases : tout en longueur, comme les terrains.
const SHADOW_MAP: [u32; 2] = [4096, 1024];

/// Dessine la [`Picture`] courante dans la [`Canvas`] à chaque `App::update`. S'ajoute après `RenderPlugin`.
///
/// Met aussi toute l'application sur un seul fil : pour si peu de systèmes, en répartir le travail coûte plus que le faire.
pub struct ScenePlugin {
    /// Les personnages et les armes. Ce qui n'y est pas est remplacé par un mannequin.
    pub catalog: Catalog,
    /// La taille de l'image, en pixels ; [`Canvas::resize`] la change en marche.
    pub size: UVec2,
}

/// Les greffons de Bevy sans lesquels rien ne se dessine : ni fenêtre, ni entrées, ni interface. De quoi faire des images
/// hors écran ; un jeu les remplace par les siens.
pub struct HostPlugins;

/// L'image que dessine la scène. Les autres rendus de Bevy peuvent y ajouter les leurs : ils viennent après.
#[derive(Resource, Clone)]
pub struct Canvas {
    image: Handle<Image>,
    size: UVec2,
}

/// La même image dans le monde du rendu, prête avant `RenderSystems::PrepareBindGroups`.
#[derive(Resource)]
pub struct CanvasTexture {
    pub texture: Texture,
    /// Pour dessiner par-dessus : les couleurs qu'on y écrit sont en lumière linéaire.
    pub view: TextureView,
    /// Pour la lire dans un shader telle qu'elle est en mémoire : quatre octets par pixel, déjà en sRGB.
    pub bytes: TextureView,
}

/// Les étapes de la scène dans `RenderGraph`, l'ordre du jour de la carte graphique.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SceneSystems {
    /// L'image est dessinée, après `RenderGraphSystems::Begin` et avant `RenderGraphSystems::Render`, où passent les caméras
    /// de Bevy. Un passage du jeu se place après elle.
    Draw,
}

/// Ce que la scène peut dire au jeu, dans le monde principal.
#[derive(Resource)]
pub struct Scene {
    stage: Stage,
    frame: Frame,
    /// La taille de la texture, qui suit celle qu'on demande à la [`Canvas`].
    size: UVec2,
}

#[derive(Resource)]
struct SceneRenderer(Renderer, Frame);

impl Canvas {
    pub fn image(&self) -> &Handle<Image> {
        &self.image
    }

    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// L'image suivante aura cette taille. Un côté nul est ramené à un pixel.
    pub fn resize(&mut self, size: UVec2) {
        self.size = size.max(UVec2::ONE);
    }
}

impl Scene {
    /// Où en sont les modèles que demande la dernière image, celle du dernier `App::update`. À lire avant de mesurer quoi que
    /// ce soit sur elle : à la place d'un personnage qui manque, elle montre un mannequin.
    pub fn readiness(&self) -> Readiness {
        self.stage.readiness()
    }

    /// Retente à l'image suivante ce qui n'a pas pu être chargé : de la place a pu se libérer sur la carte graphique, ou un
    /// fichier être réparé.
    pub fn retry(&mut self) {
        self.stage.retry();
    }

    /// Combien de modèles de la dernière image se chargent encore. À remplacer par [`Scene::readiness`].
    pub fn loading(&self) -> usize {
        if let Readiness::Loading(count) = self.readiness() { count } else { 0 }
    }

    /// Ce qui n'a pas pu être chargé depuis le dernier appel. À remplacer par [`Scene::readiness`].
    pub fn take_troubles(&self) -> Vec<String> {
        self.stage.take_troubles()
    }

    /// La forme du personnage `figure` de cette image, dans la pose où elle le dessine : ce qu'une balle doit y rencontrer.
    /// `neutral` est sa forme en pose neutre. Rien si son modèle n'est pas encore là.
    ///
    /// Autour d'une demi-milliseconde de calcul quand il bouge : à ne demander que si le réticule approche.
    pub fn posed_shape(&self, picture: &Picture, figure: usize, neutral: &Shape) -> Option<Shape> {
        self.stage.posed_shape(picture, figure, neutral)
    }
}

impl PluginGroup for HostPlugins {
    fn build(self) -> PluginGroupBuilder {
        // Sans fenêtre, mais pas sans son greffon : le rendu de Bevy en lit les messages.
        let no_window =
            WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..Default::default() };
        // Une erreur de la carte graphique ne se voit que dans le journal : l'image, elle, reste vide.
        let log = LogPlugin { filter: "warn".into(), ..Default::default() };
        PluginGroupBuilder::start::<Self>()
            .add(log)
            .add(TaskPoolPlugin::default())
            .add(FrameCountPlugin)
            .add(TimePlugin)
            .add(TransformPlugin)
            .add(no_window)
            .add(AssetPlugin::default())
            .add(RenderPlugin::default())
            .add(ImagePlugin::default())
            .add(MeshPlugin)
            .add(bevy::camera::CameraPlugin)
    }
}

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        let size = self.size.max(UVec2::ONE);
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(blank(size));
        let canvas = Canvas { image, size };
        app.insert_resource(canvas.clone())
            .init_resource::<Picture>()
            // Plus tard, Bevy n'apprendrait le changement qu'à l'image suivante.
            .add_systems(PostUpdate, resize.before(AssetEventSystems))
            .add_systems(Last, set_the_stage);

        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        render
            .insert_resource(canvas)
            .configure_sets(
                RenderGraph,
                SceneSystems::Draw.after(RenderGraphSystems::Begin).before(RenderGraphSystems::Render),
            )
            .add_systems(ExtractSchedule, take_frame)
            .add_systems(Render, find_canvas.in_set(RenderSystems::PrepareResources))
            .add_systems(RenderGraph, (draw.in_set(SceneSystems::Draw), submit.in_set(RenderGraphSystems::Submit)));
    }

    fn finish(&self, app: &mut App) {
        let (device, queue) = (app.world().resource::<RenderDevice>(), app.world().resource::<RenderQueue>());
        let gpu = Gpu { device: device.wgpu_device().clone(), queue: queue.deref().clone() };
        let layouts = Arc::new(Layouts::new(&gpu));
        let stage = Stage::new(Cast::new(self.catalog.clone(), &gpu, layouts.clone()));
        app.insert_resource(Scene { stage, frame: Frame::default(), size: self.size.max(UVec2::ONE) });
        let renderer = Renderer::new(&gpu, layouts, SHADOW_MAP);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.insert_resource(SceneRenderer(renderer, Frame::default()));
        }
    }

    fn cleanup(&self, app: &mut App) {
        run_on_one_thread(app.world_mut());
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            run_on_one_thread(render.world_mut());
        }
    }
}

/// À ce stade tous les greffons ont ajouté leurs systèmes.
fn run_on_one_thread(world: &mut World) {
    for (_, schedule) in world.resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}

/// Une image vide : ses pixels n'existent que sur la carte graphique.
fn blank(size: UVec2) -> Image {
    let mut image = Image::new_target_texture(size.x, size.y, OUTPUT, Some(COLOR));
    image.data = None;
    image.copy_on_resize = false;
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image
}

fn resize(canvas: Res<Canvas>, mut images: ResMut<Assets<Image>>, mut scene: ResMut<Scene>) {
    if scene.size != canvas.size {
        scene.size = canvas.size;
        // L'identifiant ne change pas : ce que le jeu a retenu de l'image reste valable.
        let _ = images.insert(&canvas.image, blank(canvas.size));
    }
}

fn set_the_stage(picture: Res<Picture>, mut scene: ResMut<Scene>) {
    let size = scene.size.to_array();
    scene.frame = scene.stage.frame(&picture, size, SHADOW_MAP);
}

fn take_frame(mut main: ResMut<MainWorld>, mut renderer: ResMut<SceneRenderer>) {
    std::mem::swap(&mut main.resource_mut::<Scene>().frame, &mut renderer.1);
}

fn find_canvas(
    canvas: Res<Canvas>,
    images: Res<RenderAssets<GpuImage>>,
    found: Option<Res<CanvasTexture>>,
    mut commands: Commands,
) {
    let Some(image) = images.get(&canvas.image) else { return };
    if found.is_none_or(|found| found.texture.id() != image.texture.id()) {
        let bytes = TextureViewDescriptor { format: Some(OUTPUT), ..Default::default() };
        commands.insert_resource(CanvasTexture {
            view: image.texture_view.clone(),
            bytes: image.texture.create_view(&bytes),
            texture: image.texture.clone(),
        });
    }
}

fn draw(canvas: Option<Res<CanvasTexture>>, mut renderer: ResMut<SceneRenderer>, mut context: RenderContext) {
    let Some(canvas) = canvas else { return };
    let SceneRenderer(renderer, frame) = &mut *renderer;
    let size = [canvas.texture.width(), canvas.texture.height()];
    renderer.draw(context.command_encoder(), frame, &canvas.view, size);
}

/// Bevy ne soumet le travail en attente que si son rendu à caméras est là ; après lui, il n'y a plus rien à soumettre.
fn submit(mut pending: ResMut<PendingCommandBuffers>, queue: Res<RenderQueue>) {
    if !pending.is_empty() {
        queue.submit(pending.finish().collect::<Vec<_>>());
    }
}
