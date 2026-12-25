//! Un réseau pendant qu'il apprend : ses nombres, leur pente, et ce dont la descente se souvient.
//!
//! La pente est écrite à la main. Burn sait la trouver seul, mais y met deux à trois fois plus de temps : il recopie tout
//! avant chaque convolution, et lance un à un des centaines de petits calculs.
//!
//! Tous les nombres de toutes les couches tiennent bout à bout dans un seul tableau : la descente s'écrit alors en quelques
//! lignes, et ne demande à la carte graphique que quelques calculs au lieu de cent.

use burn_tensor::activation::relu;
use burn_tensor::module::{conv_transpose2d, conv2d};
use burn_tensor::ops::{ConvOptions, ConvTransposeOptions};
use burn_tensor::{Device, Int, Tensor, TensorData};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;

use super::loss::{Loss, loss};
use super::trainer::Batch;
use crate::maps::{ANCHOR, HEAD, HEADED, PERSON};
use crate::net::{channels_first, channels_last, enlarge, options};
use crate::plan::{Climber, Layer, Machine, Plan};
use crate::weights::{EPSILON, Norm, Weights};

/// Les réglages habituels d'AdamW : de quelle part de lui-même chaque souvenir garde d'un pas au suivant, et ce qui évite de
/// diviser par zéro.
const FIRST_KEPT: f64 = 0.9;
const SECOND_KEPT: f64 = 0.999;
const TINY: f64 = 1e-8;
/// À chaque pas, les noyaux perdent cette part d'eux-mêmes, multipliée par le pas d'apprentissage.
const DECAY: f64 = 0.01;
/// La part d'un lot dans les moyennes que garde la normalisation.
const MEASURED_SHARE: f64 = 0.05;

/// Le modèle livré est une moyenne glissante de ce que le réseau a été : plus juste que son dernier état. Tous les tant de
/// pas, elle s'en rapproche de cette part.
const AVERAGED_EVERY: u32 = 8;
const AVERAGED_SHARE: f64 = 0.008;

pub(super) struct Learner {
    pub plan: Plan,
    pub state: State,
    /// 1 pour un noyau, 0 pour le reste.
    decaying: Tensor<1>,
}

/// Tout ce qui change en apprenant. Le relire et continuer donne ce qu'aurait donné un apprentissage jamais interrompu.
#[derive(Debug, Clone)]
pub(super) struct State {
    pub step: u32,
    pub numbers: Numbers,
    /// La moyenne glissante des nombres.
    pub average: Numbers,
    /// Les moyennes glissantes de la pente et de son carré.
    pub first: Tensor<1>,
    pub second: Tensor<1>,
}

/// Les nombres d'un réseau, couche après couche.
#[derive(Debug, Clone)]
pub(super) struct Numbers {
    /// Le noyau, le biais, puis l'échelle si la couche est normalisée.
    pub learned: Tensor<1>,
    /// Pour chaque couche normalisée, la moyenne puis la variance de ce que donne sa convolution.
    pub measured: Tensor<1>,
}

impl Learner {
    /// Continue à partir d'un réseau, ou commence avec un réseau tiré au hasard.
    pub fn new(plan: Plan, from: Option<&[Weights]>, seed: u64, device: &Device) -> Self {
        let drawn;
        let weights = match from {
            Some(weights) => weights,
            None => {
                drawn = draw(&plan, seed);
                &drawn
            }
        };
        let numbers = Numbers::gather(weights, device);
        let zeros = Tensor::zeros_like(&numbers.learned);
        let state = State { step: 0, average: numbers.clone(), numbers, first: zeros.clone(), second: zeros };
        Self::resume(plan, state, device)
    }

    pub fn resume(plan: Plan, state: State, device: &Device) -> Self {
        let decaying: Vec<f32> = plan
            .layers
            .iter()
            .flat_map(|layer| {
                let others = if layer.activated { 2 * layer.outputs } else { layer.outputs };
                std::iter::repeat_n(1.0, layer.kernel_len()).chain(std::iter::repeat_n(0.0, others))
            })
            .collect();
        Self { plan, state, decaying: vector(decaying, device) }
    }

    /// Apprend d'un lot. Rend l'écart entre ce que le réseau en disait et la vérité, sans attendre que la carte l'ait
    /// calculé.
    pub fn learn(&mut self, batch: Batch, rate: f64) -> Tensor<1> {
        let [images, masks, fields] = batch.open();
        let mut pass = Pass::new(&self.state.numbers);
        let answers = self.plan.run(&mut pass, images);
        let Loss { value, slope } = loss(channels_first(answers), masks, fields);
        self.plan.climb(&mut pass, channels_last(slope));

        let Pass { measured, slopes, .. } = pass;
        let slope = Tensor::cat(slopes.into_iter().rev().collect(), 0);
        let measured = Tensor::cat(measured, 0);
        self.state.descend(slope, &self.decaying, rate);
        self.state.numbers.measured = closer(&self.state.numbers.measured, measured, MEASURED_SHARE);
        if self.state.step.is_multiple_of(AVERAGED_EVERY) {
            self.state.settle();
        }
        value
    }

    /// La moyenne glissante, couche par couche.
    pub fn weights(&self) -> Vec<Weights> {
        self.state.average.scatter(&self.plan)
    }
}

impl State {
    /// Un pas d'AdamW.
    fn descend(&mut self, slope: Tensor<1>, decaying: &Tensor<1>, rate: f64) {
        self.step += 1;
        self.first = closer(&self.first, slope.clone(), 1.0 - FIRST_KEPT);
        self.second = closer(&self.second, slope.square(), 1.0 - SECOND_KEPT);
        // Partis de zéro, les souvenirs sont trop petits au début.
        let grown = |kept: f64| 1.0 - kept.powi(self.step as i32);
        let first = self.first.clone().div_scalar(grown(FIRST_KEPT));
        let second = self.second.clone().div_scalar(grown(SECOND_KEPT));
        let learned = self.numbers.learned.clone();
        let decay = learned.clone() * decaying.clone().mul_scalar(DECAY);
        self.numbers.learned = learned - (first / (second.sqrt() + TINY) + decay).mul_scalar(rate);
    }

    /// Rapproche la moyenne glissante du réseau.
    fn settle(&mut self) {
        // Au début, le réseau change trop vite pour qu'une longue moyenne ait un sens.
        let share = AVERAGED_SHARE.max(1.0 / (1.0 + f64::from(self.step / AVERAGED_EVERY)));
        let (average, numbers) = (&self.average, &self.numbers);
        self.average = Numbers {
            learned: closer(&average.learned, numbers.learned.clone(), share),
            measured: closer(&average.measured, numbers.measured.clone(), share),
        };
    }
}

/// `value`, rapproché de `other` de la part `share` de ce qui les sépare.
fn closer(value: &Tensor<1>, other: Tensor<1>, share: f64) -> Tensor<1> {
    value.clone().mul_scalar(1.0 - share) + other.mul_scalar(share)
}

fn vector(values: Vec<f32>, device: &Device) -> Tensor<1> {
    let count = values.len();
    Tensor::from_data(TensorData::new(values, [count]), device)
}

/// Un lot qui traverse le réseau, en gardant de quoi remonter la pente.
///
/// Les canaux y sont en dernier, comme les convolutions de Burn les veulent.
struct Pass<'a> {
    numbers: &'a Numbers,
    /// Combien de nombres appris les couches précédentes ont pris.
    taken: usize,
    /// Un par couche. La remontée les prend du dernier au premier, et rend leur mémoire en chemin.
    crossings: Vec<Crossing>,
    /// Pour chaque couche normalisée, la moyenne puis la variance de ce que donne sa convolution.
    measured: Vec<Tensor<1>>,
    /// Les pentes trouvées, de la dernière couche à la première, et dans chacune du dernier nombre au premier.
    slopes: Vec<Tensor<1>>,
}

/// Ce qu'il faut retenir du passage d'un lot dans une couche.
struct Crossing {
    from: Tensor<4>,
    kernel: Tensor<4>,
    normed: Option<Normed>,
}

/// La normalisation d'un lot. Une image et une ligne, une colonne, un canal.
struct Normed {
    /// Les sorties de la convolution, ramenées à une moyenne nulle et un écart type de un.
    normal: Tensor<3>,
    /// Ce qui en fait la sortie de la couche, avant l'activation.
    scale: Tensor<3>,
    bias: Tensor<3>,
    /// Combien cette sortie change quand celle de la convolution change de un.
    gain: Tensor<3>,
}

impl<'a> Pass<'a> {
    fn new(numbers: &'a Numbers) -> Self {
        Self { numbers, taken: 0, crossings: Vec::new(), measured: Vec::new(), slopes: Vec::new() }
    }

    /// Les `count` nombres suivants.
    fn take(&mut self, count: usize) -> Tensor<1> {
        self.taken += count;
        self.numbers.learned.clone().narrow(0, self.taken - count, count)
    }
}

impl Machine for Pass<'_> {
    type Value = Tensor<4>;

    fn convolve(&mut self, _: usize, layer: &Layer, from: &Tensor<4>) -> Tensor<4> {
        let kernel = self.take(layer.kernel_len()).reshape(layer.kernel_shape());
        let bias = self.take(layer.outputs);
        let (output, normed) = if layer.activated {
            let scale = self.take(layer.outputs);
            let sum = conv2d(channels_first(from.clone()), kernel.clone(), None, options(layer));
            let (output, normed, measured) = normalize(channels_last(sum), scale, bias);
            self.measured.push(measured);
            (output, Some(normed))
        } else {
            (channels_last(conv2d(channels_first(from.clone()), kernel.clone(), Some(bias), options(layer))), None)
        };
        self.crossings.push(Crossing { from: from.clone(), kernel, normed });
        output
    }

    fn merge(&mut self, deep: &Tensor<4>, detail: &Tensor<4>) -> Tensor<4> {
        enlarge(deep) + detail.clone()
    }
}

impl Climber for Pass<'_> {
    type Slope = Tensor<4>;

    fn convolve(&mut self, layer: &Layer, slope: Tensor<4>, wanted: bool) -> Option<Tensor<4>> {
        let [images, height, width, channels] = slope.dims();
        let rows = (images * height * width) as f64;
        let sum = |mean: Tensor<3>| mean.mul_scalar(rows).reshape([channels]);
        let slope = slope.reshape([images * height, width, channels]);
        let Crossing { from, kernel, normed } = self.crossings.pop().expect("un passage par couche");
        let slope = match normed {
            None => {
                self.slopes.push(sum(average(slope.clone())));
                slope
            }
            Some(Normed { normal, scale, bias, gain }) => {
                // Rien ne remonte de là où l'activation a coupé.
                let open = (normal.clone() * scale + bias).greater_scalar(0.0).float();
                let slope = slope * open;
                let along = average(slope.clone() * normal.clone());
                let common = average(slope.clone());
                self.slopes.extend([sum(along.clone()), sum(common.clone())]);
                // Changer une sortie change aussi la moyenne et l'écart type qui servent à normaliser les autres.
                (slope - common - normal * along) * gain
            }
        };
        let slope = slope.reshape([images, height, width, channels]);
        self.slopes.push(climb_to_kernel(layer, from, slope.clone()));
        wanted.then(|| channels_last(climb_kernel(layer, kernel, channels_first(slope))))
    }

    fn merge(&mut self, slope: Tensor<4>) -> [Tensor<4>; 2] {
        let [images, height, width, channels] = slope.dims();
        // Chaque case en a donné quatre.
        let four = slope.clone().reshape([images, height / 2, 2, width / 2, 2, channels]);
        [four.sum_dim(4).sum_dim(2).reshape([images, height / 2, width / 2, channels]), slope]
    }

    fn add(&mut self, a: Tensor<4>, b: Tensor<4>) -> Tensor<4> {
        a + b
    }
}

/// Ramène chaque canal d'un lot à une moyenne nulle et un écart type de `scale`, lui ajoute `bias`, et coupe ce qui est
/// négatif. Rend aussi la moyenne puis la variance qu'il avait.
fn normalize(sum: Tensor<4>, scale: Tensor<1>, bias: Tensor<1>) -> (Tensor<4>, Normed, Tensor<1>) {
    let [images, height, width, channels] = sum.dims();
    let sum = sum.reshape([images * height, width, channels]);
    let mean = average(sum.clone());
    let centered = sum - mean.clone();
    let variance = average(centered.clone() * centered.clone());
    let narrowing = variance.clone().add_scalar(EPSILON).sqrt().recip();
    let normal = centered * narrowing.clone();
    let [scale, bias] = [scale, bias].map(|values| values.reshape([1, 1, channels]));
    let output = relu(normal.clone() * scale.clone() + bias.clone());
    let measured = Tensor::cat(vec![mean, variance], 2).reshape([2 * channels]);
    let gain = scale.clone() * narrowing;
    (output.reshape([images, height, width, channels]), Normed { normal, scale, bias, gain }, measured)
}

/// La moyenne de chaque canal. En deux temps : d'un coup, la carte n'y mettrait qu'une poignée de ses fils.
fn average(values: Tensor<3>) -> Tensor<3> {
    values.mean_dim(1).mean_dim(0)
}

/// La pente d'un noyau, d'après ce que la convolution a lu et la pente de ce qu'elle a donné : la somme, pour chaque voisin, de
/// leurs produits. Réunir tous les voisins de chaque sortie sur une ligne en fait un seul produit de matrices.
fn climb_to_kernel(layer: &Layer, from: Tensor<4>, slope: Tensor<4>) -> Tensor<1> {
    let [images, height, width, inputs] = from.dims();
    let [_, rows, columns, outputs] = slope.dims();
    let (size, border) = (layer.kernel, layer.border);
    let near = if size == 1 {
        from.reshape([images, height * width, inputs])
    } else {
        let line = width + 2 * border;
        let neighbours = (0..rows).flat_map(|y| (0..columns).map(move |x| layer.stride * (y * line + x)));
        let neighbours: Vec<i32> = neighbours
            .flat_map(|corner| (0..size * size).map(move |step| (corner + step / size * line + step % size) as i32))
            .collect();
        let count = neighbours.len();
        let neighbours = Tensor::<1, Int>::from_data(TensorData::new(neighbours, [count]), &from.device());
        let bordered = from.pad([(0, 0), (border, border), (border, border), (0, 0)], 0.0);
        bordered.reshape([images, (height + 2 * border) * line, inputs]).select(1, neighbours).reshape([
            images,
            rows * columns,
            size * size * inputs,
        ])
    };
    let slope = slope.reshape([images, rows * columns, outputs]).swap_dims(1, 2);
    let kernel = slope.matmul(near).sum_dim(0).reshape([outputs, size, size, inputs]);
    channels_first(kernel).reshape([layer.kernel_len()])
}

/// La pente de ce qu'une convolution a lu, d'après celle de ce qu'elle a donné.
fn climb_kernel(layer: &Layer, kernel: Tensor<4>, slope: Tensor<4>) -> Tensor<4> {
    if layer.stride == 1 {
        // C'est encore une convolution, par le noyau retourné : celles-là, Burn les calcule bien plus vite.
        let border = layer.kernel - 1 - layer.border;
        let options = ConvOptions::new([1, 1], [border, border], [1, 1], 1);
        return conv2d(slope, kernel.swap_dims(0, 1).flip([2, 3]), None, options);
    }
    let [stride, border, rest] = [layer.stride, layer.border, layer.stride - 1].map(|value| [value, value]);
    conv_transpose2d(slope, kernel, None, ConvTransposeOptions::new(stride, border, rest, [1, 1], 1))
}

impl Numbers {
    fn gather(weights: &[Weights], device: &Device) -> Self {
        let (mut learned, mut measured) = (Vec::new(), Vec::new());
        for layer in weights {
            learned.extend_from_slice(&layer.kernel);
            learned.extend_from_slice(&layer.bias);
            if let Some(norm) = &layer.norm {
                learned.extend_from_slice(&norm.scale);
                measured.extend_from_slice(&norm.mean);
                measured.extend_from_slice(&norm.variance);
            }
        }
        Self { learned: vector(learned, device), measured: vector(measured, device) }
    }

    fn scatter(&self, plan: &Plan) -> Vec<Weights> {
        let [mut learned, mut measured] = [&self.learned, &self.measured].map(|numbers| values(numbers).into_iter());
        let layer = |layer: &Layer| {
            let mut next = |count: usize| learned.by_ref().take(count).collect::<Vec<f32>>();
            let (kernel, bias) = (next(layer.kernel_len()), next(layer.outputs));
            let norm = layer.activated.then(|| Norm {
                scale: next(layer.outputs),
                mean: measured.by_ref().take(layer.outputs).collect(),
                variance: measured.by_ref().take(layer.outputs).collect(),
            });
            Weights { kernel, bias, norm }
        };
        plan.layers.iter().map(layer).collect()
    }
}

pub(super) fn values(numbers: &Tensor<1>) -> Vec<f32> {
    numbers.clone().into_data().try_into_vec().expect("des f32")
}

/// Des poids au hasard, à l'échelle où un réseau apprend.
fn draw(plan: &Plan, seed: u64) -> Vec<Weights> {
    let mut rng = Pcg32::seed_from_u64(seed);
    let mut normal = |spread: f32| {
        let (size, angle): (f32, f32) =
            (rng.random_range(f32::EPSILON..1.0), rng.random_range(0.0..std::f32::consts::TAU));
        spread * (-2.0 * size.ln()).sqrt() * angle.cos()
    };
    let layer = |layer: &Layer| {
        let entries = (layer.inputs * layer.kernel * layer.kernel) as f32;
        let spread = if layer.activated { (2.0 / entries).sqrt() } else { 0.01 };
        let mut bias = vec![0.0; layer.outputs];
        if !layer.activated {
            // Au départ, il n'y a personne nulle part : c'est presque toujours vrai.
            bias[PERSON..HEAD].fill(-3.0);
            bias[HEAD..ANCHOR].fill(-5.0);
            bias[ANCHOR..HEADED].fill(-7.0);
        }
        Weights {
            kernel: (0..layer.kernel_len()).map(|_| normal(spread)).collect(),
            bias,
            norm: layer.activated.then(|| Norm {
                scale: vec![1.0; layer.outputs],
                mean: vec![0.0; layer.outputs],
                variance: vec![1.0; layer.outputs],
            }),
        }
    };
    plan.layers.iter().map(layer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::{CELL, PLANES};
    use crate::plan::Size;

    /// La pente trouvée à la main est celle qu'on mesure en bougeant un peu les nombres de chaque couche.
    #[test]
    fn the_slope_is_the_one_that_is_measured() {
        let (device, plan, side) = (Device::flex(), Plan::new(Size::Small), 64);
        let numbers = Numbers::gather(&draw(&plan, 1), &device);
        let mut rng = Pcg32::seed_from_u64(2);
        let mut random = |count: usize| -> Vec<f32> { (0..count).map(|_| rng.random_range(-1.0..1.0)).collect() };
        let images = vector(random(2 * side * side * 3), &device).reshape([2, side, side, 3]);
        let grid = side / CELL;
        // N'importe quelle somme pondérée des réponses.
        let weights = vector(random(2 * grid * grid * PLANES), &device).reshape([2, grid, grid, PLANES]);
        let run = |numbers: &Numbers| {
            let mut pass = Pass::new(numbers);
            let answers = plan.run(&mut pass, images.clone());
            plan.climb(&mut pass, weights.clone());
            let slope: Vec<Tensor<1>> = pass.slopes.into_iter().rev().collect();
            (values(&(answers * weights.clone()).reshape([-1])), slope)
        };
        let (_, slopes) = run(&numbers);

        let mut from = 0;
        for slope in slopes {
            // Le long de la pente de ces nombres-là, la somme change de toute sa longueur.
            let slope = values(&slope);
            let length = slope.iter().map(|value| value * value).sum::<f32>().sqrt();
            let moved = |step: f32| {
                let mut learned = values(&numbers.learned);
                learned[from..].iter_mut().zip(&slope).for_each(|(number, slope)| *number += step * slope / length);
                run(&Numbers { learned: vector(learned, &device), ..numbers.clone() }).0
            };
            const STEP: f32 = 0.0005;
            let change: f64 =
                moved(STEP).iter().zip(moved(-STEP)).map(|(after, before)| f64::from(after - before)).sum();
            let measured = change / f64::from(2.0 * STEP);
            assert!((measured / f64::from(length) - 1.0).abs() < 0.03, "{from} : {length}, mesurée {measured}");
            from += slope.len();
        }
        assert_eq!(from, numbers.learned.dims()[0]);
    }
}
