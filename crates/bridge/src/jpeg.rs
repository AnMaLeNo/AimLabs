//! L'image à travers le réseau : des bandes horizontales, chacune un JPEG, encodées et décodées en parallèle.
//!
//! La couleur n'est jamais sous-échantillonnée (4:4:4) : réduite, elle décale les bords d'une tête lointaine.

use std::io;

use jpeg_encoder::{ColorType, EncodingError, SamplingFactor};
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

use crate::wire::invalid;

const QUALITY: u8 = 90;
const STRIPS: usize = 4;

/// Un JPEG est fait de carrés de huit pixels : une bande en contient un nombre entier de rangées.
const BLOCK: usize = 8;

/// Des fils qui travaillent à plusieurs sur une image.
fn crew(name: &'static str) -> io::Result<ThreadPool> {
    ThreadPoolBuilder::new()
        .num_threads(STRIPS)
        .thread_name(move |index| format!("{name}-{index}"))
        .build()
        .map_err(io::Error::other)
}

pub(crate) struct Encoder {
    crew: ThreadPool,
    strips: Vec<Vec<u8>>,
}

impl Encoder {
    pub fn new() -> io::Result<Self> {
        Ok(Self { crew: crew("pont-jpeg")?, strips: vec![Vec::new(); STRIPS] })
    }

    /// Écrit dans `out` l'image telle que [`PixelFormat::JpegStrips`](crate::wire::PixelFormat) la décrit.
    pub fn encode(&mut self, pixels: &[u8], width: u16, height: u16, out: &mut Vec<u8>) -> io::Result<()> {
        let row = 3 * usize::from(width);
        let strip = usize::from(height).div_ceil(STRIPS).next_multiple_of(BLOCK);
        let used = usize::from(height).div_ceil(strip);
        let (strips, crew) = (&mut self.strips[..used], &self.crew);
        crew.install(|| {
            strips.par_iter_mut().zip(pixels.par_chunks(strip * row)).try_for_each(|(jpeg, pixels)| {
                jpeg.clear();
                let mut encoder = jpeg_encoder::Encoder::new(jpeg, QUALITY);
                encoder.set_sampling_factor(SamplingFactor::F_1_1);
                encoder.encode(pixels, width, (pixels.len() / row) as u16, ColorType::Rgb)
            })
        })
        .map_err(|error: EncodingError| io::Error::other(error.to_string()))?;
        out.clear();
        out.extend_from_slice(&(used as u32).to_le_bytes());
        for jpeg in &*strips {
            out.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        }
        for jpeg in &*strips {
            out.extend_from_slice(jpeg);
        }
        Ok(())
    }
}

pub(crate) struct Decoder {
    crew: ThreadPool,
}

impl Decoder {
    pub fn new() -> io::Result<Self> {
        Ok(Self { crew: crew("pont-jpeg")? })
    }

    /// L'inverse d'[`Encoder::encode`]. `out` a la taille de l'image.
    pub fn decode(&self, message: &[u8], width: u16, out: &mut [u8]) -> io::Result<()> {
        let strips = split(message)?;
        let row = 3 * usize::from(width);
        let height = |jpeg: &[u8]| {
            let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));
            decoder.decode_headers().map_err(broken)?;
            decoder.dimensions().map(|(_, height)| height).ok_or_else(|| invalid("un JPEG sans dimensions".into()))
        };
        let strip = strips.first().map_or(Ok(0), |first| height(first))? * row;
        if strip == 0 || out.len().div_ceil(strip) != strips.len() {
            return Err(invalid("les bandes ne couvrent pas l'image".into()));
        }
        self.crew.install(|| {
            strips.par_iter().zip(out.par_chunks_mut(strip)).try_for_each(|(jpeg, out)| {
                let mut decoder = JpegDecoder::new(ZCursor::new(*jpeg));
                decoder.decode_headers().map_err(broken)?;
                if decoder.output_buffer_size() != Some(out.len()) {
                    return Err(invalid("une bande n'a pas la taille attendue".into()));
                }
                decoder.decode_into(out).map_err(broken)
            })
        })
    }
}

/// Les JPEG d'un message, dans l'ordre.
fn split(message: &[u8]) -> io::Result<Vec<&[u8]>> {
    let short = || invalid("image coupée".into());
    let word = |index: usize| {
        let bytes = message.get(4 * index..4 * index + 4).ok_or_else(short)?;
        Ok::<_, io::Error>(u32::from_le_bytes(bytes.try_into().map_err(|_| short())?) as usize)
    };
    let count = word(0)?;
    let mut rest = message.get(count.saturating_add(1).saturating_mul(4)..).ok_or_else(short)?;
    (1..=count)
        .map(|index| {
            let (jpeg, after) = rest.split_at_checked(word(index)?).ok_or_else(short)?;
            rest = after;
            Ok(jpeg)
        })
        .collect()
}

fn broken(error: impl std::fmt::Display) -> io::Error {
    invalid(format!("JPEG illisible : {error}"))
}
