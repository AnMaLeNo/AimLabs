//! L'écart entre ce que dit le réseau et ce qu'il devrait dire.

use burn_tensor::Tensor;

use super::targets;
use crate::maps::{ANCHOR, AXES, HEAD, HEADED, PERSON, PLACE, POINTS, VOTE};

/// L'importance de chaque question, à côté des masques, qui valent 1. Ce sont eux qui décident d'un tir ; une grandeur à
/// deviner tire toujours aussi fort sur le réseau, même presque juste, et prendrait toute la place.
const ANCHOR_SHARE: f64 = 0.3;
const HEADED_SHARE: f64 = 0.1;
const PLACE_SHARE: f64 = 0.1;
const AXES_SHARE: f64 = 0.05;
const VOTE_SHARE: f64 = 0.05;

pub(super) struct Loss {
    /// L'écart, qui tend vers zéro quand le réseau apprend.
    pub value: Tensor<1>,
    /// Sa pente, pour chaque nombre de la réponse. Celle des questions à oui ou non n'est pas celle de `value` : voir
    /// [`Questions::ask`].
    pub slope: Tensor<4>,
}

/// `answers` : la sortie du réseau. `masks` et `fields` : ce que [`targets::write`] a écrit pour chaque image.
pub(super) fn loss(answers: Tensor<4>, masks: Tensor<4>, fields: Tensor<4>) -> Loss {
    let points = POINTS * POINTS;
    let field = |plane: usize, count: usize| fields.clone().narrow(1, plane, count);
    let mask = |plane: usize| masks.clone().narrow(1, plane, points);
    let shared = |plane: usize, share: f64| field(plane, 1).mul_scalar(share);
    let each = 1.0 / points as f64;

    let mut questions = Questions { answers, slopes: Vec::new(), values: Vec::new() };
    questions.ask(PERSON, mask(0), shared(targets::FOCUS, each));
    questions.ask(HEAD, mask(points), shared(targets::FOCUS + 1, each));
    questions.ask(ANCHOR, field(targets::ANCHOR, 1), shared(targets::ANCHOR_FOCUS, ANCHOR_SHARE));
    questions.ask(HEADED, field(targets::HEADED, 1), shared(targets::NEAR, HEADED_SHARE));
    questions.measure(PLACE, field(targets::PLACE, 2), shared(targets::PLACE_FOCUS, PLACE_SHARE));
    questions.measure(AXES, field(targets::AXES, 2), shared(targets::AXES_FOCUS, AXES_SHARE));
    questions.measure(VOTE, field(targets::VOTE, 2), shared(targets::VOTE_FOCUS, VOTE_SHARE));
    questions.total()
}

/// Les questions, posées dans l'ordre des plans de la réponse.
struct Questions {
    answers: Tensor<4>,
    slopes: Vec<Tensor<4>>,
    values: Vec<Tensor<1>>,
}

impl Questions {
    /// Des questions auxquelles on répond par oui (1) ou non (0), à partir du plan `plane`.
    ///
    /// La pente est celle de l'entropie croisée, `probabilité - vérité` : le réseau apprend ainsi de vraies probabilités.
    /// L'écart montré est leur carré : sur une carte NVIDIA, le logarithme de l'entropie demanderait un fichier du kit CUDA que
    /// la plupart des machines n'ont pas.
    fn ask(&mut self, plane: usize, truth: Tensor<4>, focus: Tensor<4>) {
        let error = probability(self.answer(plane, &truth)) - truth;
        self.values.push((error.clone() * error.clone() * focus.clone()).sum());
        self.slopes.push(error * focus);
    }

    /// Des grandeurs à deviner.
    fn measure(&mut self, plane: usize, truth: Tensor<4>, focus: Tensor<4>) {
        let error = self.answer(plane, &truth) - truth;
        self.values.push((error.clone().abs() * focus.clone()).sum());
        self.slopes.push(error.sign() * focus);
    }

    fn answer(&self, plane: usize, truth: &Tensor<4>) -> Tensor<4> {
        self.answers.clone().narrow(1, plane, truth.dims()[1])
    }

    fn total(self) -> Loss {
        let images = self.answers.dims()[0] as f64;
        Loss {
            value: Tensor::cat(self.values, 0).sum().div_scalar(images),
            slope: Tensor::cat(self.slopes, 1).div_scalar(images),
        }
    }
}

/// La fonction logistique, à 0,0003 près, sans `exp`.
fn probability(logits: Tensor<4>) -> Tensor<4> {
    // exp(-x) vaut presque (1 - x / 1024) puissance 1024, soit dix carrés.
    let mut decay = logits.clone().abs().div_scalar(-1024.0).add_scalar(1.0).clamp_min(0.0);
    for _ in 0..10 {
        decay = decay.square();
    }
    let sure = decay.add_scalar(1.0).recip();
    // 1 là où le nombre est négatif : la probabilité y est `1 - sure`.
    let negative = logits.lower_scalar(0.0).float();
    (negative - sure).abs()
}

#[cfg(test)]
mod tests {
    use burn_tensor::{Device, TensorData};

    use super::*;
    use crate::maps::PLANES;
    use crate::train::targets::{FIELDS, MASKS};

    /// Une réponse sans aucune erreur a une pente nulle, et chaque erreur pousse dans le bon sens.
    #[test]
    fn the_slope_brings_each_answer_closer_to_the_truth() {
        let device = Device::flex();
        // Une seule case, où tout est vrai et vaut 1, à la même importance.
        let tensor = |values: Vec<f32>| {
            let count = values.len();
            Tensor::<4>::from_data(TensorData::new(values, [1, count, 1, 1]), &device)
        };
        let slope = |answer: f32| {
            let loss = loss(tensor(vec![answer; PLANES]), tensor(vec![1.0; MASKS]), tensor(vec![1.0; FIELDS]));
            (
                loss.value.into_data().try_into_vec::<f32>().unwrap()[0],
                loss.slope.into_data().try_into_vec::<f32>().unwrap(),
            )
        };
        let (far, downhill) = slope(-3.0);
        assert!(downhill.iter().all(|slope| *slope < 0.0), "{downhill:?}");
        // L'entropie croisée tire de toute l'erreur : ici, une réponse à 4,7 % quand il fallait 100 %.
        assert!((downhill[ANCHOR] + ANCHOR_SHARE as f32 * 0.9526).abs() < 1e-3, "{}", downhill[ANCHOR]);
        assert!((downhill[PLACE] + PLACE_SHARE as f32).abs() < 1e-6);
        let (near, flat) = slope(1.0);
        assert!(near < far);
        assert_eq!((flat[PLACE], flat[VOTE + 1]), (0.0, 0.0));
        let (_, uphill) = slope(5.0);
        assert!(uphill[PLACE] > 0.0 && uphill[PERSON] < 0.0 && uphill[PERSON] > downhill[PERSON]);
    }

    #[test]
    fn the_probability_is_the_logistic_function() {
        let device = Device::flex();
        let logits: Vec<f32> = (-120..=120).map(|step| step as f32 / 8.0).collect();
        let tensor = Tensor::<1>::from_data(TensorData::new(logits.clone(), [logits.len()]), &device);
        let given = probability(tensor.reshape([1, 1, 1, -1])).into_data().try_into_vec::<f32>().unwrap();
        for (logit, given) in logits.iter().zip(given) {
            let exact = 1.0 / (1.0 + (-logit).exp());
            assert!((given - exact).abs() < 3e-4, "{logit} : {given} au lieu de {exact}");
        }
    }
}
