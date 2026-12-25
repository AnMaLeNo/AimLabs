//! Des planches de la scène, pour la regarder : c'est à l'œil qu'on voit une texture à l'envers ou un os oublié.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example sheet -- agents planche.png [jett sage …]
//! ```

#[path = "support/mod.rs"]
mod support;

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::Held;
use aimlabs_core::hit::Zone;
use aimlabs_core::settings::{Act, ArenaSettings, DEGREES_PER_COUNT, Loadout, Settings, Stage};
use aimlabs_core::sim::{View, Wall};
use aimlabs_core::view::angles_of;
use aimlabs_scene::{Figure, Gesture, Hands, Look, Picture, Pose, Studio, StudioImage, StudioScene};
use bevy::math::UVec2;
use glam::{Quat, Vec2, Vec3};
use image::{Rgba, RgbaImage, imageops};
use support::Camera;
use support::play::Play;

const USAGE: &str =
    "sheet agents|faces|backs|hands|neutral|arms|gestures|stages|weapons|studio|distances|view FICHIER [NOMS…]";

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (kind, file) = arguments.next().zip(arguments.next()).expect(USAGE);
    let names: Vec<String> = arguments.collect();
    let catalog = Catalog::open(support::ASSETS).expect("le catalogue du dépôt");
    let agents: Vec<String> =
        catalog.agents.keys().filter(|id| names.is_empty() || names.contains(id)).cloned().collect();
    let image = match kind.as_str() {
        "agents" => figures(catalog, &agents, Pose::Idle, UVec2::new(360, 640), [2.4, 1.15, 1.1]),
        "hands" => figures(catalog, &agents, Pose::Idle, UVec2::new(720, 720), [1.1, 1.3, 1.2]),
        "neutral" => figures(catalog, &agents, Pose::Neutral, UVec2::new(360, 640), [2.4, 1.15, 1.1]),
        "faces" => figures(catalog, &agents, Pose::Neutral, UVec2::new(480, 480), [0.75, 1.93, 1.93]),
        "backs" => figures(catalog, &agents, Pose::Neutral, UVec2::new(360, 640), [-2.4, 1.6, 1.1]),
        "arms" => arms(catalog, &agents),
        "gestures" => gestures(catalog, &names),
        "stages" => stages(catalog),
        "weapons" => weapons(catalog),
        "studio" => studio(catalog),
        "distances" => distances(catalog, &agents),
        "view" => player(catalog, &names),
        _ => panic!("{USAGE}"),
    };
    image.save(&file).expect("un fichier où écrire");
}

/// Un personnage par case, vu à `distance` mètres, l'œil et ce qu'il regarde à ces hauteurs.
fn figures(
    catalog: Catalog,
    agents: &[String],
    pose: Pose,
    tile: UVec2,
    [distance, eye, target]: [f32; 3],
) -> RgbaImage {
    let mut camera = Camera::new(catalog, tile);
    let tiles: Vec<RgbaImage> = agents
        .iter()
        .map(|agent| {
            let eye = Vec3::new(0.25 * distance, eye, distance);
            let picture = Picture {
                now: 1.0,
                view: view(eye, Vec3::Y * target, 50.0),
                figures: vec![figure(agent, Vec3::ZERO, pose)],
                ..Picture::default()
            };
            camera.shoot_when_ready(&picture)
        })
        .collect();
    grid(&tiles, 8)
}

/// Les bras de chacun, tenant le Vandal, puis l'examinant.
fn arms(catalog: Catalog, agents: &[String]) -> RgbaImage {
    let mut camera = Camera::new(catalog, UVec2::new(640, 360));
    let mut tiles = Vec::new();
    for (gesture, since) in [(Gesture::Idle, 0.0), (Gesture::Inspect, 1.7)] {
        for agent in agents {
            let hands = Hands { agent: agent.clone(), weapon: "vandal".into(), gesture, since: 0.0 };
            tiles.push(camera.shoot_when_ready(&Picture { now: since, hands: Some(hands), ..Picture::default() }));
        }
    }
    grid(&tiles, 6)
}

/// Une arme par ligne : au repos, puis à plusieurs moments de chacun de ses gestes.
fn gestures(catalog: Catalog, names: &[String]) -> RgbaImage {
    let weapons =
        catalog.weapons.iter().filter(|(id, weapon)| weapon.held.is_some() && (names.is_empty() || names.contains(id)));
    let weapons: Vec<(String, Held)> =
        weapons.filter_map(|(id, weapon)| Some((id.clone(), weapon.held.clone()?))).collect();
    let mut camera = Camera::new(catalog, UVec2::new(480, 270));
    let mut tiles = Vec::new();
    for (weapon, held) in &weapons {
        let mut shoot = |gesture, since: f32| {
            let hands = Hands { agent: "jett".into(), weapon: weapon.clone(), gesture, since: 0.0 };
            let picture = Picture { now: since.into(), hands: Some(hands), ..Picture::default() };
            tiles.push(camera.shoot_when_ready(&picture));
        };
        shoot(Gesture::Idle, 0.0);
        let reload = held.reload.as_ref().map_or(0.0, |motion| motion.seconds);
        let moments = [
            (Gesture::Equip, held.equip.seconds, &[0.0, 0.4][..]),
            (Gesture::Fire, held.fire[0].seconds, &[0.0, 0.15, 0.5]),
            (Gesture::Reload, reload, &[0.15, 0.4, 0.7]),
            (Gesture::Inspect, held.inspect.seconds, &[0.25, 0.45, 0.7]),
        ];
        for (gesture, seconds, parts) in moments {
            parts.iter().for_each(|part| shoot(gesture, part * seconds));
        }
    }
    grid(&tiles, 6)
}

/// Une image entière du stand, telle que la voit le joueur : bras, arme, personnage visé.
fn player(catalog: Catalog, names: &[String]) -> RgbaImage {
    let name = |index: usize, default: &str| names.get(index).cloned().unwrap_or_else(|| default.into());
    let mut camera = Camera::new(catalog, UVec2::new(2560, 1440));
    camera.shoot_when_ready(&Picture {
        hands: Some(Hands { agent: name(0, "jett"), weapon: name(1, "vandal"), gesture: Gesture::Idle, since: 0.0 }),
        figures: vec![figure(&name(2, "sage"), Vec3::new(-0.8, 0.0, -5.0), Pose::Neutral)],
        ..Picture::default()
    })
}

/// Le milieu d'une image de 2560×1440, un personnage à 5, 15, 30 et 60 m : ce qu'en voit un programme de visée.
fn distances(catalog: Catalog, agents: &[String]) -> RgbaImage {
    const SIDE: u32 = 384;
    let size = UVec2::new(2560, 1440);
    let mut camera = Camera::new(catalog, size);
    let mut tiles = Vec::new();
    for agent in agents.iter().take(6) {
        for distance in [5.0, 15.0, 30.0, 60.0] {
            let mut picture =
                Picture { figures: vec![figure(agent, Vec3::Z * -distance, Pose::Neutral)], ..Picture::default() };
            picture.view.pitch = (0.3_f32 / distance).atan();
            let image = camera.shoot_when_ready(&picture);
            let corner = (size - SIDE) / 2;
            tiles.push(imageops::crop_imm(&image, corner.x, corner.y, SIDE, SIDE).to_image());
        }
    }
    grid(&tiles, 4)
}

/// Des images du studio, chacune au-dessus de ses zones : la tête en rouge, les bras en bleu, le corps en gris, plus ou moins
/// clairs selon le personnage.
fn studio(catalog: Catalog) -> RgbaImage {
    const SIDE: u32 = 256;
    let agents: Vec<String> = catalog.agents.keys().cloned().collect();
    let scenes: Vec<StudioScene> = (0..12_u8)
        .map(|index| {
            let part = f32::from(index) / 12.0;
            let agent = |shift: usize| &agents[(usize::from(index) * 5 + shift) % agents.len()];
            let near = Vec3::new(0.2 - part, 0.0, -3.0 - 20.0 * part);
            let mut walls = vec![Wall { center: near + Vec3::new(1.3, 1.0, 0.9), size: Vec3::new(1.8, 2.0, 0.3) }];
            walls.truncate(usize::from(index % 2));
            let mut look = Look::default();
            look.toward_sun = Quat::from_rotation_y(part * 6.0) * look.toward_sun;
            look.sun *= 0.4 + part;
            look.ground.light = look.ground.light.lerp(Vec3::new(0.3, 0.2, 0.1), part);
            look.fog = 0.02 * part;
            let mut figures = vec![
                figure(agent(0), near, if index % 3 == 0 { Pose::Idle } else { Pose::Neutral }),
                figure(agent(1), near + Vec3::new(-0.9, 0.0, -2.0), Pose::Neutral),
            ];
            figures[1].yaw = 1.5;
            // Au moment où l'arme qu'on examine passe devant le milieu de l'écran.
            let hands =
                Hands { agent: agent(2).clone(), weapon: "vandal".into(), gesture: Gesture::Inspect, since: -0.7 };
            StudioScene {
                now: 1.0,
                eye: Vec3::new(0.0, 1.65, 0.0),
                yaw: 0.03,
                pitch: -0.1,
                focal: (100.0 * -near.z).min(700.0),
                center: Vec2::ZERO,
                figures,
                walls,
                hands: (index % 4 == 3).then_some(hands),
                strikes: 0,
                look,
            }
        })
        .collect();
    let images = Studio::open(catalog, SIDE).expect("un studio").render(&scenes).expect("des images");
    let color = |image: &StudioImage, pixel: usize| {
        let Some((zone, figure)) = image.at(pixel) else { return Rgba([20, 22, 26, 255]) };
        let [red, green, blue] = match zone {
            Zone::Head => [255, 82, 64],
            Zone::Arm => [90, 166, 255],
            Zone::Body => [200, 194, 184],
        };
        let shade = |channel: u16| (channel * (10 - 3 * figure as u16) / 10) as u8;
        Rgba([shade(red), shade(green), shade(blue), 255])
    };
    let tiles: Vec<[RgbaImage; 2]> = images
        .iter()
        .map(|image| {
            let pixel = |x: u32, y: u32| (y * SIDE + x) as usize;
            let shown = RgbaImage::from_fn(SIDE, SIDE, |x, y| {
                let [red, green, blue] = image.rgb.as_chunks::<3>().0[pixel(x, y)];
                Rgba([red, green, blue, 255])
            });
            [shown, RgbaImage::from_fn(SIDE, SIDE, |x, y| color(image, pixel(x, y)))]
        })
        .collect();
    let rows = tiles.chunks(6).flat_map(|row| [0, 1].map(|kind| row.iter().map(move |tile| tile[kind].clone())));
    grid(&rows.flatten().collect::<Vec<_>>(), 6)
}

/// Les armes au sol de la vitrine, vues d'au-dessus.
fn weapons(catalog: Catalog) -> RgbaImage {
    let mut camera = Camera::new(catalog, UVec2::new(640, 480));
    let tiles: Vec<RgbaImage> = (0..8)
        .map(|index| {
            let target = Vec3::new((index as f32 - 3.5) * 3.3, 0.0, -6.0);
            let view = view(target + Vec3::new(0.0, 2.6, 1.6), target, 60.0);
            camera.shoot_when_ready(&Picture { view, stage: Stage::Showcase, ..Picture::default() })
        })
        .collect();
    grid(&tiles, 4)
}

/// Les trois terrains, et ce qu'un tir y change.
fn stages(catalog: Catalog) -> RgbaImage {
    let mut camera = Camera::new(catalog.clone(), UVec2::new(1280, 720));
    let mut tiles = Vec::new();
    let loadout = Loadout { agent: "jett".into(), weapon: "vandal".into() };
    let settings = |stage| Settings { stage, loadout: loadout.clone(), ..Settings::default() };

    let mut play = Play::new(&catalog, settings(Stage::Range), &["jett"]);
    tiles.push(camera.shoot_when_ready(&play.step(1.5, Vec2::ZERO, false)));
    // Vise le corps, tire, et regarde la suite.
    let aim = |play: &Play, height: f32| {
        let (yaw, pitch) = play.sim.view().angles_to(play.sim.targets()[0].position + Vec3::Y * height);
        let view = play.sim.view();
        -Vec2::new(yaw - view.yaw, pitch - view.pitch).map(f32::to_degrees) / DEGREES_PER_COUNT
    };
    for (after, fire) in [(0.0, true), (0.03, false), (0.06, false)] {
        let mouse = if fire { aim(&play, 1.5) } else { Vec2::ZERO };
        tiles.push(camera.shoot(&play.step(after, mouse, fire)));
    }
    let mouse = aim(&play, 1.95);
    camera.shoot(&play.step(0.3, mouse, false));
    let mouse = aim(&play, 1.95);
    play.step(0.0, mouse, true);
    for after in [0.1, 0.12, 0.2, 1.4] {
        tiles.push(camera.shoot(&play.step(after, Vec2::ZERO, false)));
    }

    let arena = ArenaSettings { acts: vec![Act::Cross], seed: Some(4), ..ArenaSettings::default() };
    let mut play = Play::new(&catalog, Settings { arena, ..settings(Stage::Arena) }, &["jett"]);
    let visible = |play: &Play| play.sim.targets()[0].position.x.abs();
    let mut picture = play.step(0.5, Vec2::ZERO, false);
    while !(2.0..3.0).contains(&visible(&play)) {
        picture = play.step(0.01, Vec2::ZERO, false);
    }
    tiles.push(camera.shoot_when_ready(&picture));
    for shot in 0..12 {
        camera.shoot(&play.step(0.15, Vec2::new(60.0 - 10.0 * shot as f32, 5.0), true));
    }
    tiles.push(camera.shoot(&play.step(0.15, Vec2::ZERO, true)));

    let mut play = Play::new(&catalog, settings(Stage::Showcase), &[]);
    tiles.push(camera.shoot_when_ready(&play.step(2.0, Vec2::new(0.0, 100.0), false)));
    tiles.push(camera.shoot(&play.step(2.0, Vec2::new(500.0, -100.0), false)));
    grid(&tiles, 3)
}

fn view(eye: Vec3, target: Vec3, vertical_degrees: f32) -> View {
    let (yaw, pitch) = angles_of(target - eye);
    View { eye, yaw, pitch, vertical_fov: vertical_degrees.to_radians() }
}

fn figure(agent: &str, position: Vec3, pose: Pose) -> Figure {
    Figure { agent: agent.into(), position, yaw: 0.0, shown: true, pose, tilt: 0.0, sink: 0.0, since_hit: None }
}

fn grid(tiles: &[RgbaImage], columns: u32) -> RgbaImage {
    let [width, height] = tiles.first().map_or([1, 1], |tile| [tile.width(), tile.height()]);
    let columns = columns.min(tiles.len() as u32).max(1);
    let mut sheet = RgbaImage::new(width * columns, height * (tiles.len() as u32).div_ceil(columns));
    for (index, tile) in (0..).zip(tiles) {
        imageops::replace(&mut sheet, tile, (index % columns * width).into(), (index / columns * height).into());
    }
    sheet
}
