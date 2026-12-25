//! `/api/vision` : ce que voit le programme de visée.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use aimlabs_core::bot::{DrawnShape, Tone};
use aimlabs_lab::api::VisionMeta;
use aimlabs_lab::{Bytes, VisionFrame};

use crate::world::World;

fn frame(id: u64) -> VisionFrame {
    let (width, height) = (64, 48);
    let pixels: Bytes = (0..width * height * 3).map(|index| (index * 7) as u8).collect();
    VisionFrame { id, width, height, pixels, armed: true, shapes: vec![point(id as f32)] }
}

fn point(x: f32) -> DrawnShape {
    DrawnShape::Point { x, y: 2.0, tone: Tone::Head }
}

/// L'en-tête d'un message, et les dimensions que son JPEG annonce.
fn read(message: &[u8]) -> (VisionMeta, [u32; 2]) {
    let length = u32::from_le_bytes(message[..4].try_into().unwrap()) as usize;
    let (header, jpeg) = message[4..].split_at(length);
    assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]), "un JPEG entier");
    // Le segment « début d'image » (`SOF0`) : longueur, précision, hauteur, largeur.
    let start = jpeg.windows(2).position(|marker| marker == [0xff, 0xc0]).unwrap();
    let number = |at: usize| u32::from(u16::from_be_bytes([jpeg[start + at], jpeg[start + at + 1]]));
    (serde_json::from_slice(header).unwrap(), [number(7), number(5)])
}

#[test]
fn the_page_sees_what_the_program_sees() {
    let world = World::new();
    let game = world.attach();
    *game.vision.lock().unwrap() = Some(frame(1));
    let mut vision = world.client.socket("/api/vision").unwrap();
    let (meta, size) = read(&vision.image());
    assert_eq!(meta, VisionMeta { width: 64, height: 48, armed: true, shapes: vec![point(1.0)] });
    assert_eq!(size, [64, 48]);

    // Les dessins arrivent après l'image : elle repart avec eux.
    *game.vision.lock().unwrap() = Some(VisionFrame { shapes: vec![point(9.0), point(8.0)], ..frame(1) });
    assert_eq!(read(&vision.image()).0.shapes, [point(9.0), point(8.0)]);

    // Rien ne change plus, mais une autre page qui s'ouvre voit tout de suite la dernière image.
    let mut late = world.client.socket("/api/vision").unwrap();
    assert_eq!(read(&late.image()).0.shapes.len(), 2);

    // Un autre jeu s'ouvre : personne ne revoit l'image du premier.
    world.lab.detach_game();
    std::thread::sleep(Duration::from_millis(200));
    let mut later = world.client.socket("/api/vision").unwrap();
    let game = world.attach();
    std::thread::sleep(Duration::from_millis(200));
    *game.vision.lock().unwrap() = Some(frame(7));
    assert_eq!(read(&later.image()).0.shapes, [point(7.0)]);
}

#[test]
fn at_most_fifteen_images_a_second_and_none_without_a_viewer() {
    let world = World::new();
    let game = world.attach();
    let mut vision = world.client.socket("/api/vision").unwrap();
    let playing = game.clone();
    let show = std::thread::spawn(move || {
        for id in 0..2000 {
            *playing.vision.lock().unwrap() = Some(frame(id));
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    vision.image();
    let start = Instant::now();
    let shown: Vec<f32> = (0..20)
        .map(|_| match read(&vision.image()).0.shapes[0] {
            DrawnShape::Point { x, .. } => x,
            _ => unreachable!(),
        })
        .collect();
    assert!(start.elapsed() >= Duration::from_millis(19 * 66), "20 images en {:?}", start.elapsed());
    assert!(shown.is_sorted_by(|a, b| a < b), "{shown:?}");
    show.join().unwrap();

    drop(vision);
    let asked = || game.visions_asked.load(Ordering::Relaxed);
    crate::world::eventually("plus personne ne demande d'image", || {
        let before = asked();
        std::thread::sleep(Duration::from_millis(300));
        asked() == before
    });
}

#[test]
fn an_image_that_lies_about_its_size_is_skipped() {
    let world = World::new();
    let game = world.attach();
    *game.vision.lock().unwrap() = Some(VisionFrame { width: 4000, ..frame(1) });
    let mut vision = world.client.socket("/api/vision").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    *game.vision.lock().unwrap() = Some(frame(2));
    assert_eq!(read(&vision.image()).0.shapes, [point(2.0)]);
}
