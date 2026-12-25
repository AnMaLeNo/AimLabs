//! Des images à regarder, et ce qu'un programme peut vérifier sur elles. Sans fenêtre, mais avec une carte graphique :
//! `cargo test -p aimlabs-game -- --ignored`. `AIMLABS_WITNESS=<dossier>` garde les images.

use std::path::PathBuf;
use std::sync::mpsc::channel;

use wgpu::{
    BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, CommandEncoderDescriptor, MapMode, PollType,
    TexelCopyBufferInfo, TexelCopyBufferLayout, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};

use crate::display::Painter;
use crate::engine::{Graphics, ScreenTexture};
use crate::hud::{self, Canvas, Hud};

/// Les pixels d'une texture, quatre octets chacun, sans remplissage.
fn read(graphics: &Graphics, texture: &Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = (4 * width).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = graphics.device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(row * height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = graphics.device.create_command_encoder(&CommandEncoderDescriptor::default());
    let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        TexelCopyBufferInfo { buffer: &buffer, layout },
        texture.size(),
    );
    graphics.queue.submit([encoder.finish()]);
    let (sender, receiver) = channel();
    buffer.slice(..).map_async(MapMode::Read, move |result| sender.send(result).unwrap());
    graphics.device.poll(PollType::wait_indefinitely()).unwrap();
    receiver.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap();
    bytes.chunks(row as usize).flat_map(|line| &line[..4 * width as usize]).copied().collect()
}

/// L'écran du joueur : l'image de la partie, et le HUD dessus.
fn painted(graphics: &Graphics, game: &ScreenTexture, density: f32, hud: &Hud) -> Vec<u8> {
    const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
    let size = game.size();
    let mut canvas = Canvas::new(hud::scale(size, density));
    hud::compose(&mut canvas, size, hud);
    let screen = graphics.device.create_texture(&TextureDescriptor {
        label: None,
        size: game.texture.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = screen.create_view(&TextureViewDescriptor::default());
    let mut painter = Painter::new(&graphics.device, FORMAT);
    let mut encoder = graphics.device.create_command_encoder(&CommandEncoderDescriptor::default());
    painter.paint(&graphics.device, &graphics.queue, &mut encoder, &game.bytes, &canvas, &view);
    graphics.queue.submit([encoder.finish()]);
    read(graphics, &screen)
}

fn keep(name: &str, [width, height]: [u32; 2], rgba: &[u8]) {
    let Some(folder) = std::env::var_os("AIMLABS_WITNESS").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let file = std::fs::File::create(folder.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|pixel| &pixel[..3]).copied().collect();
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
}

mod tests {
    use std::sync::Arc;

    use aimlabs_assets::Catalog;
    use aimlabs_bridge::Server;
    use aimlabs_core::bench::{AimHeight, BenchConfig, CrossingConfig};
    use aimlabs_core::bot::Tone;
    use aimlabs_core::control::{BenchSnapshot, BenchStep, Stats};
    use aimlabs_core::roster::Roster;
    use aimlabs_core::settings::{Crosshair, Loadout, Settings, Stage};
    use aimlabs_core::sim::{Sim, Step};
    use aimlabs_scene::{Gesture, Hands, Picture};
    use glam::Vec2;

    use super::*;
    use crate::clock::Clock;
    use crate::engine::Engine;
    use crate::hud::{Bot, Card, Placed, Strike};
    use crate::play::Shown;

    fn busy() -> Hud {
        Hud {
            crosshair: Crosshair::Cross,
            marker: Some((Strike::Head, 0.02)),
            fps: 1043.0,
            stats: Stats { shots: 214, hits: 187, headshots: 41, kills: 66 },
            bot: Some(Bot { name: "Débutant".into(), armed: true, latency: Some(4.31) }),
            recording: Some(83.0),
            drawings: vec![
                Placed::Box {
                    corner: Vec2::new(700.3, 250.6),
                    size: Vec2::new(60.0, 190.0),
                    tone: Tone::Chosen,
                    label: "personne 0,92".into(),
                },
                Placed::Box {
                    corner: Vec2::new(690.3, 245.6),
                    size: Vec2::new(60.0, 190.0),
                    tone: Tone::Predicted,
                    label: String::new(),
                },
                Placed::Point { at: Vec2::new(730.0, 270.0), tone: Tone::Head },
                Placed::Line { from: Vec2::new(640.0, 360.0), to: Vec2::new(730.0, 270.0), tone: Tone::Seen },
            ],
            bench: Some(BenchSnapshot {
                bench: BenchConfig::Crossing(CrossingConfig::default()),
                progress: 0.34,
                remaining_seconds: Some(97.0),
                step: BenchStep::Crossing { height: AimHeight::Chest, distance: 10.0, speed: 12.0 },
                done: 9,
                succeeded: 5,
            }),
            card: None,
        }
    }

    const MODELS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

    fn picture(stage: Stage) -> Picture {
        let mut sim = Sim::new(Roster::default(), Settings { stage, ..Settings::default() });
        sim.step(Step {
            now: 2.0,
            mouse: Vec2::ZERO,
            held: Default::default(),
            pressed: Default::default(),
            commands: &[],
        });
        let Loadout { agent, weapon } = sim.settings().loadout.clone();
        let hands = Hands { agent, weapon, gesture: Gesture::Idle, since: 0.0 };
        Picture { hands: Some(hands), ..crate::play::picture_of(&sim, 2.0) }
    }

    /// Cette image, une fois tous ses modèles chargés.
    fn drawn(engine: &mut Engine, picture: &Picture) -> ScreenTexture {
        loop {
            engine.wait_for_room().unwrap();
            if let Some(drawn) = engine.draw(Shown { picture: picture.clone(), cut: None }) {
                let screen = drawn.screen.clone();
                engine.await_image(drawn, false);
                if engine.loading() == 0 {
                    return screen;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "carte graphique"]
    fn look_at_the_screen() {
        let (graphics, _) = Graphics::open(None).unwrap();
        println!("{}", graphics.name());
        for (size, density) in [([1280, 720], 1.0), ([2560, 1440], 1.0), ([2560, 1600], 2.0)] {
            let server = Arc::new(Server::open(0, false, || 0.0).unwrap());
            let catalog = Catalog::open(MODELS).unwrap();
            let mut engine = Engine::new(graphics.clone(), catalog, server, Clock::start(), size).unwrap();
            let game = drawn(&mut engine, &picture(Stage::Range));
            let name = format!("{}x{}@{density}", size[0], size[1]);
            keep(&format!("partie-{name}"), size, &painted(&graphics, &game, density, &busy()));
            let paused = Hud {
                fps: 988.0,
                card: Some(Card {
                    title: "Le jeu est en pause".into(),
                    lines: vec!["L'interface est dans ton navigateur :".into(), "http://127.0.0.1:4646".into()],
                    action: Some(("Reprendre".into(), "Échap".into())),
                }),
                ..Hud::default()
            };
            keep(&format!("pause-{name}"), size, &painted(&graphics, &game, density, &paused));
        }
    }
}
