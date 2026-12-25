//! Une carte NVIDIA, par Burn et CubeCL.
//!
//! Lancer un à un les noyaux du réseau coûterait plus cher que de les calculer. Ils sont donc enregistrés une fois en un
//! graphe que le pilote rejoue d'un seul appel, toujours entre les mêmes tampons : une image se réduit à une écriture, un
//! rejeu et une lecture.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, PoisonError, RwLock};

use burn_cubecl::CubeBackend;
use burn_cubecl::cubecl::config::cache::CacheConfig;
use burn_cubecl::cubecl::config::{CubeClRuntimeConfig, RuntimeConfig};
use burn_cubecl::tensor::CubeTensor;
use burn_dispatch::backends::Cube;
use burn_tensor::{Bytes, DType, Device, DeviceType, FloatDType, Graph, Int, StreamId, Tensor, TensorData, capture};

use super::Runner;
use crate::maps::{CELL, Maps, Values};
use crate::net::Net;
use crate::plan::Plan;
use crate::weights::Weights;

type Recording = Graph<Tensor<1>, Box<dyn FnMut() -> Tensor<1> + Send>>;

/// Combien de fois essayer d'enregistrer le graphe.
const ATTEMPTS: usize = 10;

/// CubeCL enregistre en mode global : pendant ce temps, CUDA refuse aux autres fils du programme jusqu'à la lecture d'un
/// résultat. Un enregistrement est donc seul, et les regards des autres détecteurs l'attendent.
static RECORDING: RwLock<()> = RwLock::new(());

pub(crate) struct Cuda {
    /// Le flux de travail où le graphe a été enregistré. CubeCL en donne un à chaque fil, et ne garantit l'ordre que dans
    /// un même flux.
    stream: StreamId,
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
        let _alone = RECORDING.write().unwrap_or_else(PoisonError::into_inner);
        // Burn panique quand la carte refuse quelque chose : pilote trop ancien, plus de mémoire…
        catch_unwind(AssertUnwindSafe(|| Self::record(plan, weights, side, device)))
            .unwrap_or_else(|_| Err("la carte a refusé le réseau (voir plus haut)".into()))
    }

    fn record(plan: &Plan, weights: &[Weights], side: usize, device: Device) -> Result<Self, String> {
        let net = Arc::new(Net::new(plan, weights, &device));
        // En une seule dimension : avec plusieurs, CubeCL aligne les lignes, et l'écriture directe tomberait à côté.
        let blank = TensorData::new(vec![0_u8; 3 * side * side], [3 * side * side]);
        let image = Tensor::<1, Int>::from_data(blank, (&device, DType::U8));
        let answer = || -> Recording {
            let (net, image) = (net.clone(), image.clone());
            let closure = move || {
                let image = image.clone().reshape([1, side, side, 3]).cast(FloatDType::F32).div_scalar(255.0);
                // La réponse revient sur seize bits : deux fois moins à rapporter en mémoire centrale.
                net.forward(image).cast(FloatDType::F16).reshape([-1])
            };
            capture(&device, Box::new(closure))
        };
        // Un enregistrement échoue dès qu'un noyau a besoin de mémoire que CubeCL n'avait pas encore en réserve : elle y est
        // au suivant.
        let graph = (0..ATTEMPTS).map(|_| answer()).find(Graph::is_hardware);
        let graph = graph.ok_or("elle n'arrive pas à enregistrer le réseau")?;
        let input = image.try_into_primitive::<Cube>().map_err(|error| format!("{error:?}"))?;
        let input = input.client.clone().resolve_tensor_int::<CubeBackend>(input);
        let output = graph.output().clone().try_into_primitive::<Cube>().map_err(|error| format!("{error:?}"))?;
        let output = output.client.clone().resolve_tensor_float::<CubeBackend>(output);
        Ok(Self { stream: StreamId::current(), graph, input, output, grid: side / CELL, maps: None })
    }
}

impl Runner for Cuda {
    fn run(&mut self, rgb: &[u8]) -> Result<Maps<'_>, String> {
        let _nobody_records = RECORDING.read().unwrap_or_else(PoisonError::into_inner);
        let maps = self.stream.executes(|| {
            self.input.client.write(&self.input.handle, Bytes::from_bytes_vec(rgb.to_vec()));
            // SAFETY : `self` garde l'entrée et la sortie, et la fermeture que porte le graphe garde les poids ; personne
            // d'autre ne touche à ces tampons. L'écriture, le rejeu et la lecture partent dans le flux du graphe, quel que
            // soit le fil qui regarde : la carte les fait dans l'ordre.
            unsafe { self.graph.replay() };
            self.output.client.read_one(self.output.handle.clone())
        });
        let maps = maps.map_err(|error| format!("{error:?}"))?;
        let maps = bytemuck::try_cast_slice(self.maps.insert(maps)).map_err(|error| error.to_string())?;
        Ok(Maps::new(Values::Halves(maps), self.grid, self.grid))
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
    let mut config = CubeClRuntimeConfig::default().override_from_env();
    config.compilation.cache = true;
    config.environment.name = "aimlabs-detector".into();
    config.environment.path = CacheConfig::Global;
    CubeClRuntimeConfig::try_set(config);
}
