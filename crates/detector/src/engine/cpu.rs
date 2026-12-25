//! Le processeur, par le moteur `flex` de Burn. Le repli des machines sans rien d'autre, et ce qui sert aux tests.

use burn_tensor::{Device, Tensor, TensorData};

use super::Runner;
use crate::maps::{CELL, Maps};
use crate::net::Net;
use crate::plan::Plan;
use crate::weights::Weights;

pub(crate) struct Cpu {
    net: Net,
    device: Device,
    side: usize,
    maps: Vec<f32>,
}

impl Cpu {
    pub fn new(plan: &Plan, weights: &[Weights], side: usize) -> Self {
        let device = Device::flex();
        Self { net: Net::new(plan, weights, &device), device, side, maps: Vec::new() }
    }
}

impl Runner for Cpu {
    fn run(&mut self, rgb: &[u8]) -> Result<Maps<'_>, String> {
        let colors: Vec<f32> = rgb.iter().map(|value| f32::from(*value) / 255.0).collect();
        let image = Tensor::<4>::from_data(TensorData::new(colors, [1, self.side, self.side, 3]), &self.device);
        let maps = self.net.forward(image.permute([0, 3, 1, 2])).try_into_data().map_err(|error| error.to_string())?;
        self.maps = maps.try_into_vec().map_err(|error| format!("{error:?}"))?;
        Ok(Maps::packed(&self.maps, self.side / CELL))
    }
}
