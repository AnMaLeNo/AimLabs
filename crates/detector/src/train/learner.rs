//! Un réseau pendant qu'il apprend : ses nombres, et ce dont la descente se souvient.
//!
//! Tous les nombres de toutes les couches tiennent bout à bout dans un seul tableau : la descente s'écrit alors en quelques
//! lignes, et ne demande à la carte graphique que quelques calculs au lieu de cent.

use burn_tensor::activation::relu;
use burn_tensor::module::{batch_norm_train, conv2d};
use burn_tensor::{Device, Tensor, TensorData};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;

use super::loss::loss;
use super::trainer::Batch;
use crate::maps::{ANCHOR, HEAD, HEADED, PERSON};
use crate::net::{enlarge, options};
use crate::plan::{Layer, Machine, Plan};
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
        let (images, masks, fields) = batch.upload(&self.state.numbers.learned.device().autodiff());
        let mut pass = Pass { numbers: &self.state.numbers, learned: 0, leaves: Vec::new(), measured: Vec::new() };
        let answers = self.plan.run(&mut pass, images);
        let Pass { leaves, measured, .. } = pass;
        let loss = loss(answers, masks, fields);

        let slopes = loss.slope.backward();
        let slope = leaves.iter().map(|leaf| leaf.grad(&slopes).expect("chaque nombre a servi"));
        let slope = Tensor::cat(slope.collect(), 0);
        self.state.descend(slope, &self.decaying, rate);
        self.state.numbers.measured = closer(&self.state.numbers.measured, Tensor::cat(measured, 0), MEASURED_SHARE);
        if self.state.step.is_multiple_of(AVERAGED_EVERY) {
            self.state.settle();
        }
        loss.value.inner()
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
struct Pass<'a> {
    numbers: &'a Numbers,
    /// Combien de nombres appris les couches précédentes ont pris.
    learned: usize,
    /// Ces nombres, tels que la pente les retrouvera.
    leaves: Vec<Tensor<1>>,
    measured: Vec<Tensor<1>>,
}

impl Pass<'_> {
    /// Les `count` nombres suivants.
    fn take(&mut self, count: usize) -> Tensor<1> {
        let leaf = self.numbers.learned.clone().narrow(0, self.learned, count).autodiff().require_grad();
        self.learned += count;
        self.leaves.push(leaf.clone());
        leaf
    }
}

impl Machine for Pass<'_> {
    type Value = Tensor<4>;

    fn convolve(&mut self, _: usize, layer: &Layer, from: &Tensor<4>) -> Tensor<4> {
        let kernel = self.take(layer.kernel_len()).reshape(layer.kernel_shape());
        let bias = self.take(layer.outputs);
        if !layer.activated {
            return conv2d(from.clone(), kernel, Some(bias), options(layer));
        }
        let scale = self.take(layer.outputs);
        let normed = batch_norm_train(conv2d(from.clone(), kernel, None, options(layer)), scale, bias, EPSILON.into());
        self.measured.extend([normed.mean.inner(), normed.variance.inner()]);
        relu(normed.output)
    }

    fn merge(&mut self, deep: &Tensor<4>, detail: &Tensor<4>) -> Tensor<4> {
        enlarge(deep) + detail.clone()
    }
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
