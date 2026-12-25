//! La promesse du jeu : ce qu'on voit est ce qu'on touche. Chaque pixel du studio dit ce que rencontrerait une balle tirée
//! vers lui, et la simulation dit la même chose.

use std::collections::HashMap;

use aimlabs_assets::Catalog;
use aimlabs_core::hit::Zone;
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::Wall;
use aimlabs_scene::{Figure, Gesture, Hands, Look, Pose, Studio, StudioImage, StudioScene};
use glam::{EulerRot, Quat, Vec2, Vec3};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");
const SIDE: u32 = 256;

fn figure(agent: &str, position: Vec3, yaw: f32) -> Figure {
    Figure {
        agent: agent.into(),
        position,
        yaw,
        shown: true,
        pose: Pose::Neutral,
        tilt: 0.0,
        sink: 0.0,
        since_hit: None,
    }
}

/// Ce que rencontre d'abord un rayon : le numéro du personnage et la partie du corps, ou rien.
fn touched(scene: &StudioScene, shapes: &HashMap<String, Shape>, way: Vec3) -> Option<(Zone, usize)> {
    let mut nearest = if way.y < 0.0 { -scene.eye.y / way.y } else { f32::INFINITY };
    for wall in &scene.walls {
        let sides = [-1.0, 1.0].map(|side| (wall.center + side * wall.size / 2.0 - scene.eye) / way);
        let (enter, leave) = (sides[0].min(sides[1]).max_element(), sides[0].max(sides[1]).min_element());
        if enter > 0.0 && enter <= leave {
            nearest = nearest.min(enter);
        }
    }
    let mut found = None;
    for (number, figure) in scene.figures.iter().enumerate() {
        let turn = Quat::from_rotation_y(-figure.yaw);
        let hit = shapes[&figure.agent].ray(turn * (scene.eye - figure.position), turn * way);
        if let Some((distance, zone)) = hit.filter(|(distance, _)| *distance < nearest) {
            (nearest, found) = (distance, Some((zone, number)));
        }
    }
    found
}

/// Les pixels où l'image et les rayons ne disent pas la même chose, sans compter ceux dont un voisin dit ce que dit le
/// rayon : au bord d'une forme, un rayon et un pixel peuvent tomber de part et d'autre.
fn disagreements(scene: &StudioScene, shapes: &HashMap<String, Shape>, image: &StudioImage) -> (usize, usize) {
    let rotation = Quat::from_euler(EulerRot::YXZ, scene.yaw, scene.pitch, 0.0);
    let (mut wrong, mut seen) = (0, 0);
    for y in 0..SIDE as i32 {
        for x in 0..SIDE as i32 {
            let [right, down] = [x, y].map(|at| at as f32 + 0.5 - SIDE as f32 / 2.0);
            let way = Vec3::new(scene.center.x + right, -scene.center.y - down, -scene.focal);
            let expected = touched(scene, shapes, rotation * way);
            seen += usize::from(expected.is_some());
            let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let mut inside = around.filter(|(x, y)| (0..SIDE as i32).contains(x) && (0..SIDE as i32).contains(y));
            wrong += usize::from(!inside.any(|(x, y)| image.at((y * SIDE as i32 + x) as usize) == expected));
        }
    }
    (wrong, seen)
}

#[test]
#[ignore = "carte graphique"]
fn every_pixel_shows_what_a_bullet_would_hit() {
    let catalog = Catalog::open(ASSETS).unwrap();
    let agents: Vec<String> = catalog.agents.keys().cloned().collect();
    let shapes: HashMap<String, Shape> = agents
        .iter()
        .map(|id| {
            let shape = catalog.shape(id).unwrap();
            (id.clone(), Shape::new(&shape.positions, &shape.triangles, &shape.zones))
        })
        .collect();
    let eye = Vec3::new(0.0, 1.65, 0.0);
    let scenes: Vec<StudioScene> = (0..agents.len())
        .map(|index| {
            let other = &agents[(index + 7) % agents.len()];
            let near = Vec3::new(0.3, 0.0, -4.0 - 0.7 * index as f32);
            let turned = index as f32 * 0.9;
            StudioScene {
                now: 0.0,
                eye,
                yaw: 0.05,
                pitch: -0.1,
                focal: 60.0 * -near.z,
                center: Vec2::new(40.0, -25.0) * (index % 3) as f32,
                figures: vec![
                    figure(other, near + Vec3::new(-0.7, 0.0, -1.0), -turned),
                    figure(&agents[index], near, turned),
                ],
                walls: vec![Wall { center: near + Vec3::new(1.2, 0.8, 0.8), size: Vec3::new(1.6, 1.6, 0.3) }],
                hands: None,
                strikes: 0,
                look: Look::default(),
            }
        })
        .collect();
    let images = Studio::open(catalog, SIDE).unwrap().render(&scenes).unwrap();
    for (scene, image) in scenes.iter().zip(&images) {
        let (wrong, seen) = disagreements(scene, &shapes, image);
        println!("{} : {wrong} pixels en désaccord sur {seen}", scene.figures[1].agent);
        assert!(seen > 2000, "{} : le test ne prouve rien", scene.figures[1].agent);
        assert!(wrong * 1000 < seen, "{} : {wrong} pixels sur {seen}", scene.figures[1].agent);
    }
}

/// Là où il dit qu'on voit les mains, elles changent l'image ; ailleurs, elles n'y changent rien.
#[test]
#[ignore = "carte graphique"]
fn the_studio_knows_where_the_hands_are() {
    let hands = |weapon: &str, gesture| Hands { agent: "vyse".into(), weapon: weapon.into(), gesture, since: -0.6 };
    let scene = |hands, center| StudioScene {
        now: 0.0,
        eye: Vec3::new(0.0, 1.65, 0.0),
        yaw: 0.0,
        pitch: -0.1,
        focal: 312.7,
        center,
        figures: vec![figure("sage", Vec3::new(0.9, 0.0, -3.0), 0.3)],
        walls: vec![Wall { center: Vec3::new(-1.0, 1.0, -6.0), size: Vec3::new(1.6, 2.0, 0.3) }],
        hands,
        strikes: 0,
        look: Look::default(),
    };
    let held = [("vandal", Gesture::Idle), ("melee", Gesture::Inspect), ("operator", Gesture::Reload)];
    // Un écran de 480 lignes : son milieu, et son coin en bas à droite.
    let views = held.iter().flat_map(|held| [(held, Vec2::ZERO), (held, Vec2::splat(112.0))]);
    let scenes: Vec<StudioScene> = views
        .flat_map(|((weapon, gesture), center)| [scene(Some(hands(weapon, *gesture)), center), scene(None, center)])
        .collect();
    let images = Studio::open(Catalog::open(ASSETS).unwrap(), SIDE).unwrap().render(&scenes).unwrap();
    let mut seen = 0;
    for (scene, [with, without]) in scenes.as_chunks::<2>().0.iter().zip(images.as_chunks::<2>().0) {
        let (side, weapon) = (SIDE as i32, &scene[0].hands.as_ref().unwrap().weapon);
        let (mut on_hands, mut unchanged, mut elsewhere, mut changed) = (0, 0, 0, 0);
        for (x, y) in (0..side * side).map(|pixel| (pixel % side, pixel / side)) {
            let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let inside = around.filter(|(x, y)| (0..side).contains(x) && (0..side).contains(y));
            let hands = inside.map(|(x, y)| with.shows_hands((y * side + x) as usize));
            let (count, all) = hands.fold((0, 0), |(count, all), hands| (count + usize::from(hands), all + 1));
            let colors = [with, without].map(|image| image.rgb.as_chunks::<3>().0[(y * side + x) as usize]);
            // Au bord, un pixel mélange les deux.
            if count == all {
                on_hands += 1;
                unchanged += usize::from(colors[0] == colors[1]);
            } else if count == 0 {
                elsewhere += 1;
                changed += usize::from(colors[0] != colors[1]);
            }
        }
        println!(
            "{weapon} en {} : {unchanged} pixels inchangés sur {on_hands}, {changed} changés ailleurs",
            scene[0].center
        );
        assert!(unchanged * 100 <= on_hands && changed * 1000 <= elsewhere, "{weapon} : {unchanged}, {changed}");
        assert!((0..without.zones.len()).all(|pixel| !without.shows_hands(pixel)), "des mains sans personne");
        seen += on_hands;
    }
    assert!(seen > 50_000, "le test ne prouve rien");
}
