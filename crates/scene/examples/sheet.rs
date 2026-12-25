//! Des planches de la scène, pour la regarder : c'est à l'œil qu'on voit une texture à l'envers ou un os oublié.
//!
//! ```sh
//! cargo run --release -p aimlabs-scene --example sheet -- agents planche.png [jett sage …]
//! ```

#[path = "support/mod.rs"]
mod support;

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::Held;
use aimlabs_core::sim::View;
use aimlabs_core::view::angles_of;
use aimlabs_scene::{Figure, Gesture, Hands, Picture, Pose};
use bevy::math::UVec2;
use glam::Vec3;
use image::{RgbaImage, imageops};
use support::Camera;

const USAGE: &str = "sheet agents|faces|neutral|gestures FICHIER [NOMS…]";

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
