//! L'image du jeu, dessinée pour de vrai.

#[path = "../examples/support/mod.rs"]
mod support;

use std::path::Path;
use std::time::Instant;

use aimlabs_assets::Catalog;
use aimlabs_core::settings::Stage;
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{View, Wall};
use aimlabs_core::view::focal;
use aimlabs_scene::{Figure, Gesture, Hands, Look, Picture, Pose, Readiness, Scene, ShotTrace, Studio, StudioScene};
use bevy::math::UVec2;
use glam::{EulerRot, IVec2, Quat, Vec2, Vec3, Vec3Swizzles};
use image::{Rgba, RgbaImage};
use support::Camera;

fn catalog() -> Catalog {
    Catalog::open(support::ASSETS).expect("le catalogue du dépôt")
}

fn figure(agent: &str, position: Vec3, pose: Pose) -> Figure {
    Figure { agent: agent.into(), position, yaw: 0.0, shown: true, pose, tilt: 0.0, sink: 0.0, since_hit: None }
}

fn readiness(camera: &Camera) -> Readiness {
    camera.app.world().resource::<Scene>().readiness()
}

/// Part des pixels qui diffèrent nettement d'une image à l'autre.
fn difference(a: &RgbaImage, b: &RgbaImage) -> f32 {
    let far = |(a, b): (&Rgba<u8>, &Rgba<u8>)| (0..3).any(|channel| a.0[channel].abs_diff(b.0[channel]) > 24);
    a.pixels().zip(b.pixels()).filter(|pair| far(*pair)).count() as f32 / a.pixels().len() as f32
}

#[test]
#[ignore = "carte graphique"]
fn the_image_has_the_size_asked_for_and_shows_the_sky_over_the_ground() {
    let _alone = support::alone();
    let mut camera = Camera::new(Catalog::default(), UVec2::new(320, 180));
    let image = camera.shoot(&Picture::default());
    assert_eq!(image.dimensions(), (320, 180));
    let (above, below) = (image.get_pixel(160, 10), image.get_pixel(100, 170));
    assert!(above[2] > above[0] && above[2] > 120, "le ciel est bleu : {above:?}");
    assert!(below[0].abs_diff(below[2]) < 40 && below[0] < 130, "le sol est gris : {below:?}");
    camera.resize(UVec2::new(500, 300));
    assert_eq!(camera.shoot(&Picture::default()).dimensions(), (500, 300));
}

/// Une carte graphique interpole à sa façon : sur une Radeon, un sol fait d'un seul grand carré était en escalier.
#[test]
#[ignore = "carte graphique"]
fn every_tile_of_the_ground_is_where_a_ray_meets_it() {
    let _alone = support::alone();
    let size = UVec2::new(1280, 720);
    let mut picture = Picture::default();
    picture.view = View { eye: Vec3::new(3.3, 1.65, -7.1), yaw: 0.7, pitch: -0.45, ..picture.view };
    let image = Camera::new(Catalog::default(), size).shoot(&picture);
    let half_height = (picture.view.vertical_fov / 2.0).tan();
    // Où un rayon rencontre le sol, en cases.
    let tile = |x: f32, y: f32| {
        let [width, height] = size.as_vec2().to_array();
        let across = (2.0 * x / width - 1.0) * half_height * width / height;
        let way = picture.view.rotation() * Vec3::new(across, (1.0 - 2.0 * y / height) * half_height, -1.0);
        let ground = picture.view.eye - way * (picture.view.eye.y / way.y);
        (way.y < 0.0).then_some(ground.xz() / 2.0)
    };
    // Les clartés vues sur les cases d'une couleur, sur celles de l'autre, et sur les lignes entre elles.
    let mut seen: [Vec<u8>; 3] = Default::default();
    for (x, y, pixel) in image.enumerate_pixels() {
        let (x, y) = (x as f32, y as f32);
        let corners = [(x, y), (x + 1.0, y), (x, y + 1.0), (x + 1.0, y + 1.0)].map(|(x, y)| {
            let place = tile(x, y).filter(|place| place.distance(picture.view.eye.xz() / 2.0) < 6.0)?;
            let gaps = (place - place.round()).abs();
            let axis = gaps.min_position();
            // Dans une ligne, ou dans une case ; à un cheveu du bord, on ne se prononce pas.
            match gaps[axis] {
                gap if gap < 0.007 => Some((2, axis, place.round()[axis] as i32, 0)),
                gap if gap > 0.008 => {
                    let IVec2 { x, y } = place.floor().as_ivec2();
                    Some(((x + y).rem_euclid(2) as usize, 0, x, y))
                }
                _ => None,
            }
        });
        // Le pixel est tout entier dans cette case ou dans cette ligne.
        if let [Some(first), ..] = corners
            && corners.iter().all(|corner| *corner == Some(first))
        {
            seen[first.0].push(pixel[1]);
        }
    }
    let [dark, light, lines] = seen.map(|mut kind| {
        kind.sort_unstable();
        assert!(kind.len() > 1000, "le test ne prouve rien");
        (kind[0], kind[kind.len() - 1])
    });
    let (dark, light) = if dark.0 < light.0 { (dark, light) } else { (light, dark) };
    assert!(dark.1 < light.0 && light.1 < lines.0, "sombres {dark:?}, claires {light:?}, lignes {lines:?}");
}

#[test]
#[ignore = "carte graphique"]
fn a_mannequin_stands_in_while_a_model_loads() {
    let _alone = support::alone();
    let mut camera = Camera::new(catalog(), UVec2::new(320, 180));
    let empty = camera.shoot(&Picture::default());
    let near = Vec3::new(0.0, 0.0, -3.0);
    let picture = Picture { figures: vec![figure("jett", near, Pose::Neutral)], ..Picture::default() };
    let waiting = camera.shoot(&picture);
    assert_eq!(readiness(&camera), Readiness::Loading(1), "l'image n'a pas attendu le modèle");
    assert!(difference(&waiting, &empty) > 0.01, "quelqu'un tient sa place");
    let ready = camera.shoot_when_ready(&picture);
    assert!(difference(&ready, &waiting) > 0.01, "puis le voilà");
    let gone = Picture { stage: Stage::Showcase, ..Picture::default() };
    camera.shoot(&gone);
    assert!(matches!(readiness(&camera), Readiness::Loading(_)));
    camera.shoot(&picture);
    assert_eq!(readiness(&camera), Readiness::Ready, "ce qu'on ne regarde plus n'est plus attendu");
    let unknown = Picture { figures: vec![figure("personne", near, Pose::Neutral)], ..picture };
    assert!(difference(&camera.shoot_when_ready(&unknown), &waiting) < 0.001, "un inconnu reste un mannequin");
    let reasons = Readiness::Impossible(vec!["Personnage inconnu : « personne ».".into()]);
    assert_eq!(readiness(&camera), reasons);
}

#[test]
#[cfg(unix)]
#[ignore = "carte graphique"]
fn a_file_put_back_is_read_again() {
    let _alone = support::alone();
    use std::os::unix::fs::symlink;
    let (models, folder) = (Path::new(support::ASSETS).canonicalize().unwrap(), tempfile::tempdir().unwrap());
    let link = |name: &str| symlink(models.join(name), folder.path().join(name)).unwrap();
    link("catalog.json");
    link("agents_fp");
    let mut camera = Camera::new(Catalog::open(folder.path()).unwrap(), UVec2::new(64, 64));
    let hands = Hands { agent: "jett".into(), weapon: "vandal".into(), gesture: Gesture::Idle, since: 0.0 };
    let picture = Picture { hands: Some(hands), ..Picture::default() };
    camera.shoot_when_ready(&picture);
    assert!(matches!(readiness(&camera), Readiness::Impossible(reasons) if reasons[0].contains("weapons")));
    link("weapons");
    camera.shoot_when_ready(&picture);
    assert!(matches!(readiness(&camera), Readiness::Impossible(_)), "personne n'a demandé de réessayer");
    camera.app.world_mut().resource_mut::<Scene>().retry();
    camera.shoot_when_ready(&picture);
    assert_eq!(readiness(&camera), Readiness::Ready);
}

#[test]
#[ignore = "carte graphique"]
fn only_the_last_weapons_in_hand_stay_loaded() {
    let _alone = support::alone();
    let mut camera = Camera::new(catalog(), UVec2::new(64, 64));
    let holding = |weapon: &str| {
        let hands = Hands { agent: "jett".into(), weapon: weapon.into(), gesture: Gesture::Idle, since: 0.0 };
        Picture { hands: Some(hands), ..Picture::default() }
    };
    let weapons = ["classic", "ghost", "sheriff", "vandal", "phantom"];
    weapons.iter().for_each(|weapon| drop(camera.shoot_when_ready(&holding(weapon))));
    let mut missing = |weapon| {
        camera.shoot(&holding(weapon));
        readiness(&camera)
    };
    assert_eq!([missing("vandal"), missing("ghost")], [Readiness::Ready, Readiness::Ready], "reprises aussitôt");
    assert_eq!(missing("classic"), Readiness::Loading(1), "oubliée : elle se recharge");
}

#[test]
#[ignore = "carte graphique"]
fn a_target_that_is_hit_turns_red_and_falls() {
    let _alone = support::alone();
    let mut camera = Camera::new(catalog(), UVec2::new(320, 180));
    let mut picture =
        Picture { figures: vec![figure("sage", Vec3::new(0.0, 0.0, -3.0), Pose::Neutral)], ..Picture::default() };
    let redness = |image: &RgbaImage| image.pixels().filter(|p| p[0] > 150 && p[1] < 110 && p[2] < 110).count();
    let standing = camera.shoot_when_ready(&picture);
    picture.figures[0].since_hit = Some(0.01);
    let hit = camera.shoot(&picture);
    assert!(redness(&hit) > 10 * redness(&standing).max(50), "{} puis {}", redness(&standing), redness(&hit));
    picture.figures[0].since_hit = Some(0.5);
    assert!(difference(&camera.shoot(&picture), &standing) < 0.001, "elle ne rougit qu'un instant");
    picture.figures[0].tilt = std::f32::consts::FRAC_PI_2;
    let fallen = camera.shoot(&picture);
    assert!(difference(&fallen, &standing) > 0.02);
    picture.figures[0].sink = 0.6;
    assert!(difference(&camera.shoot(&picture), &fallen) > 0.002, "elle s'enfonce");
}

#[test]
#[ignore = "carte graphique"]
fn a_shot_flashes_then_leaves_a_mark() {
    let _alone = support::alone();
    let mut camera = Camera::new(catalog(), UVec2::new(640, 360));
    let hands = Hands { agent: "jett".into(), weapon: "vandal".into(), gesture: Gesture::Idle, since: 0.0 };
    let mut picture = Picture { hands: Some(hands), ..Picture::default() };
    picture.view.pitch = -1.2;
    let quiet = camera.shoot_when_ready(&picture);
    let ahead = Quat::from_rotation_x(picture.view.pitch) * Vec3::NEG_Z;
    let to = picture.view.eye + ahead * (picture.view.eye.y / -ahead.y);
    let shot = Picture { shots: vec![ShotTrace { to, scenery: Some(Vec3::Y) }], ..picture.clone() };
    let flash = camera.shoot(&shot);
    let later = camera.shoot(&Picture { now: 1.0, ..picture.clone() });
    let forgotten = camera.shoot(&Picture { now: 30.0, ..picture });
    let middle = |image: &RgbaImage| u32::from(image.get_pixel(320, 180)[0]);
    assert!(difference(&flash, &quiet) > 0.002, "un éclair et une traînée");
    assert!(middle(&later) + 20 < middle(&quiet), "une marque noire sous le réticule");
    assert!(middle(&forgotten).abs_diff(middle(&quiet)) < 5, "elle s'est effacée");
}

/// Le détecteur apprend sur les images du studio et sert sur celles du jeu : ce sont les mêmes.
#[test]
#[ignore = "carte graphique"]
fn the_studio_draws_any_part_of_what_the_player_sees() {
    let _alone = support::alone();
    const SIDE: u32 = 256;
    let size = UVec2::new(2560, 1440);
    let catalog = catalog();
    let mut picture = Picture {
        now: 1.0,
        figures: vec![
            figure("sage", Vec3::new(-0.3, 0.0, -9.0), Pose::Neutral),
            figure("omen", Vec3::new(0.6, 0.0, -11.0), Pose::Idle),
        ],
        walls: vec![Wall { center: Vec3::new(-1.1, 1.0, -8.0), size: Vec3::new(1.0, 2.0, 0.3) }],
        hands: Some(Hands { agent: "jett".into(), weapon: "vandal".into(), gesture: Gesture::Inspect, since: 0.0 }),
        ..Picture::default()
    };
    picture.view.pitch = -0.08;
    let whole = Camera::new(catalog.clone(), size).shoot_when_ready(&picture);
    // Sous le réticule ; les mains ; les coins de l'écran, là où la perspective étire le plus.
    let centers = [(0, 0), (430, 420), (1152, 592), (-1152, 592), (-1152, -592)].map(IVec2::from);
    let scenes = centers.map(|center| StudioScene {
        now: picture.now,
        eye: picture.view.eye,
        yaw: picture.view.yaw,
        pitch: picture.view.pitch,
        focal: focal(size.y),
        center: center.as_vec2(),
        figures: picture.figures.clone(),
        walls: picture.walls.clone(),
        hands: picture.hands.clone(),
        strikes: 0,
        look: Look::default(),
    });
    let images = Studio::open(catalog, SIDE).unwrap().render(&scenes).unwrap();
    for (center, image) in centers.iter().zip(&images) {
        let corner = ((size - SIDE) / 2).as_ivec2() + center;
        let gaps = (0..SIDE * SIDE).zip(image.rgb.as_chunks::<3>().0).map(|(pixel, studio)| {
            let game = whole.get_pixel(corner.x as u32 + pixel % SIDE, corner.y as u32 + pixel / SIDE);
            (0..3).map(|channel| game[channel].abs_diff(studio[channel])).max().unwrap()
        });
        let mut gaps: Vec<u8> = gaps.collect();
        gaps.sort_unstable();
        let at = |part: f32| gaps[(part * (gaps.len() - 1) as f32) as usize];
        println!("à {center} du réticule, écart de couleur : médiane {}, 99 % {}, pire {}", at(0.5), at(0.99), at(1.0));
        // Les cases des deux cartes des ombres ne tombent pas au même endroit.
        assert!(at(0.5) == 0 && at(0.99) <= 6, "à {center} : médiane {}, 99 % {}", at(0.5), at(0.99));
    }
}

/// Dans la vitrine tout le monde bouge : la forme que la scène donne au jeu est celle qu'elle dessine.
#[test]
#[ignore = "carte graphique"]
fn who_moves_is_touched_where_he_is_drawn() {
    let _alone = support::alone();
    const SIDE: u32 = 256;
    let catalog = catalog();
    let agents: Vec<String> = catalog.agents.keys().cloned().collect();
    let mut camera = Camera::new(catalog.clone(), UVec2::splat(16));
    let mut studio = Studio::open(catalog.clone(), SIDE).unwrap();
    let mut slowest = 0.0_f64;
    for (index, agent) in agents.iter().enumerate() {
        let now = 0.7 + index as f64;
        let figures = vec![figure(agent, Vec3::new(0.0, 0.0, -4.0), Pose::Idle)];
        let picture = Picture { now, figures: figures.clone(), ..Picture::default() };
        camera.shoot_when_ready(&picture);
        let neutral = catalog.shape(agent).unwrap();
        let neutral = Shape::new(&neutral.positions, &neutral.triangles, &neutral.zones);
        let start = Instant::now();
        let scene = camera.app.world().resource::<Scene>();
        let shape = scene.posed_shape(&picture, 0, &neutral);
        let shape = shape.unwrap_or_else(|| panic!("{agent} : {:?}", scene.readiness()));
        slowest = slowest.max(start.elapsed().as_secs_f64() * 1e3);

        let (eye, pitch, focal) = (picture.view.eye, -0.12, 330.0);
        let scene = StudioScene {
            now,
            eye,
            yaw: 0.0,
            pitch,
            focal,
            center: Vec2::ZERO,
            figures,
            walls: Vec::new(),
            hands: None,
            strikes: 0,
            look: Look::default(),
        };
        let image = &studio.render(&[scene]).unwrap()[0];
        let rotation = Quat::from_euler(EulerRot::YXZ, 0.0, pitch, 0.0);
        let expected = |x: i32, y: i32| {
            let half = SIDE as f32 / 2.0;
            let way = rotation * Vec3::new(x as f32 + 0.5 - half, half - y as f32 - 0.5, -focal);
            let ground = if way.y < 0.0 { -eye.y / way.y } else { f32::INFINITY };
            let hit = shape.ray(eye - Vec3::new(0.0, 0.0, -4.0), way);
            hit.filter(|(distance, _)| *distance < ground).map(|(_, zone)| (zone, 0))
        };
        let side = SIDE as i32;
        let (mut wrong, mut seen) = (0, 0);
        for (x, y) in (0..side * side).map(|pixel| (pixel % side, pixel / side)) {
            let hit = expected(x, y);
            let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let mut inside = around.filter(|(x, y)| (0..side).contains(x) && (0..side).contains(y));
            seen += usize::from(hit.is_some());
            wrong += usize::from(!inside.any(|(x, y)| image.at((y * side + x) as usize) == hit));
        }
        assert!(seen > 2500 && wrong * 1000 < seen, "{agent} : {wrong} pixels en désaccord sur {seen}");
    }
    println!("la forme la plus longue à poser : {slowest:.2} ms");
}
