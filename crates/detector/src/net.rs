//! Le réseau dans Burn, une fois appris : pour l'exécuter sur le processeur ou une carte NVIDIA.

use burn_tensor::activation::relu;
use burn_tensor::module::{conv2d, interpolate};
use burn_tensor::ops::{ConvOptions, InterpolateMode, InterpolateOptions};
use burn_tensor::{Device, Tensor, TensorData};

use crate::plan::{Layer, Machine, Plan};
use crate::weights::Weights;

pub(crate) struct Net {
    plan: Plan,
    layers: Vec<(Tensor<4>, Tensor<1>)>,
}

impl Net {
    /// `weights` : sans normalisation (voir [`Weights::folded`]).
    pub fn new(plan: &Plan, weights: &[Weights], device: &Device) -> Self {
        let layer = |(layer, weights): (&Layer, &Weights)| {
            let kernel = TensorData::new(weights.kernel.clone(), layer.kernel_shape());
            let bias = TensorData::new(weights.bias.clone(), [layer.outputs]);
            (Tensor::from_data(kernel, device), Tensor::from_data(bias, device))
        };
        Self { plan: plan.clone(), layers: plan.layers.iter().zip(weights).map(layer).collect() }
    }

    /// `images` : [n, 3, côté, côté], de 0 à 1. Rend [n, [`PLANES`](crate::maps::PLANES), côté / 4, côté / 4].
    pub fn forward(&self, images: Tensor<4>) -> Tensor<4> {
        self.plan.run(&mut &*self, images)
    }
}

impl Machine for &Net {
    type Value = Tensor<4>;

    fn convolve(&mut self, index: usize, layer: &Layer, from: &Tensor<4>) -> Tensor<4> {
        let (kernel, bias) = &self.layers[index];
        let sum = conv2d(from.clone(), kernel.clone(), Some(bias.clone()), options(layer));
        if layer.activated { relu(sum) } else { sum }
    }

    fn merge(&mut self, deep: &Tensor<4>, detail: &Tensor<4>) -> Tensor<4> {
        enlarge(deep) + detail.clone()
    }
}

pub(crate) fn options(layer: &Layer) -> ConvOptions<2> {
    let border = layer.kernel / 2;
    ConvOptions::new([layer.stride; 2], [border; 2], [1, 1], 1)
}

/// Chaque case en donne quatre.
pub(crate) fn enlarge(value: &Tensor<4>) -> Tensor<4> {
    let [_, _, height, width] = value.dims();
    let options = InterpolateOptions::new(InterpolateMode::Nearest).with_output_size([2 * height, 2 * width]);
    interpolate(value.clone(), options)
}
