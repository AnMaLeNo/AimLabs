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
            let (size, places) = (layer.kernel, layer.kernel * layer.kernel);
            // Pour chaque sortie et chaque place du noyau, ses entrées à la suite : l'ordre où les convolutions les lisent.
            // Rangé autrement, le noyau serait recopié à chaque image.
            let kernel = weights.kernel.chunks_exact(layer.inputs * places);
            let kernel =
                kernel.flat_map(|output| (0..places).flat_map(|place| output.iter().skip(place).step_by(places)));
            let kernel = TensorData::new(kernel.copied().collect(), [layer.outputs, size, size, layer.inputs]);
            let bias = TensorData::new(weights.bias.clone(), [layer.outputs]);
            (channels_first(Tensor::from_data(kernel, device)), Tensor::from_data(bias, device))
        };
        Self { plan: plan.clone(), layers: plan.layers.iter().zip(weights).map(layer).collect() }
    }

    /// `images` : [n, côté, côté, 3], de 0 à 1. Rend [n, [`PLANES`](crate::maps::PLANES), côté / 4, côté / 4].
    ///
    /// Entre les deux, les canaux restent en dernier, comme les convolutions de Burn sur une carte graphique les veulent :
    /// autrement, il recopierait tout avant chacune.
    pub fn forward(&self, images: Tensor<4>) -> Tensor<4> {
        channels_first(self.plan.run(&mut &*self, images))
    }
}

impl Machine for &Net {
    type Value = Tensor<4>;

    fn convolve(&mut self, index: usize, layer: &Layer, from: &Tensor<4>) -> Tensor<4> {
        let (kernel, bias) = &self.layers[index];
        let from = channels_first(from.clone());
        let sum = channels_last(conv2d(from, kernel.clone(), Some(bias.clone()), options(layer)));
        if layer.activated { relu(sum) } else { sum }
    }

    fn merge(&mut self, deep: &Tensor<4>, detail: &Tensor<4>) -> Tensor<4> {
        enlarge(deep) + detail.clone()
    }
}

pub(crate) fn options(layer: &Layer) -> ConvOptions<2> {
    ConvOptions::new([layer.stride; 2], [layer.border; 2], [1, 1], 1)
}

/// Chaque case en donne quatre.
pub(crate) fn enlarge(value: &Tensor<4>) -> Tensor<4> {
    let [_, height, width, _] = value.dims();
    let options = InterpolateOptions::new(InterpolateMode::Nearest).with_output_size([2 * height, 2 * width]);
    channels_last(interpolate(channels_first(value.clone()), options))
}

/// De images, lignes, colonnes, canaux, à images, canaux, lignes, colonnes : l'ordre où les convolutions se demandent. Rien
/// n'est recopié.
pub(crate) fn channels_first(values: Tensor<4>) -> Tensor<4> {
    values.permute([0, 3, 1, 2])
}

/// L'inverse.
pub(crate) fn channels_last(values: Tensor<4>) -> Tensor<4> {
    values.permute([0, 2, 3, 1])
}
