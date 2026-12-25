//! Des images à regarder, et ce qu'un test peut vérifier sur elles. Sans fenêtre, mais avec une carte graphique :
//! `cargo test -p aimlabs-game -- --ignored`. `AIMLABS_WITNESS=<dossier>` garde les images.

use std::path::PathBuf;
use std::sync::mpsc::channel;

use wgpu::{
    BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, CommandEncoderDescriptor, Extent3d, MapMode,
    PollType, TexelCopyBufferInfo, TexelCopyBufferLayout, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};

use crate::display::Painter;
use crate::engine::{Graphics, ScreenTexture};
use crate::hud::{self, Canvas, Hud};

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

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

/// Une image de la partie, faite de ces niveaux de gris.
fn made(graphics: &Graphics, [width, height]: [u32; 2], level: impl Fn(u32, u32) -> u8) -> ScreenTexture {
    let size = Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = graphics.device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: FORMAT,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let at = |index: u32| level(index % width, index / width);
    let bytes: Vec<u8> = (0..width * height).flat_map(|index| [at(index), at(index), at(index), 255]).collect();
    let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: None };
    graphics.queue.write_texture(texture.as_image_copy(), &bytes, layout, size);
    let bytes = texture.create_view(&TextureViewDescriptor::default());
    ScreenTexture { texture, light: bytes.clone(), bytes }
}

/// L'écran du joueur : l'image de la partie, et le HUD dessus.
fn painted(graphics: &Graphics, game: &ScreenTexture, density: f32, hud: &Hud) -> Vec<u8> {
    let mut canvas = Canvas::new(hud::scale(game.size(), density));
    hud::compose(&mut canvas, game.size(), hud);
    shown(graphics, game, &canvas)
}

fn shown(graphics: &Graphics, game: &ScreenTexture, canvas: &Canvas) -> Vec<u8> {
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
    painter.paint(&graphics.device, &graphics.queue, &mut encoder, &game.bytes, canvas, &view);
    graphics.queue.submit([encoder.finish()]);
    read(graphics, &screen)
}

fn keep(name: &str, [width, height]: [u32; 2], rgba: &[u8]) {
    let Some(folder) = std::env::var_os("AIMLABS_WITNESS").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let file = std::fs::File::create(folder.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|pixel| &pixel[..3]).copied().collect();
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
}

mod tests {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use aimlabs_assets::Catalog;
    use aimlabs_bridge::{Bot, Picture as Label, Server, View, Vision};
    use aimlabs_core::bench::{AimHeight, BenchConfig, BenchPlayer, CrossingConfig};
    use aimlabs_core::bot::Tone;
    use aimlabs_core::control::{BenchSnapshot, BenchStep, Stats};
    use aimlabs_core::roster::Roster;
    use aimlabs_core::settings::{Crosshair, Loadout, Settings, Stage};
    use aimlabs_core::sim::{Sim, Step};
    use aimlabs_core::view::focal;
    use aimlabs_scene::{Gesture, Hands, Picture, Readiness};
    use glam::Vec2;

    use super::*;
    use crate::clock::Clock;
    use crate::engine::Engine;
    use crate::hud::{Bot as Player, Card, Placed, Shape, Strike};
    use crate::play::{Cut, Shown};

    fn busy() -> Hud {
        Hud {
            crosshair: Crosshair::Cross,
            marker: Some((Strike::Head, 0.02)),
            fps: 1043.0,
            stats: Stats { shots: 214, hits: 187, headshots: 41, kills: 66 },
            bot: Some(Player { name: "Débutant".into(), armed: true, latency: Some(4.31) }),
            recording: Some(83.0),
            loading: false,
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
                player: BenchPlayer::Bot,
                progress: 0.34,
                remaining_seconds: Some(97.0),
                step: BenchStep::Crossing { height: AimHeight::Chest, distance: 10.0, speed: 12.0 },
                done: 9,
                succeeded: 5,
            }),
            card: None,
        }
    }

    /// Un test à la fois : le chargeur Vulkan parcourt la liste de ses instances sans se protéger de celles qu'un autre fil
    /// ouvre ou ferme, et plante. Le jeu n'en ouvre qu'une.
    fn open_card() -> (MutexGuard<'static, ()>, Graphics) {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        (alone, Graphics::open(None).unwrap().0)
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

    fn open(graphics: &Graphics, size: [u32; 2]) -> (Engine, Arc<Server>) {
        let server = Arc::new(Server::open(0, false, || 0.0).unwrap());
        let catalog = Catalog::open(MODELS).unwrap();
        (Engine::new(graphics.clone(), catalog, server.clone(), Clock::start(), size).unwrap(), server)
    }

    /// Cette image, une fois tous ses modèles chargés.
    fn drawn(engine: &mut Engine, picture: &Picture) -> ScreenTexture {
        let mut asked = false;
        loop {
            engine.wait_for_room().unwrap();
            // À savoir avant de dessiner : un modèle arrivé pendant qu'on dessine n'est pas sur cette image.
            let ready = asked && engine.readiness() == Readiness::Ready;
            if let Some(drawn) = engine.draw(Shown { picture: picture.clone(), cut: None }).unwrap() {
                let screen = drawn.screen.clone();
                engine.await_image(drawn, false);
                if ready {
                    return screen;
                }
                asked = true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "carte graphique"]
    fn look_at_the_screen() {
        let (_alone, graphics) = open_card();
        println!("{}", graphics.name());
        for (size, density) in [([1280, 720], 1.0), ([2560, 1440], 1.0), ([2560, 1600], 2.0)] {
            let (mut engine, _) = open(&graphics, size);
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
        // Le ciel, tel que la scène le dessine puis tel qu'on le montre : ses bandes ne se voient qu'au contraste poussé.
        let size = [1920, 1080];
        let (mut engine, _) = open(&graphics, size);
        let mut above = picture(Stage::Range);
        above.view.pitch = 25_f32.to_radians();
        let game = drawn(&mut engine, &above);
        keep("ciel-dessine", size, &read(&graphics, &game.texture));
        keep("ciel-montre", size, &shown(&graphics, &game, &Canvas::new(1.0)));
    }

    /// Ce que reçoit un bot qui demande à voir cela, et la même image lue sur la carte graphique.
    fn received(graphics: &Graphics, size: [u32; 2], vision: Vision) -> (Vec<u8>, View, Vec<u8>) {
        let (mut engine, server) = open(graphics, size);
        let picture = picture(Stage::Range);
        let screen = drawn(&mut engine, &picture);
        let address = server.address().to_string();
        let bot = std::thread::spawn(move || {
            let mut game = Bot::new("Témoin").sees(vision).game(&address).connect().unwrap();
            let frame = game.next_frame().unwrap();
            frame.pixels().to_vec()
        });
        let cutting = loop {
            if let Some(cutting) = server.view(size, focal(size[1])) {
                break cutting;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let label = Label {
            id: 1,
            time: 0.0,
            captured_at: 0.0,
            image: cutting.image,
            yaw: 0.0,
            pitch: 0.0,
            armed: false,
            ready: false,
            truth: None,
        };
        engine.wait_for_room().unwrap();
        let drawn = engine.draw(Shown { picture, cut: Some(Cut { cutting, label }) }).unwrap().unwrap();
        engine.await_image(drawn, false);
        (bot.join().unwrap(), cutting, read(graphics, &screen.texture))
    }

    #[test]
    #[ignore = "carte graphique"]
    fn the_bot_sees_the_very_pixels_of_the_game() {
        let (_alone, graphics) = open_card();
        // Une largeur dont les lignes ne sont pas alignées, et un écran de taille impaire.
        for (size, side) in [([1280, 720], 384), ([1281, 721], 251)] {
            let (pixels, View { origin, region, .. }, screen) = received(&graphics, size, Vision::square(side));
            let row = |y: u32| {
                let start = 4 * ((origin[1] + y) * size[0] + origin[0]) as usize;
                screen[start..][..4 * region[0] as usize].as_chunks::<4>().0
            };
            let expected: Vec<u8> = (0..region[1]).flat_map(row).flat_map(|pixel| &pixel[..3]).copied().collect();
            assert!(expected.iter().any(|byte| *byte != expected[0]), "l'image est vide");
            assert!(pixels == expected, "les pixels de {size:?} diffèrent");
        }
    }

    #[test]
    #[ignore = "carte graphique"]
    fn a_coarser_image_is_the_mean_light_of_the_screen() {
        const LIGHT: fn(u8) -> f64 = |byte| {
            let value = f64::from(byte) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        let (_alone, graphics) = open_card();
        // Réduite d'un facteur entier, puis d'un facteur qui coupe des pixels en deux.
        for (vision, expected) in [(Vision::whole(320, 180), [320, 180]), (Vision::whole(500, 500), [500, 281])] {
            let size = [1280, 720];
            let (pixels, View { image, .. }, screen) = received(&graphics, size, vision);
            let (width, height) = (image.width as usize, image.height as usize);
            assert_eq!([image.width, image.height], expected);
            let light: Vec<f64> = screen.iter().map(|byte| LIGHT(*byte)).collect();
            let (step_x, step_y) = (1280.0 / width as f64, 720.0 / height as f64);
            for (x, y) in [(0, 0), (width / 2, height / 2), (width * 3 / 4, height * 7 / 8), (width - 1, height - 1)] {
                for color in 0..3 {
                    let (left, top) = (x as f64 * step_x, y as f64 * step_y);
                    let mut sum = 0.0;
                    for row in top as usize..((top + step_y).ceil() as usize).min(720) {
                        let tall = (top + step_y).min(row as f64 + 1.0) - top.max(row as f64);
                        for column in left as usize..((left + step_x).ceil() as usize).min(1280) {
                            let wide = (left + step_x).min(column as f64 + 1.0) - left.max(column as f64);
                            sum += light[4 * (row * 1280 + column) + color] * wide * tall;
                        }
                    }
                    let mean = sum / (step_x * step_y);
                    let byte = if mean <= 0.0031308 { mean * 12.92 } else { 1.055 * mean.powf(1.0 / 2.4) - 0.055 };
                    let got = f64::from(pixels[3 * (y * width + x) + color]);
                    assert!((got - byte * 255.0).abs() <= 1.0, "({x}, {y}) : {got} au lieu de {}", byte * 255.0);
                }
            }
        }
    }

    #[test]
    #[ignore = "carte graphique"]
    fn the_player_sees_the_same_image_under_the_hud() {
        let (_alone, graphics) = open_card();
        let size = [1280, 720];
        let (mut engine, _) = open(&graphics, size);
        let game = drawn(&mut engine, &picture(Stage::Range));
        let (before, after) = (read(&graphics, &game.texture), painted(&graphics, &game, 1.0, &busy()));
        let mut canvas = Canvas::new(hud::scale(size, 1.0));
        hud::compose(&mut canvas, size, &busy());
        let covered = |x: f32, y: f32| {
            canvas.shapes.iter().any(|Shape { frame: [left, top, width, height], .. }| {
                (*left..left + width).contains(&x) && (*top..top + height).contains(&y)
            })
        };
        let mut changed = 0;
        for (index, (before, after)) in before.as_chunks::<4>().0.iter().zip(after.as_chunks::<4>().0).enumerate() {
            let (x, y) = ((index % 1280) as f32 + 0.5, (index / 1280) as f32 + 0.5);
            if covered(x, y) {
                changed += u32::from(before != after);
            } else {
                let same = before.iter().zip(after).all(|(before, after)| before.abs_diff(*after) <= 1);
                assert!(same, "le pixel ({x}, {y}) a changé : {before:?} puis {after:?}");
            }
        }
        assert!(changed > 5000, "le HUD ne se voit pas : {changed} pixels");
    }

    #[test]
    #[ignore = "carte graphique"]
    fn the_screen_shows_a_slow_gradient_without_its_bands() {
        let (_alone, graphics) = open_card();
        // Des marches de ces largeurs, en pixels : celles du ciel.
        for band in [12.0, 25.0, 40.0] {
            let sky = |y: f64| 120.3 + y / band;
            let game = made(&graphics, [512, 1080], |_, y| sky(f64::from(y)).round() as u8);
            let screen = shown(&graphics, &game, &Canvas::new(1.0));
            // Deux lignes ensemble : l'œil fait la moyenne de la trame. Loin des bords, où il manque des voisins.
            for (index, rows) in screen.chunks(2 * 4 * 512).enumerate().skip(50).take(440) {
                let mean = rows.iter().step_by(4).map(|level| f64::from(*level)).sum::<f64>() / 1024.0;
                let gap = mean - sky(2.0 * index as f64 + 0.5);
                assert!(gap.abs() < 0.2, "marches de {band} pixels, ligne {} : {gap} niveau d'écart", 2 * index);
            }
        }
    }

    #[test]
    #[ignore = "carte graphique"]
    fn the_screen_leaves_flat_colors_edges_and_details_alone() {
        let (_alone, graphics) = open_card();
        // Un aplat, un autre à côté, puis un détail qui ne dépasse que de deux niveaux.
        let game = made(&graphics, [384, 1080], |x, y| match x / 128 {
            0 => 100,
            1 => 140,
            _ => 140 + 2 * ((x + y) % 2) as u8,
        });
        assert!(shown(&graphics, &game, &Canvas::new(1.0)) == read(&graphics, &game.texture));
    }

    #[test]
    #[ignore = "carte graphique"]
    fn a_window_that_changes_size_is_drawn_whole_at_once() {
        let (_alone, graphics) = open_card();
        let (mut engine, _) = open(&graphics, [1280, 720]);
        let picture = picture(Stage::Range);
        drawn(&mut engine, &picture);
        for size in [[1920, 1080], [641, 359], [1280, 1440]] {
            engine.resize(size);
            engine.wait_for_room().unwrap();
            let resized = engine.draw(Shown { picture: picture.clone(), cut: None }).unwrap().unwrap();
            assert_eq!(resized.screen.size(), size);
            let pixels = read(&graphics, &resized.screen.texture);
            engine.await_image(resized, false);
            let (mut other, _) = open(&graphics, size);
            let expected = read(&graphics, &drawn(&mut other, &picture).texture);
            assert!(pixels == expected, "à {size:?}, l'image n'est pas celle d'une fenêtre née à cette taille");
        }
        assert!(engine.draw(Shown { picture, cut: None }).is_ok(), "la carte graphique a refusé une image");
    }
}
