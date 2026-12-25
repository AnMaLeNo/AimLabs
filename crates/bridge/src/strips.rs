//! L'image à travers le réseau : sans perte, en bandes horizontales, chacune une image QOI (<https://qoiformat.org>).
//!
//! Chaque bande part dès qu'elle est compressée et se décompresse dès qu'elle arrive : la compression, le voyage et la
//! décompression se recouvrent au lieu de s'additionner, sans demander plus d'un fil de chaque côté.

use std::io::{self, Read, Write};

use crate::wire::{self, FrameHeader, Kind, Side, invalid};

/// Hauteur d'une bande, en lignes. De 16 à 64, la latence mesurée est la même ; au-dessus, elle remonte.
const ROWS: usize = 64;

/// Écrit une image en bandes. `scratch` ressert d'une image à l'autre.
pub(crate) fn write(
    output: &mut impl Write,
    frame: &FrameHeader,
    truth: &[u8],
    pixels: &[u8],
    scratch: &mut Vec<u8>,
) -> io::Result<()> {
    let row = 3 * usize::from(frame.width);
    // L'en-tête de l'image voyage avec la première bande.
    let mut start = wire::HEADER_SIZE + FrameHeader::SIZE + truth.len();
    let room = start + wire::HEADER_SIZE + qoi::encode_max_len(frame.width.into(), ROWS as u32, 3);
    if scratch.len() < room {
        scratch.resize(room, 0);
    }
    wire::write_frame(&mut &mut scratch[..start], frame, truth, &[])?;
    for strip in pixels.chunks(ROWS * row) {
        let body = start + wire::HEADER_SIZE;
        let height = (strip.len() / row) as u32;
        let length =
            qoi::encode_to_buf(&mut scratch[body..], strip, frame.width.into(), height).map_err(io::Error::other)?;
        scratch[start..body].copy_from_slice(&wire::header(Kind::Strip, length));
        output.write_all(&scratch[..body + length])?;
        start = 0;
    }
    Ok(())
}

/// Lit les bandes d'une image de cette largeur jusqu'à remplir `pixels`.
pub(crate) fn read(input: &mut impl Read, width: u16, mut pixels: &mut [u8], scratch: &mut Vec<u8>) -> io::Result<()> {
    while !pixels.is_empty() {
        let kind = wire::read_message(input, Side::Game, scratch)?;
        if kind != Kind::Strip {
            return Err(invalid(format!("message {kind:?} au milieu d'une image")));
        }
        let unreadable = |error: qoi::Error| invalid(format!("bande illisible : {error}"));
        let header = qoi::decode_header(&*scratch).map_err(unreadable)?;
        let length = header.n_bytes();
        if header.width != u32::from(width) || header.channels != qoi::Channels::Rgb || length > pixels.len() {
            return Err(invalid("une bande ne tient pas dans son image".into()));
        }
        let (strip, rest) = pixels.split_at_mut(length);
        qoi::decode_to_buf(strip, &*scratch).map_err(unreadable)?;
        pixels = rest;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::PixelFormat;

    const WIDTH: u16 = 100;

    /// Une image qui tombe entre deux bandes, avec des plages unies, des dégradés et du bruit.
    fn pixels(height: usize) -> Vec<u8> {
        let mut noise = 1u32;
        (0..3 * usize::from(WIDTH) * height)
            .map(|index| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                match index / 3000 % 3 {
                    0 => 80,
                    1 => (index / 7) as u8,
                    _ => (noise >> 24) as u8,
                }
            })
            .collect()
    }

    fn written(pixels: &[u8]) -> Vec<u8> {
        let height = (pixels.len() / 3 / usize::from(WIDTH)) as u16;
        let frame = FrameHeader { width: WIDTH, height, pixels: PixelFormat::QoiStrips, ..FrameHeader::default() };
        let mut sent = Vec::new();
        write(&mut sent, &frame, &[], pixels, &mut Vec::new()).unwrap();
        sent.split_off(wire::HEADER_SIZE + FrameHeader::SIZE)
    }

    #[test]
    fn not_a_single_byte_is_lost() {
        for height in [1, ROWS - 1, ROWS, ROWS + 1, 3 * ROWS + 17] {
            let sent = pixels(height);
            let mut received = vec![0; sent.len()];
            read(&mut &*written(&sent), WIDTH, &mut received, &mut Vec::new()).unwrap();
            assert!(received == sent, "{height} lignes");
        }
    }

    #[test]
    fn a_strip_that_does_not_fit_is_refused() {
        let sent = pixels(ROWS);
        let strips = written(&sent);
        let refused = |width, length, strips: &[u8]| {
            let error = read(&mut &*strips, width, &mut vec![0; length], &mut Vec::new()).unwrap_err();
            error.kind() == io::ErrorKind::InvalidData
        };
        assert!(refused(WIDTH, sent.len() - 1, &strips), "trop haute");
        assert!(refused(WIDTH + 1, sent.len() + 3 * ROWS, &strips), "trop étroite");
        let mut torn = strips.clone();
        let end = torn.len() - 9;
        torn.truncate(end);
        torn[4..8].copy_from_slice(&((end - wire::HEADER_SIZE) as u32).to_le_bytes());
        assert!(refused(WIDTH, sent.len(), &torn), "tronquée");
        assert!(refused(WIDTH, sent.len(), &wire::header(Kind::Alive, 0)), "autre chose qu'une bande");
    }
}
