//! Comment compresser une image pour le réseau ? C'est ce qui a fait choisir QOI, sans perte, en bandes envoyées au fil de
//! la compression, plutôt que le JPEG.
//!
//! ```sh
//! cargo run --release -p aimlabs-bridge --example codecs -- jeu --side 384      # ici
//! cargo run --release -p aimlabs-bridge --example codecs -- bot 192.168.1.181   # sur l'autre machine
//! cargo run --release -p aimlabs-bridge --example codecs -- qualite             # ce que le JPEG perd
//! ```
//!
//! Le trajet mesuré est entier : image déposée, compressée, envoyée, reçue, décompressée, réponse revenue. Chaque façon
//! passe à son tour, plusieurs fois.
#![expect(clippy::unwrap_used, reason = "un programme de mesure s'arrête à la première erreur")]

mod common;

use std::hint::black_box;
use std::io::{self, BufReader, IoSlice, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use jpeg_encoder::{ColorType, SamplingFactor};
use rayon::prelude::*;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

const PORT: u16 = 7779;
const HEADER: usize = 16;

#[derive(Clone, Copy, Debug)]
enum Way {
    Raw,
    /// En autant de bandes que de fils, compressées puis décompressées en parallèle, envoyées ensemble.
    Jpeg {
        quality: u8,
        threads: usize,
    },
    /// Un seul fil de chaque côté : chaque bande de tant de lignes part dès qu'elle est prête.
    Qoi {
        rows: usize,
    },
}

const WAYS: [Way; 16] = [
    Way::Raw,
    Way::Jpeg { quality: 75, threads: 1 },
    Way::Jpeg { quality: 75, threads: 4 },
    Way::Jpeg { quality: 75, threads: 8 },
    Way::Jpeg { quality: 90, threads: 1 },
    Way::Jpeg { quality: 90, threads: 4 },
    Way::Jpeg { quality: 90, threads: 8 },
    Way::Jpeg { quality: 95, threads: 1 },
    Way::Jpeg { quality: 95, threads: 4 },
    Way::Jpeg { quality: 95, threads: 8 },
    Way::Qoi { rows: 1000 },
    Way::Qoi { rows: 192 },
    Way::Qoi { rows: 96 },
    Way::Qoi { rows: 64 },
    Way::Qoi { rows: 32 },
    Way::Qoi { rows: 16 },
];

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("jeu") => play(common::option("--side", 384), common::option("--rate", 500.0)),
        Some("bot") => answer(&std::env::args().nth(2).unwrap()),
        Some("qualite") => quality(),
        _ => println!("jeu, bot <hôte> ou qualite"),
    }
}

fn play(side: usize, rate: f64) {
    let shots = common::shots(side);
    let row = 3 * side;
    let mut stream = TcpListener::bind(("0.0.0.0", PORT)).unwrap().accept().unwrap().0;
    stream.set_nodelay(true).unwrap();
    stream.write_all(&(side as u32).to_le_bytes()).unwrap();
    let (heard, answers) = mpsc::channel();
    let mut replies = stream.try_clone().unwrap();
    thread::spawn(move || {
        let mut reply = [0; 8];
        while replies.read_exact(&mut reply).is_ok() {
            let _ = heard.send((u64::from_le_bytes(reply), Instant::now()));
        }
    });
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut starts: Vec<Instant> = Vec::new();
    let mut results = vec![(Vec::new(), 0, 0usize); WAYS.len()];
    let mut answered = 0;
    for _pass in 0..4 {
        for (index, way) in WAYS.into_iter().enumerate() {
            let epoch = Instant::now();
            let (trips, skipped, bytes) = &mut results[index];
            for beat in 0..(1.5 * rate) as u32 {
                common::sleep_until(epoch + Duration::from_secs_f64(f64::from(beat) / rate));
                for (id, at) in answers.try_iter() {
                    answered += 1;
                    trips.push((at - starts[id as usize]).as_secs_f64() * 1e3);
                }
                // Comme le pont : jamais plus de deux images en route.
                if starts.len() - answered >= 2 {
                    *skipped += 1;
                    continue;
                }
                let shot = &shots[beat as usize / 50 % shots.len()];
                let mut message = Vec::with_capacity(shot.len());
                message.extend_from_slice(&(starts.len() as u64).to_le_bytes());
                message.extend_from_slice(&(index as u64).to_le_bytes());
                starts.push(Instant::now());
                match way {
                    Way::Raw => {
                        let mut parts = [IoSlice::new(&message), IoSlice::new(shot)];
                        let mut left = &mut parts[..];
                        while !left.is_empty() {
                            let written = stream.write_vectored(left).unwrap();
                            IoSlice::advance_slices(&mut left, written);
                        }
                        *bytes += shot.len();
                    }
                    Way::Jpeg { quality, threads } => {
                        let rows = strip_rows(side, threads);
                        let encode = |strip: &[u8]| jpeg(strip, side, quality, SamplingFactor::F_1_1);
                        let strips: Vec<_> = pool.install(|| shot.par_chunks(rows * row).map(encode).collect());
                        for strip in &strips {
                            message.extend_from_slice(&(strip.len() as u32).to_le_bytes());
                        }
                        strips.iter().for_each(|strip| message.extend_from_slice(strip));
                        *bytes += message.len();
                        stream.write_all(&message).unwrap();
                    }
                    Way::Qoi { rows } => {
                        for strip in shot.chunks(rows * row) {
                            let strip = qoi::encode_to_vec(strip, side as u32, (strip.len() / row) as u32).unwrap();
                            message.extend_from_slice(&(strip.len() as u32).to_le_bytes());
                            message.extend_from_slice(&strip);
                            *bytes += message.len();
                            stream.write_all(&message).unwrap();
                            message.clear();
                        }
                    }
                }
            }
            // Tout est revenu avant de changer de façon.
            while answered < starts.len() {
                let (id, at) = answers.recv().unwrap();
                answered += 1;
                trips.push((at - starts[id as usize]).as_secs_f64() * 1e3);
            }
        }
    }
    println!("{side}² à {rate} images/s, aller-retour en millisecondes");
    println!("{:<34} {:>7} {:>8} {:>8} {:>8}   sautées", "", "Ko", "médiane", "9e déc.", "99e c.");
    for (way, (trips, skipped, bytes)) in WAYS.iter().zip(&results) {
        let [median, ninth, last] = [0.5, 0.9, 0.99].map(|share| common::quantile(trips, share));
        let (size, lost) = (bytes / trips.len() / 1024, 100 * skipped / (skipped + trips.len()));
        println!("{:<34} {size:>7} {median:>8.3} {ninth:>8.3} {last:>8.3}   {lost} %", format!("{way:?}"));
    }
}

fn answer(host: &str) {
    let stream = TcpStream::connect((host, PORT)).unwrap();
    stream.set_nodelay(true).unwrap();
    stream.set_nonblocking(true).unwrap();
    let mut input = BufReader::with_capacity(16 << 10, Awake(&stream));
    let mut side = [0; 4];
    input.read_exact(&mut side).unwrap();
    let side = u32::from_le_bytes(side) as usize;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut pixels = vec![0; 3 * side * side];
    let mut header = [0; HEADER];
    let mut length = [0; 4];
    while input.read_exact(&mut header).is_ok() {
        let [id, way] = [0, 8].map(|start| u64::from_le_bytes(header[start..start + 8].try_into().unwrap()));
        match WAYS[way as usize] {
            Way::Raw => input.read_exact(&mut pixels).unwrap(),
            Way::Jpeg { threads, .. } => {
                let strip = 3 * side * strip_rows(side, threads);
                let lengths: Vec<_> = (0..pixels.len().div_ceil(strip))
                    .map(|_| {
                        input.read_exact(&mut length).unwrap();
                        u32::from_le_bytes(length) as usize
                    })
                    .collect();
                let read = |length: usize| {
                    let mut strip = vec![0; length];
                    input.read_exact(&mut strip).unwrap();
                    strip
                };
                let strips: Vec<_> = lengths.into_iter().map(read).collect();
                pool.install(|| {
                    pixels.par_chunks_mut(strip).zip(&strips).for_each(|(pixels, strip)| {
                        JpegDecoder::new(ZCursor::new(strip)).decode_into(pixels).unwrap();
                    });
                });
            }
            Way::Qoi { rows } => {
                for pixels in pixels.chunks_mut(3 * side * rows) {
                    input.read_exact(&mut length).unwrap();
                    let mut strip = vec![0; u32::from_le_bytes(length) as usize];
                    input.read_exact(&mut strip).unwrap();
                    qoi::decode_to_buf(pixels, &strip).unwrap();
                }
            }
        }
        black_box(&pixels);
        (&stream).write_all(&id.to_le_bytes()).unwrap();
    }
}

/// Une connexion qu'on interroge sans dormir, comme le pont le fait d'une autre machine.
struct Awake<'a>(&'a TcpStream);

impl Read for Awake<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(buffer) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => std::hint::spin_loop(),
                done => return done,
            }
        }
    }
}

/// Un JPEG est fait de carrés de huit pixels : une bande en contient un nombre entier de rangées.
fn strip_rows(side: usize, strips: usize) -> usize {
    side.div_ceil(strips).next_multiple_of(8)
}

fn jpeg(pixels: &[u8], width: usize, quality: u8, chroma: SamplingFactor) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    encoder.set_sampling_factor(chroma);
    encoder.encode(pixels, width as u16, (pixels.len() / 3 / width) as u16, ColorType::Rgb).unwrap();
    out
}

/// Où est la tête dans chaque capture, et son rayon, en pixels.
const HEADS: [([f64; 2], f64); 3] = [([195.5, 130.8], 21.7), ([192.9, 176.7], 5.4), ([193.8, 161.4], 10.9)];

/// Le déplacement apparent de la tête après un JPEG, en pixels vers la droite et vers le bas.
fn quality() {
    const SIDE: usize = 256;
    println!("{:<14} {:>6}   vers le bas en moyenne, et au pire (pixels)", "", "Ko");
    for (chroma, name) in [(SamplingFactor::F_1_1, "4:4:4"), (SamplingFactor::F_2_2, "4:2:0")] {
        for quality in [60, 75, 85, 90, 95, 98] {
            let (mut down, mut worst, mut size, mut count) = (0.0, 0f64, 0, 0.0);
            for (shot, (head, radius)) in common::shots(common::SHOT_SIDE).iter().zip(HEADS) {
                // La même scène, calée autrement sur les carrés du JPEG.
                for (left, top) in [61, 64, 67].into_iter().flat_map(|left| [61, 64, 67].map(|top| (left, top))) {
                    let rows = shot.as_chunks::<{ 3 * common::SHOT_SIDE }>().0.iter().skip(top).take(SIDE);
                    let pixels: Vec<u8> = rows.flat_map(|row| &row[3 * left..][..3 * SIDE]).copied().collect();
                    let packed = jpeg(&pixels, SIDE, quality, chroma);
                    let mut seen = vec![0; pixels.len()];
                    JpegDecoder::new(ZCursor::new(&packed)).decode_into(&mut seen).unwrap();
                    let [x, y] = shift(&pixels, &seen, SIDE, [head[0] - left as f64, head[1] - top as f64], radius);
                    (down, worst) = (down + y, worst.max(x.hypot(y)));
                    (size, count) = (size + packed.len(), count + 1.0);
                }
            }
            println!("{name} à {quality:<5} {:>6.1}   {:+.3}   {worst:.3}", size as f64 / 1024.0 / count, down / count);
        }
    }
}

/// Le déplacement qui explique le mieux, autour de ce point, ce qui a changé d'une image à l'autre : aux moindres carrés
/// sur le gradient, les trois couleurs comprises.
fn shift(before: &[u8], after: &[u8], side: usize, [x, y]: [f64; 2], radius: f64) -> [f64; 2] {
    let at = |image: &[u8], x: usize, y: usize, color: usize| f64::from(image[3 * (y * side + x) + color]);
    let (mut xx, mut xy, mut yy, mut ex, mut ey) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for row in (y - radius) as usize..=(y + radius) as usize {
        for column in (x - radius) as usize..=(x + radius) as usize {
            for color in 0..3 {
                let across = (at(before, column + 1, row, color) - at(before, column - 1, row, color)) / 2.0;
                let along = (at(before, column, row + 1, color) - at(before, column, row - 1, color)) / 2.0;
                let change = at(after, column, row, color) - at(before, column, row, color);
                (xx, xy, yy) = (xx + across * across, xy + across * along, yy + along * along);
                (ex, ey) = (ex - across * change, ey - along * change);
            }
        }
    }
    let scale = xx * yy - xy * xy;
    [(ex * yy - ey * xy) / scale, (ey * xx - ex * xy) / scale]
}
