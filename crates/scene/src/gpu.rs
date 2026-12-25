//! La carte graphique : celle de Bevy dans le jeu, la sienne pour le studio.

use std::ops::Deref;

use bevy::tasks::block_on;
use bytemuck::NoUninit;
use wgpu::{Backends, BufferUsages};

#[derive(Debug, Clone)]
pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Ouvre la carte la plus rapide de la machine, sans fenêtre ; `WGPU_ADAPTER_NAME` en choisit une autre par son nom.
    pub fn open() -> Option<Self> {
        let backends = Backends::VULKAN | Backends::METAL | Backends::DX12;
        let mut settings = wgpu::InstanceDescriptor::new_without_display_handle();
        settings.backends = backends;
        let instance = wgpu::Instance::new(settings);
        let wanted = std::env::var("WGPU_ADAPTER_NAME").ok().map(|name| name.to_lowercase());
        let adapter = match wanted {
            Some(wanted) => block_on(instance.enumerate_adapters(backends))
                .into_iter()
                .find(|adapter| adapter.get_info().name.to_lowercase().contains(&wanted))?,
            None => block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            }))
            .ok()?,
        };
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("studio"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .ok()?;
        Some(Self { device, queue })
    }
}

/// Un tampon qu'on remplit à neuf à chaque image, et qui grandit quand il est trop petit.
#[derive(Debug)]
pub(crate) struct Refilled {
    buffer: wgpu::Buffer,
    label: &'static str,
    usage: BufferUsages,
}

impl Refilled {
    pub fn new(gpu: &Gpu, label: &'static str, usage: BufferUsages, size: u64) -> Self {
        let usage = usage | BufferUsages::COPY_DST;
        Self { buffer: create(gpu, label, usage, size), label, usage }
    }

    /// Vrai si le tampon a été remplacé par un plus grand : ce qui le cite est à refaire.
    pub fn fill<T: NoUninit>(&mut self, gpu: &Gpu, content: &[T]) -> bool {
        let bytes: &[u8] = bytemuck::cast_slice(content);
        let grows = bytes.len() as u64 > self.buffer.size();
        if grows {
            self.buffer = create(gpu, self.label, self.usage, (bytes.len() as u64).next_power_of_two());
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytes);
        grows
    }
}

impl Deref for Refilled {
    type Target = wgpu::Buffer;

    fn deref(&self) -> &wgpu::Buffer {
        &self.buffer
    }
}

fn create(gpu: &Gpu, label: &str, usage: BufferUsages, size: u64) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
}
