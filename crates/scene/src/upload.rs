//! L'envoi des modèles à la carte graphique pendant que le jeu dessine.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use bevy::tasks::block_on;
use bytemuck::NoUninit;
use wgpu::{BufferUsages, Extent3d, TextureDimension, TextureFormat, TextureUsages};

use crate::gpu::Gpu;
use crate::model::texture::Texture;

/// Ce qui part d'un coup, en octets. La carte graphique le copie en moins d'un demi-millième de seconde : c'est ce qu'une
/// image du jeu peut attendre au plus.
const CHUNK: usize = 4 << 20;
/// Ce qui ne vaut pas un envoi : quelques nombres, qui partent avec l'image suivante du jeu.
const SMALL: usize = 4 << 10;
/// Une carte graphique qui n'a pas rendu la navette au bout de ce temps ne répond plus.
const PATIENCE: Duration = Duration::from_secs(5);
/// On regarde la navette elle-même au moins aussi souvent.
const GLANCE: Duration = Duration::from_millis(1);

/// Envoie de grosses données morceau par morceau, un seul en route à la fois. D'un bloc, elles retiendraient l'image que le
/// jeu dessine en même temps.
#[derive(Debug)]
pub(crate) struct Uploader {
    gpu: Gpu,
    ferry: Mutex<Ferry>,
}

/// La carte graphique n'a plus de place.
#[derive(Debug, thiserror::Error)]
#[error("La carte graphique n'a plus de place pour tous les modèles. Ferme ce qui l'occupe, puis réessaie.")]
pub(crate) struct Full;

/// Le tampon qui fait la navette. Entre deux envois, on peut y écrire.
#[derive(Debug)]
struct Ferry {
    buffer: wgpu::Buffer,
    done: SyncSender<()>,
    ready: Receiver<()>,
}

impl Uploader {
    pub fn new(gpu: &Gpu) -> Self {
        let (done, ready) = sync_channel(1);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("navette"),
            size: CHUNK as u64,
            usage: BufferUsages::COPY_SRC | BufferUsages::MAP_WRITE,
            mapped_at_creation: true,
        });
        Self { gpu: gpu.clone(), ferry: Mutex::new(Ferry { buffer, done, ready }) }
    }

    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// Un tampon rempli de ces valeurs une fois pour toutes.
    pub fn buffer<T: NoUninit>(&self, label: &str, usage: BufferUsages, content: &[T]) -> Result<wgpu::Buffer, Full> {
        let bytes: &[u8] = bytemuck::cast_slice(content);
        let small = bytes.len() <= SMALL;
        let descriptor = wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes.len() as u64,
            usage: usage | BufferUsages::COPY_DST,
            mapped_at_creation: small,
        };
        let target = self.reserve(|device| device.create_buffer(&descriptor))?;
        if small {
            write(&target, bytes);
            target.unmap();
            return Ok(target);
        }
        for (offset, chunk) in (0..).step_by(CHUNK).zip(bytes.chunks(CHUNK)) {
            self.send(chunk, |encoder, ferry| {
                encoder.copy_buffer_to_buffer(ferry, 0, &target, offset, chunk.len() as u64);
            });
        }
        Ok(target)
    }

    pub fn texture(&self, texture: &Texture) -> Result<wgpu::TextureView, Full> {
        let size = Extent3d { width: texture.width, height: texture.height, depth_or_array_layers: 1 };
        let descriptor = wgpu::TextureDescriptor {
            label: Some("matière"),
            size,
            mip_level_count: texture.levels.len() as u32,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if texture.srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let target = self.reserve(|device| device.create_texture(&descriptor))?;
        // Chaque envoi attend la fin de l'image en cours : les petites versions partent ensemble.
        let (mut cargo, mut places) = (Vec::with_capacity(CHUNK), Vec::new());
        let ship = |cargo: &mut Vec<u8>, places: &mut Vec<_>| {
            self.send(cargo, |encoder, buffer| {
                for (layout, place, extent) in places.drain(..) {
                    encoder.copy_buffer_to_texture(wgpu::TexelCopyBufferInfo { buffer, layout }, place, extent);
                }
            });
            cargo.clear();
        };
        for (mip_level, pixels) in (0..).zip(&texture.levels) {
            let Extent3d { width, .. } = size.mip_level_size(mip_level, TextureDimension::D2);
            let line = width as usize * 4;
            // Chaque ligne d'une copie commence à un multiple de 256 octets.
            let row = line.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
            let most = CHUNK / row;
            for (y, lines) in (0..).step_by(most).zip(pixels.chunks(most * line)) {
                let height = lines.len() / line;
                if cargo.len() + height * row > CHUNK {
                    ship(&mut cargo, &mut places);
                }
                let layout = wgpu::TexelCopyBufferLayout {
                    offset: cargo.len() as u64,
                    bytes_per_row: Some(row as u32),
                    rows_per_image: None,
                };
                let origin = wgpu::Origin3d { x: 0, y, z: 0 };
                let place = wgpu::TexelCopyTextureInfo { mip_level, origin, ..target.as_image_copy() };
                places.push((layout, place, Extent3d { width, height: height as u32, depth_or_array_layers: 1 }));
                for line in lines.chunks(line) {
                    cargo.extend_from_slice(line);
                    cargo.resize(cargo.len().next_multiple_of(row), 0);
                }
            }
        }
        ship(&mut cargo, &mut places);
        Ok(target.create_view(&Default::default()))
    }

    /// Demande de la place. Sans cette précaution, un refus arrêterait le rendu pour de bon.
    fn reserve<T>(&self, create: impl FnOnce(&wgpu::Device) -> T) -> Result<T, Full> {
        // Elle n'attrape que les erreurs de ce fil : celles de l'image en cours ne sont pas à nous.
        let refusals = self.gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let made = create(&self.gpu.device);
        block_on(refusals.pop()).map_or(Ok(made), |_| Err(Full))
    }

    /// Un voyage : écrit `content` dans la navette, la vide par `copy`, et attend qu'elle soit revenue.
    fn send(&self, content: &[u8], copy: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::Buffer)) {
        // Un fil qui se serait arrêté en la tenant n'aurait rien laissé d'à moitié fait : elle se remplit de zéro.
        let ferry = self.ferry.lock().unwrap_or_else(PoisonError::into_inner);
        write(&ferry.buffer, content);
        ferry.buffer.unmap();
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        copy(&mut encoder, &ferry.buffer);
        let submission = self.gpu.queue.submit([encoder.finish()]);
        let done = ferry.done.clone();
        ferry.buffer.slice(..).map_async(wgpu::MapMode::Write, move |_| {
            let _ = done.try_send(());
        });
        let wait = wgpu::PollType::Wait { submission_index: Some(submission), timeout: None };
        // Si elle ne répond plus, il n'y a plus rien à dessiner non plus.
        if self.gpu.device.poll(wait).is_ok() {
            ferry.wait();
        }
    }
}

impl Ferry {
    /// Attend de pouvoir y écrire de nouveau. Le rappel peut être pris par un autre fil qui interroge la carte graphique,
    /// donc venir après la fin de la copie, et wgpu en oublie : il ne fait que réveiller plus tôt.
    fn wait(&self) {
        let start = Instant::now();
        while self.buffer.slice(..).get_mapped_range_mut().is_err() && start.elapsed() < PATIENCE {
            let _ = self.ready.recv_timeout(GLANCE);
        }
    }
}

/// Écrit au début d'un tampon ouvert à l'écriture.
fn write(buffer: &wgpu::Buffer, content: &[u8]) {
    if let Ok(mut space) = buffer.slice(..content.len() as u64).get_mapped_range_mut() {
        space.copy_from_slice(content);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "carte graphique"]
    fn a_full_card_refuses_a_model_without_stopping_everything() {
        let uploader = Uploader::new(&Gpu::open().unwrap());
        // Deux cent soixante-quinze gigaoctets : aucune machine n'essaie.
        let endless = wgpu::TextureDescriptor {
            label: None,
            size: Extent3d { width: 16_384, height: 16_384, depth_or_array_layers: 64 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Float,
            usage: TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let small = Texture { width: 2, height: 2, srgb: false, levels: vec![vec![0; 16], vec![0; 4]] };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        assert!(uploader.texture(&small).is_ok(), "le refus d'un autre fil ne le regarde pas");
                    }
                });
            }
            for _ in 0..50 {
                assert!(uploader.reserve(|device| device.create_texture(&endless)).is_err());
            }
        });
        assert!(uploader.texture(&small).is_ok(), "la suite passe");
    }
}
