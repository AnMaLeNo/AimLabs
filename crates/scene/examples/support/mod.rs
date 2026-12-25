//! Une application sans fenêtre dont on récupère les images : pour les planches, les mesures et les tests. Chacun n'en prend
//! que ce qui lui sert.
#![allow(dead_code)]

pub mod play;

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aimlabs_assets::Catalog;
use aimlabs_scene::{Canvas, CanvasTexture, HostPlugins, Picture, Readiness, Scene, ScenePlugin, SceneSystems};
use bevy::app::App;
use bevy::ecs::prelude::*;
use bevy::math::UVec2;
use bevy::render::RenderApp;
use bevy::render::render_resource::{
    BufferDescriptor, BufferUsages, MapMode, PollType, TexelCopyBufferInfo, TexelCopyBufferLayout,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems};
use image::RgbaImage;

/// La carte graphique pour un seul test à la fois. Ouvrir une carte pendant qu'un autre fil en ferme une fait parfois planter
/// le chargeur Vulkan : il relit la liste de toutes celles du programme sans se protéger (vu dans la version 1.4.341). Le jeu
/// et l'entraînement n'en ouvrent qu'une, ils n'y sont pas exposés.
pub fn alone() -> MutexGuard<'static, ()> {
    static CARD: Mutex<()> = Mutex::new(());
    CARD.lock().unwrap_or_else(PoisonError::into_inner)
}

pub const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

pub struct Camera {
    pub app: App,
    images: Receiver<Copied>,
}

struct Copied {
    buffer: bevy::render::render_resource::Buffer,
    size: UVec2,
}

#[derive(Resource)]
struct Outbox(SyncSender<Copied>);

/// Présente : l'image qui se dessine est à copier.
#[derive(Resource)]
struct Wanted;

impl Camera {
    pub fn new(catalog: Catalog, size: UVec2) -> Self {
        let (outbox, images) = sync_channel(1);
        let mut app = App::new();
        app.add_plugins((HostPlugins, ScenePlugin { catalog, size }));
        app.sub_app_mut(RenderApp).insert_resource(Outbox(outbox)).add_systems(
            RenderGraph,
            copy.run_if(resource_exists::<Wanted>).after(SceneSystems::Draw).before(RenderGraphSystems::Submit),
        );
        app.finish();
        app.cleanup();
        Self { app, images }
    }

    /// Dessine cette image et la rapporte.
    pub fn shoot(&mut self, picture: &Picture) -> RgbaImage {
        self.app.world_mut().insert_resource(picture.clone());
        self.app.sub_app_mut(RenderApp).world_mut().insert_resource(Wanted);
        self.app.update();
        // Après une erreur de la carte graphique, écrite dans le journal, Bevy ne dessine plus rien.
        let copied = self.images.recv_timeout(Duration::from_secs(5));
        let Copied { buffer, size } = copied.expect("une image à chaque `update`");
        let device = self.app.world().resource::<RenderDevice>().clone();
        buffer.slice(..).map_async(MapMode::Read, |result| result.expect("un tampon lisible"));
        device.wgpu_device().poll(PollType::wait_indefinitely()).expect("la carte graphique répond");
        let bytes = buffer.slice(..).get_mapped_range().expect("un tampon lu");
        let row = RenderDevice::align_copy_bytes_per_row(size.x as usize * 4);
        let pixels = bytes.chunks(row).flat_map(|line| &line[..size.x as usize * 4]).copied().collect();
        RgbaImage::from_raw(size.x, size.y, pixels).expect("la taille de l'image")
    }

    /// Attend d'abord que tous les modèles de l'image soient chargés.
    pub fn shoot_when_ready(&mut self, picture: &Picture) -> RgbaImage {
        self.shoot(picture);
        while let Readiness::Loading(_) = self.app.world().resource::<Scene>().readiness() {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.shoot(picture)
    }

    pub fn resize(&mut self, size: UVec2) {
        self.app.world_mut().resource_mut::<Canvas>().resize(size);
    }
}

fn copy(canvas: Res<CanvasTexture>, outbox: Res<Outbox>, mut context: RenderContext, mut commands: Commands) {
    let size = UVec2::new(canvas.texture.width(), canvas.texture.height());
    let row = RenderDevice::align_copy_bytes_per_row(size.x as usize * 4) as u32;
    let buffer = context.render_device().create_buffer(&BufferDescriptor {
        label: Some("copie"),
        size: u64::from(row * size.y),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
    context.command_encoder().copy_texture_to_buffer(
        canvas.texture.as_image_copy(),
        TexelCopyBufferInfo { buffer: &buffer, layout },
        canvas.texture.size(),
    );
    outbox.0.send(Copied { buffer, size }).expect("quelqu'un attend l'image");
    commands.remove_resource::<Wanted>();
}
