//! Sur une même machine, une mémoire partagée ferait-elle mieux que la boucle locale ? C'est ce qui a décidé de n'avoir
//! que TCP.
//!
//! ```sh
//! cargo run --release -p aimlabs-bridge --example boucle_locale -- --side 384
//! ```
//!
//! Deux fils, comme les deux programmes : le jeu dépose une image, le programme l'a en main, puis en lit chaque pixel. La
//! mémoire partagée est annoncée par un petit message TCP, comme elle le serait entre deux processus.
#![expect(clippy::unwrap_used, reason = "un programme de mesure s'arrête à la première erreur")]

mod common;

use std::hint::black_box;
use std::io::{BufReader, IoSlice, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const HEADER: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Tcp,
    /// Le programme recopie l'image avant de la lire : la place est aussitôt rendue au jeu.
    SharedCopied,
    /// Il la lit là où le jeu l'a écrite.
    SharedInPlace,
}

const WAYS: [(Way, &str); 3] = [
    (Way::Tcp, "boucle locale"),
    (Way::SharedCopied, "mémoire partagée, recopiée"),
    (Way::SharedInPlace, "mémoire partagée, sur place"),
];

fn main() {
    let (side, rate) = (common::option("--side", 384), common::option("--rate", 500.0));
    let shots = common::shots(side);
    println!("{side}² à {rate} images/s ; millisecondes : médiane (9e décile)");
    // Deux tours : le premier chauffe.
    for round in 0..2 {
        for (way, name) in WAYS {
            let (held, read) = measure(way, &shots, rate);
            if round == 1 {
                let show = |values: &[f64]| {
                    format!("{:.3} ({:.3})", common::quantile(values, 0.5), common::quantile(values, 0.9))
                };
                println!("  {name:<28} en main {}   pixels lus {}", show(&held), show(&read));
            }
        }
    }
}

/// Pour chaque image, le temps jusqu'à ce que le programme l'ait en main, puis jusqu'à ce qu'il en ait lu les pixels.
fn measure(way: Way, shots: &[Vec<u8>], rate: f64) -> (Vec<f64>, Vec<f64>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut game = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let bot = listener.accept().unwrap().0;
    game.set_nodelay(true).unwrap();
    let shared = Mutex::new(vec![0; shots[0].len()]);
    let (done, finished) = mpsc::channel();
    let (mut held, mut read) = (Vec::new(), Vec::new());
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut input = BufReader::with_capacity(16 << 10, bot);
            let mut header = [0; HEADER];
            let mut buffer = vec![0; shots[0].len()];
            while input.read_exact(&mut header).is_ok() {
                match way {
                    Way::Tcp => input.read_exact(&mut buffer).unwrap(),
                    Way::SharedCopied => buffer.copy_from_slice(&shared.lock().unwrap()),
                    Way::SharedInPlace => {}
                }
                let holding = Instant::now();
                black_box(match way {
                    Way::SharedInPlace => sum(&shared.lock().unwrap()),
                    _ => sum(&buffer),
                });
                done.send((holding, Instant::now())).unwrap();
            }
        });
        let epoch = Instant::now();
        for id in 0..(2.0 * rate) as u32 {
            common::sleep_until(epoch + Duration::from_secs_f64(f64::from(id) / rate));
            let shot = &shots[id as usize / 50 % shots.len()];
            let start = Instant::now();
            if way == Way::Tcp {
                let mut parts = [IoSlice::new(&[0; HEADER]), IoSlice::new(shot)];
                let mut left = &mut parts[..];
                while !left.is_empty() {
                    let written = game.write_vectored(left).unwrap();
                    IoSlice::advance_slices(&mut left, written);
                }
            } else {
                shared.lock().unwrap().copy_from_slice(shot);
                game.write_all(&[0; HEADER]).unwrap();
            }
            let (holding, seen) = finished.recv().unwrap();
            held.push((holding - start).as_secs_f64() * 1e3);
            read.push((seen - start).as_secs_f64() * 1e3);
        }
        drop(game);
    });
    (held, read)
}

fn sum(pixels: &[u8]) -> u64 {
    pixels.as_chunks::<8>().0.iter().fold(0, |sum, chunk| sum.wrapping_add(u64::from_le_bytes(*chunk)))
}
