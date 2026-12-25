//! Des planches de la scène, pour la regarder : c'est à l'œil qu'on voit une texture à l'envers ou un os oublié.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example sheet -- agents planche.png [jett sage …]
//! ```

#[path = "support/mod.rs"]
mod support;

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::Held;
use aimlabs_core::settings::{Act, ArenaSettings, DEGREES_PER_COUNT, Loadout, Settings, Stage};
use aimlabs_core::sim::View;
use aimlabs_core::view::angles_of;
use aimlabs_scene::{Figure, Gesture, Hands, Picture, Pose};
use bevy::math::UVec2;
use glam::{Vec2, Vec3};
use image::{RgbaImage, imageops};
use support::Camera;
use support::play::Play;

const USAGE: &str = "sheet agents|faces|neutral|gestures|stages|weapons FICHIER [NOMS…]";

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (kind, file) = arguments.next().zip(arguments.next()).expect(USAGE);
    let names: Vec<String> = arguments.collect();
    let catalog = Catalog::open(support::ASSETS).expect("le catalogue du dépôt");
    let agents: Vec<String> =
        catalog.agents.keys().filter(|id| names.is_empty() || names.contains(id)).cloned().collect();
    let image = match kind.as_str() {
        "agents" => figures(catalog, &agents, Pose::Idle, UVec2::new(360, 640), [2.4, 1.15, 1.1]),
        "neutral" => figures(catalog, &agents, Pose::Neutral, UVec2::new(360, 640), [2.4, 1.15, 1.1]),
        "faces" => figures(catalog, &agents, Pose::Neutral, UVec2::new(480, 480), [0.75, 1.93, 1.93]),
        "gestures" => gestures(catalog, &names),
        "stages" => stages(catalog),
        "weapons" => weapons(catalog),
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
