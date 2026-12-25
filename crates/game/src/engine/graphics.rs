//! La carte graphique : une seule pour la scène, la découpe et l'écran, choisie capable d'afficher dans la fenêtre s'il y
//! en a une.

use std::sync::Arc;

use bevy::render::renderer::{RenderAdapter, RenderAdapterInfo, RenderDevice, RenderInstance, RenderQueue};
use bevy::render::settings::RenderCreation;
use bevy::tasks::block_on;
use wgpu::{
    Adapter, Backends, Device, DeviceDescriptor, DeviceType, Features, Instance, InstanceDescriptor, InstanceFlags,
    PowerPreference, Queue, RequestAdapterOptions, Surface,
};
use winit::window::Window;

use crate::GameError;

#[derive(Clone)]
pub struct Graphics {
    pub instance: Instance,
    pub adapter: Adapter,
    pub device: Device,
    pub queue: Queue,
}

impl Graphics {
    /// Ouvre la carte la plus rapide de la machine. `WGPU_ADAPTER_NAME` en choisit une autre par son nom.
    pub fn open(window: Option<&Arc<Window>>) -> Result<(Self, Option<Surface<'static>>), GameError> {
        let backends = Backends::VULKAN | Backends::METAL | Backends::DX12;
        let mut descriptor = InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        // Rien ici ne tire d'arguments de dessin de la carte graphique elle-même : les vérifier coûterait pour rien.
        descriptor.flags.remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
        let instance = Instance::new(descriptor.with_env());
        let surface = window.map(|window| instance.create_surface(window.clone())).transpose();
        let surface = surface.map_err(|error| GameError::Graphics(error.to_string()))?;

        let wanted = std::env::var("WGPU_ADAPTER_NAME").ok().map(|name| name.to_lowercase());
        let adapter = match wanted {
            Some(wanted) => block_on(instance.enumerate_adapters(backends))
                .into_iter()
                .find(|adapter| adapter.get_info().name.to_lowercase().contains(&wanted))
                .ok_or_else(|| GameError::Graphics(format!("aucune ne s'appelle « {wanted} »")))?,
            None => block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: PowerPreference::HighPerformance,
                compatible_surface: surface.as_ref(),
                ..Default::default()
            }))
            .map_err(|error| GameError::Graphics(error.to_string()))?,
        };
        let info = adapter.get_info();
        // Bevy se sert de tout ce que la carte sait faire. Sur une carte à part, un tampon à la fois rapide pour elle et
        // lisible par le processeur ralentit tout.
        let mut features = adapter.features() - Features::all_experimental_mask();
        if info.device_type == DeviceType::DiscreteGpu {
            features.remove(Features::MAPPABLE_PRIMARY_BUFFERS);
        }
        let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("jeu"),
            required_features: features,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|error| GameError::Graphics(error.to_string()))?;
        Ok((Self { instance, adapter, device, queue }, surface))
    }

    pub fn name(&self) -> String {
        self.adapter.get_info().name
    }

    pub fn for_bevy(&self) -> RenderCreation {
        RenderCreation::manual(
            RenderDevice::from(self.device.clone()),
            RenderQueue::new(self.queue.clone()),
            RenderAdapterInfo::new(self.adapter.get_info()),
            RenderAdapter::new(self.adapter.clone()),
            RenderInstance::new(self.instance.clone()),
        )
    }
}
