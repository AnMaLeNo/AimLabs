//! Les moteurs : de quoi passer une image dans le réseau, sur ce que la machine a de plus rapide.

#[cfg(target_os = "macos")]
mod coreml;
mod cpu;
#[cfg(not(target_os = "macos"))]
mod cuda;

use std::fmt;
use std::str::FromStr;

use crate::Error;
use crate::maps::Maps;
use crate::plan::Plan;
use crate::weights::Weights;

/// Ce qui exécute le réseau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Engine {
    /// Le plus rapide de ceux qui marchent sur cette machine.
    #[default]
    Auto,
    /// Le Neural Engine d'un Mac.
    NeuralEngine,
    /// Une carte graphique NVIDIA.
    Cuda,
    /// Le processeur : partout, mais bien trop lent pour jouer.
    Cpu,
}

/// Un réseau prêt à recevoir des images d'une taille donnée.
pub(crate) trait Runner: Send {
    /// Passe une image (rouge, vert, bleu, un octet chacun) dans le réseau.
    fn run(&mut self, rgb: &[u8]) -> Result<Maps<'_>, String>;
}

impl Engine {
    const ALL: [Self; 4] = [Self::Auto, Self::NeuralEngine, Self::Cuda, Self::Cpu];

    /// Les moteurs à essayer pour celui-ci, le plus rapide d'abord.
    pub(crate) fn candidates(self) -> &'static [Self] {
        match self {
            Self::Auto if cfg!(target_os = "macos") => &[Self::NeuralEngine, Self::Cpu],
            Self::Auto => &[Self::Cuda, Self::Cpu],
            Self::NeuralEngine => &[Self::NeuralEngine],
            Self::Cuda => &[Self::Cuda],
            Self::Cpu => &[Self::Cpu],
        }
    }

    /// Prépare le réseau pour des images de `side` pixels de côté.
    pub(crate) fn prepare(self, plan: &Plan, weights: &[Weights], side: usize) -> Result<Box<dyn Runner>, Error> {
        let runner: Result<Box<dyn Runner>, String> = match self {
            #[cfg(target_os = "macos")]
            Self::NeuralEngine => coreml::NeuralEngine::new(plan, weights, side).map(|runner| Box::new(runner) as _),
            #[cfg(not(target_os = "macos"))]
            Self::NeuralEngine => Err("il faut un Mac".into()),
            #[cfg(not(target_os = "macos"))]
            Self::Cuda => cuda::Cuda::new(plan, weights, side).map(|runner| Box::new(runner) as _),
            #[cfg(target_os = "macos")]
            Self::Cuda => Err("il faut une carte graphique NVIDIA".into()),
            Self::Cpu | Self::Auto => Ok(Box::new(cpu::Cpu::new(plan, weights, side))),
        };
        runner.map_err(|reason| Error::Engine { engine: self, reason })
    }

    /// Où apprendre : sur une carte NVIDIA, ou bien plus lentement sur le processeur. Avec [`Engine::Auto`], une ligne sur la
    /// sortie d'erreur dit pourquoi il faut s'en contenter.
    #[cfg(feature = "train")]
    pub(crate) fn device(self) -> Result<burn_tensor::Device, Error> {
        use burn_tensor::Device;

        #[cfg(not(target_os = "macos"))]
        let cuda = cuda::device;
        #[cfg(target_os = "macos")]
        let cuda = || Err("il faut une carte graphique NVIDIA".to_owned());
        let refused = |reason| Error::Engine { engine: Self::Cuda, reason };
        match self {
            Self::Auto => Ok(cuda().map_err(refused).unwrap_or_else(|error| {
                eprintln!("{error}. Le détecteur apprendra sur le processeur, bien plus lentement.");
                Device::flex()
            })),
            Self::Cuda => cuda().map_err(refused),
            Self::Cpu => Ok(Device::flex()),
            Self::NeuralEngine => Err(Error::Engine { engine: self, reason: "il ne sait pas apprendre".into() }),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::NeuralEngine => "neural-engine",
            Self::Cuda => "cuda",
            Self::Cpu => "cpu",
        }
    }
}

impl fmt::Display for Engine {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl FromStr for Engine {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        let known = Self::ALL.into_iter().find(|engine| engine.name() == name);
        known.ok_or_else(|| format!("moteur « {name} » inconnu : {}", Self::ALL.map(Self::name).join(", ")))
    }
}
