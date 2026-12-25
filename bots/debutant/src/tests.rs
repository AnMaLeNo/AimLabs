use std::io::Cursor;

use aimlabs_bridge::ImageGeometry;

use super::*;

const SIDE: u32 = 384;
/// Celle du jeu pour un écran de 1080 lignes.
const FOCAL: f32 = 703.74;
const CONTRAST: u8 = 20;

/// Une image composée : un ciel en dégradé, un sol quadrillé, puis ce qu'on y pose.
struct Scene {
    pixels: Vec<u8>,
    horizon: f32,
    view: Angles,
}

impl Scene {
    fn new(pitch: f32) -> Self {
        let horizon = SIDE as f32 / 2.0 + FOCAL * pitch.to_radians().tan();
        let mut scene = Self { pixels: vec![0; (3 * SIDE * SIDE) as usize], horizon, view: Angles { yaw: 0.0, pitch } };
        scene.paint([0.0, 0.0], [SIDE as f32; 2], |x, y| {
            let depth = y as f32 - horizon;
            match depth {
                ..0.0 => [70, 95, 150].map(|color: u8| color + (y / 8) as u8),
                _ if (x + (4000.0 / (depth + 1.0)) as u32) % 40 < 2 || depth as u32 % 30 == 0 => [115, 116, 120],
                _ => [74, 72, 68],
            }
        });
        scene
    }

    fn paint(&mut self, [left, top]: [f32; 2], [right, bottom]: [f32; 2], color: impl Fn(u32, u32) -> [u8; 3]) {
        for y in 0..SIDE {
            for x in 0..SIDE {
                if (left..right).contains(&(x as f32 + 0.5)) && (top..bottom).contains(&(y as f32 + 0.5)) {
                    self.pixels[(3 * (y * SIDE + x)) as usize..][..3].copy_from_slice(&color(x, y));
                }
            }
        }
    }

    /// Une personne de 2,14 m à cette distance, au centre de laquelle passe la colonne `x`. Rend la place de sa tête.
    fn person(&mut self, x: f32, distance: f32) -> Head {
        let metre = FOCAL / distance;
        let horizon = self.horizon;
        let fabric = |x: u32, y: u32| [[25, 28, 40], [60, 90, 130], [150, 105, 85]][((x * 7 + y * 5) % 3) as usize];
        let mut part = |half_width: f32, from: f32, to: f32| {
            let [top, bottom] = [to, from].map(|height| horizon - (height - 1.65) * metre);
            self.paint([x - half_width * metre, top], [x + half_width * metre, bottom], fabric);
        };
        part(0.22, 0.0, 1.70);
        part(0.13, 1.70, 2.14);
        Head { x, y: horizon - 0.33 * metre, radius: 0.16 * metre }
    }

    /// Un mur de trois mètres, lisse, entre ces deux colonnes.
    fn wall(&mut self, left: f32, right: f32, distance: f32) {
        let metre = FOCAL / distance;
        self.paint([left, self.horizon - 1.35 * metre], [right, self.horizon + 1.65 * metre], |_, _| [24, 36, 58]);
    }

    fn heads(&self) -> Vec<Head> {
        let image = ImageGeometry { width: SIDE, height: SIDE, focal: FOCAL };
        find_heads(&Frame::new(image, self.view, self.pixels.clone()), CONTRAST)
    }
}

fn assert_found(found: &[Head], expected: &[Head]) {
    assert_eq!(found.len(), expected.len(), "{found:?} au lieu de {expected:?}");
    for (found, expected) in found.iter().zip(expected) {
        assert!(
            found.distance([expected.x, expected.y]) < 0.5 * expected.radius + 1.0,
            "{found:?} au lieu de {expected:?}"
        );
    }
}

#[test]
fn a_head_is_found_near_and_far() {
    for distance in [4.0, 10.0, 25.0, 40.0] {
        let mut scene = Scene::new(0.0);
        let head = scene.person(230.0, distance);
        assert_found(&scene.heads(), &[head]);
    }
}

#[test]
fn looking_up_or_down_moves_the_horizon_and_the_head_with_it() {
    for pitch in [-8.0, 5.0, 11.0] {
        let mut scene = Scene::new(pitch);
        let head = scene.person(150.0, 12.0);
        assert_found(&scene.heads(), &[head]);
    }
}

#[test]
fn everyone_is_found() {
    let mut scene = Scene::new(0.0);
    let heads = [(60.0, 9.0), (190.0, 20.0), (300.0, 14.0)].map(|(x, distance)| scene.person(x, distance));
    assert_found(&scene.heads(), &heads);
}

#[test]
fn the_scenery_alone_has_no_head() {
    let mut scene = Scene::new(1.0);
    assert_found(&scene.heads(), &[]);
    scene.wall(20.0, 160.0, 10.0);
    scene.wall(250.0, 384.0, 15.0);
    assert_found(&scene.heads(), &[]);
}

#[test]
fn a_head_that_peeks_out_of_a_wall_is_found() {
    let mut scene = Scene::new(0.0);
    let head = scene.person(200.0, 10.0);
    scene.wall(head.x, 384.0, 9.0);
    // Seule la moitié gauche se voit : c'est son milieu qu'il faut viser.
    assert_found(&scene.heads(), &[Head { x: head.x - 0.5 * head.radius, ..head }]);
}

#[test]
fn without_a_horizon_there_is_nothing_to_look_at() {
    let mut scene = Scene::new(-30.0);
    scene.person(192.0, 10.0);
    assert_found(&scene.heads(), &[]);
}

/// Des captures du jeu, et où y est la tête (son os, relevé dans la scène) : rien ne vaut les vraies images.
#[test]
fn heads_are_found_in_real_captures() {
    let captures: [(&[u8], f32, Option<Head>); 6] = [
        (include_bytes!("../images/d5.png"), 0.0, Some(Head { x: 195.5, y: 145.1, radius: 21.7 })),
        (include_bytes!("../images/d10.png"), 0.0, Some(Head { x: 193.8, y: 168.5, radius: 10.9 })),
        (include_bytes!("../images/d30.png"), 2.0, Some(Head { x: 143.4, y: 208.7, radius: 3.6 })),
        (include_bytes!("../images/haut.png"), 6.0, Some(Head { x: 132.1, y: 242.2, radius: 10.9 })),
        (include_bytes!("../images/mur.png"), 0.0, Some(Head { x: 193.8, y: 168.5, radius: 10.9 })),
        (include_bytes!("../images/vide.png"), 0.0, None),
    ];
    for (index, (capture, pitch, head)) in captures.into_iter().enumerate() {
        let mut reader = png::Decoder::new(Cursor::new(capture)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        let image = ImageGeometry { width: SIDE, height: SIDE, focal: FOCAL };
        let found = find_heads(&Frame::new(image, Angles { yaw: 0.0, pitch }, pixels), CONTRAST);
        println!("capture {index} : {found:?}");
        match head {
            Some(head) => {
                assert!(matches!(found[..], [one] if one.distance([head.x, head.y]) < head.radius), "{head:?}")
            }
            None => assert_eq!(found, []),
        }
    }
}
