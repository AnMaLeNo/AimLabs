//! Combien coûte une image du jeu, du début d'`App::update` aux octets du carré que regarde un programme de visée.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example bench -- [stand|arène|vitrine] [largeur hauteur] [images]
//! ```

#[path = "support/mod.rs"]
mod support;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use aimlabs_assets::Catalog;
use aimlabs_core::settings::{ArenaSettings, Loadout, Settings, Stage};
use aimlabs_scene::{CanvasTexture, Picture, Readiness, Scene, SceneSystems};
use bevy::ecs::prelude::*;
use bevy::math::UVec2;
use bevy::render::RenderApp;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, MapMode, Origin3d, PollType, TexelCopyBufferInfo,
    TexelCopyBufferLayout, TexelCopyTextureInfo,
};
use bevy::render::renderer::{RenderAdapterInfo, RenderContext, RenderDevice, RenderGraph, RenderGraphSystems};
use glam::Vec2;
use support::Camera;
use support::play::Play;

/// Côté du carré rapatrié, au milieu de l'image.
const SQUARE: u32 = 256;

#[derive(Resource)]
struct Square(Buffer);

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let number = |index: usize, default| arguments.get(index).and_then(|text| text.parse().ok()).unwrap_or(default);
    let stage = match arguments.first().map(String::as_str) {
        Some("arène") => Stage::Arena,
        Some("vitrine") => Stage::Showcase,
        _ => Stage::Range,
    };
    let size = UVec2::new(number(1, 2560), number(2, 1440));
    let images = number(3, 3000) as usize;

    let catalog = Catalog::open(support::ASSETS).expect("le catalogue du dépôt");
    let settings = Settings {
        stage,
        loadout: Loadout { agent: "jett".into(), weapon: "vandal".into() },
        arena: ArenaSettings { seed: Some(1), ..ArenaSettings::default() },
        ..Settings::default()
    };
    let mut play = Play::new(&catalog, settings, &[]);
    let start = Instant::now();
    let mut camera = Camera::new(catalog, size);
    let opened = start.elapsed();
    let device = camera.app.world().resource::<RenderDevice>().clone();
    let square = device.create_buffer(&BufferDescriptor {
        label: Some("carré"),
        size: u64::from(SQUARE * SQUARE * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    camera
        .app
        .sub_app_mut(RenderApp)
        .insert_resource(Square(square.clone()))
        .add_systems(RenderGraph, copy_square.after(SceneSystems::Draw).before(RenderGraphSystems::Submit));

    let (done, ready) = channel();
    let mut shoot = |picture: Picture| shoot(&mut camera.app, picture, &square, &device, &done, &ready);
    let start = Instant::now();
    shoot(play.step(0.0, Vec2::ZERO, false));
    let first = start.elapsed();
    let start = Instant::now();
    let (mut worst, mut wanted, mut half) = (Duration::ZERO, 0, None);
    let loaded = loop {
        let (_, total, missing) = shoot(play.step(0.001, Vec2::ZERO, false));
        worst = worst.max(total);
        wanted = wanted.max(missing);
        if missing <= wanted / 2 {
            half.get_or_insert_with(|| start.elapsed());
        }
        if missing == 0 {
            break start.elapsed();
        }
    };

    // Le joueur balaie la scène du regard et tire de temps en temps.
    let mut spans = Vec::new();
    let warm_up = 500;
    let mut start = Instant::now();
    for image in 0..warm_up + images {
        if image == warm_up {
            start = Instant::now();
        }
        let sweep = 3.0 * (image as f32 * 0.004).cos();
        let picture = play.step(0.002, Vec2::new(sweep, 0.0), image % 60 == 0);
        let fired = !picture.shots.is_empty();
        let (prepared, total, _) = shoot(picture);
        if image >= warm_up {
            spans.push((prepared, total, fired));
        }
    }
    let elapsed = start.elapsed();

    let gpu = camera.app.world().resource::<RenderAdapterInfo>().name.clone();
    println!("{gpu}, {stage:?}, {}x{} : {:.0} images/s", size.x, size.y, images as f64 / elapsed.as_secs_f64());
    println!("  ouverture {opened:.1?}, première image {first:.1?}");
    println!(
        "  {wanted} modèles en {loaded:.2?}, la moitié en {:.2?}, pire image {worst:.1?}",
        half.unwrap_or_default()
    );
    let show = |name, mut values: Vec<Duration>| {
        values.sort();
        let at = |part: f64| values[((values.len() - 1) as f64 * part) as usize].as_secs_f64() * 1e3;
        println!("  {name:22} méd {:.3} ms, p99 {:.3}, pire {:.3}", at(0.5), at(0.99), at(1.0));
    };
    show("processeur", spans.iter().map(|span| span.0).collect());
    show("carte graphique", spans.iter().map(|span| span.1 - span.0).collect());
    show("début → octets", spans.iter().map(|span| span.1).collect());
    show("… quand un tir part", spans.iter().filter(|span| span.2).map(|span| span.1).collect());
}

/// Dessine une image et attend les octets de son carré. Rend le temps jusqu'à l'envoi à la carte graphique, le temps
/// jusqu'aux octets, et combien de modèles se chargent encore.
fn shoot(
    app: &mut bevy::app::App,
    picture: Picture,
    square: &Buffer,
    device: &RenderDevice,
    done: &Sender<()>,
    ready: &Receiver<()>,
) -> (Duration, Duration, usize) {
    *app.world_mut().resource_mut::<Picture>() = picture;
    let start = Instant::now();
    app.update();
    let prepared = start.elapsed();
    let done = done.clone();
    square.slice(..).map_async(MapMode::Read, move |_| {
        let _ = done.send(());
    });
    device.wgpu_device().poll(PollType::wait_indefinitely()).expect("la carte graphique répond");
    ready.recv().expect("le carré");
    let total = start.elapsed();
    square.unmap();
    let missing = match app.world().resource::<Scene>().readiness() {
        Readiness::Ready => 0,
        Readiness::Loading(count) => count,
        Readiness::Impossible(reasons) => panic!("{}", reasons.join(" ")),
    };
    (prepared, total, missing)
}

fn copy_square(canvas: Option<Res<CanvasTexture>>, square: Res<Square>, mut context: RenderContext) {
    let Some(canvas) = canvas else { return };
    let origin = Origin3d { x: (canvas.texture.width() - SQUARE) / 2, y: (canvas.texture.height() - SQUARE) / 2, z: 0 };
    context.command_encoder().copy_texture_to_buffer(
        TexelCopyTextureInfo { origin, ..canvas.texture.as_image_copy() },
        TexelCopyBufferInfo {
            buffer: &square.0,
            layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SQUARE * 4), rows_per_image: None },
        },
        Extent3d { width: SQUARE, height: SQUARE, depth_or_array_layers: 1 },
    );
}
