//! Une carte NVIDIA, par Burn et CubeCL.
//!
//! Lancer un à un les noyaux du réseau coûterait plus cher que de les calculer. Ils sont donc enregistrés une fois en un
//! graphe que le pilote rejoue d'un seul appel, toujours entre les mêmes tampons : une image se réduit à une écriture, un
//! rejeu et une lecture.

use std::panic::{AssertUnwindSafe, catch_unwind};

use burn_cubecl::CubeBackend;
use burn_cubecl::cubecl::config::cache::CacheConfig;
use burn_cubecl::cubecl::config::{CubeClRuntimeConfig, RuntimeConfig};
use burn_cubecl::tensor::CubeTensor;
use burn_dispatch::backends::Cube;
use burn_tensor::{Bytes, DType, Device, DeviceType, FloatDType, Graph, Int, Tensor, TensorData, capture};

use super::Runner;
use crate::maps::{CELL, Maps};
use crate::net::Net;
use crate::plan::Plan;
use crate::weights::Weights;

type Recording = Graph<Tensor<1>, Box<dyn FnMut() -> Tensor<1> + Send>>;

pub(crate) struct Cuda {
    graph: Recording,
    input: CubeTensor,
    output: CubeTensor,
    grid: usize,
    /// La dernière sortie lue, dans la mémoire que la carte remplit elle-même.
    maps: Option<Bytes>,
}

impl Cuda {
    pub fn new(plan: &Plan, weights: &[Weights], side: usize) -> Result<Self, String> {
        let device = device()?;
        // Burn panique quand la carte refuse quelque chose : pilote trop ancien, plus de mémoire…
        catch_unwind(AssertUnwindSafe(|| Self::record(plan, weights, side, device)))
            .unwrap_or_else(|_| Err("la carte a refusé le réseau (voir plus haut)".into()))
    }

    fn record(plan: &Plan, weights: &[Weights], side: usize, device: Device) -> Result<Self, String> {
        let net = Net::new(plan, weights, &device);
        // En une seule dimension : avec plusieurs, CubeCL aligne les lignes, et l'écriture directe tomberait à côté.
        let image = Tensor::<1, Int>::from_data(
            TensorData::new(vec![0_u8; 3 * side * side], [3 * side * side]),
            (&device, DType::U8),
        );
        let read = image.clone();
        let graph = capture(
            &device,
            Box::new(move || {
                let image = read.clone().reshape([1, side, side, 3]).cast(FloatDType::F32).div_scalar(255.0);
                net.forward(image.permute([0, 3, 1, 2])).reshape([-1])
            }) as Box<dyn FnMut() -> Tensor<1> + Send>,
        );
        if !graph.is_hardware() {
            return Err("son pilote ne sait pas rejouer un graphe".into());
        }
        let input = image.try_into_primitive::<Cube>().map_err(|error| format!("{error:?}"))?;
        let input = input.client.clone().resolve_tensor_int::<CubeBackend>(input);
        let output = graph.output().clone().try_into_primitive::<Cube>().map_err(|error| format!("{error:?}"))?;
        let output = output.client.clone().resolve_tensor_float::<CubeBackend>(output);
        Ok(Self { graph, input, output, grid: side / CELL, maps: None })
    }
}

impl Runner for Cuda {
    fn run(&mut self, rgb: &[u8]) -> Result<Maps<'_>, String> {
        self.input.client.write(&self.input.handle, Bytes::from_bytes_vec(rgb.to_vec()));
        // SAFETY : `self` garde l'entrée et la sortie, et la fermeture que porte le graphe garde les poids ; personne d'autre
        // ne touche à ces tampons, et l'écriture, le rejeu et la lecture partent du même fil, donc dans l'ordre.
        unsafe { self.graph.replay() };
        let maps = self.output.client.read_one(self.output.handle.clone()).map_err(|error| format!("{error:?}"))?;
        let maps = bytemuck::try_cast_slice(self.maps.insert(maps)).map_err(|error| error.to_string())?;
        Ok(Maps::packed(maps, self.grid))
    }
}

/// La première carte NVIDIA, s'il y en a une.
pub(crate) fn device() -> Result<Device, String> {
    settle();
    if Device::enumerate(DeviceType::Cuda).is_empty() {
        return Err("aucune carte NVIDIA, ou pas de pilote".into());
    }
    Ok(Device::cuda(0))
}

/// Règle CubeCL avant son premier usage : ce qu'il mesure et compile pour cette carte est gardé d'un lancement à l'autre,
/// dans le cache de l'utilisateur. Sans effet si le programme l'a déjà réglé.
fn settle() {
    let mut config = CubeClRuntimeConfig::default();
    config.compilation.cache = true;
    config.environment.name = "aimlabs-detector".into();
    config.environment.path = CacheConfig::Global;
    CubeClRuntimeConfig::try_set(config);
}
