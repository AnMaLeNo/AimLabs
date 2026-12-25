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
    /// Ce dont on descend la pente. Sa valeur ne veut rien dire : voir [`Questions::ask`].
    pub slope: Tensor<1>,
    /// Ce qu'on montre : l'écart, qui tend vers zéro quand le réseau apprend.
    pub value: Tensor<1>,
}

/// `answers` : la sortie du réseau. `masks` et `fields` : ce que [`targets::write`] a écrit pour chaque image.
pub(super) fn loss(answers: Tensor<4>, masks: Tensor<4>, fields: Tensor<4>) -> Loss {
    let points = POINTS * POINTS;
    let answer = |plane: usize, count: usize| answers.clone().narrow(1, plane, count);
    let field = |plane: usize, count: usize| fields.clone().narrow(1, plane, count);
    let mask = |plane: usize| masks.clone().narrow(1, plane, points);

    let mut questions = Questions::default();
    let each = 1.0 / points as f64;
    questions.ask(answer(PERSON, points), mask(0), field(targets::FOCUS, 1).mul_scalar(each));
    questions.ask(answer(HEAD, points), mask(points), field(targets::FOCUS + 1, 1).mul_scalar(each));
    let shared = |plane: usize, share: f64| field(plane, 1).mul_scalar(share);
    questions.ask(answer(ANCHOR, 1), field(targets::ANCHOR, 1), shared(targets::ANCHOR_FOCUS, ANCHOR_SHARE));
    questions.ask(answer(HEADED, 1), field(targets::HEADED, 1), shared(targets::NEAR, HEADED_SHARE));

    questions.measure(answer(PLACE, 2), field(targets::PLACE, 2), shared(targets::PLACE_FOCUS, PLACE_SHARE));
    questions.measure(answer(AXES, 2), field(targets::AXES, 2), shared(targets::AXES_FOCUS, AXES_SHARE));
    questions.measure(answer(VOTE, 2), field(targets::VOTE, 2), shared(targets::VOTE_FOCUS, VOTE_SHARE));
    questions.total(answers.dims()[0])
}

#[derive(Default)]
struct Questions {
    slopes: Vec<Tensor<1>>,
    values: Vec<Tensor<1>>,
}

impl Questions {
    /// Une question à laquelle on répond par oui (1) ou non (0).
    ///
    /// La pente est celle de l'entropie croisée, `probabilité - vérité`, posée à la main : le réseau apprend ainsi de vraies
    /// probabilités. Sur une carte NVIDIA, `exp` et `log` demanderaient un fichier du kit CUDA que la plupart des machines
    /// n'ont pas.
    fn ask(&mut self, answer: Tensor<4>, truth: Tensor<4>, focus: Tensor<4>) {
        let error = probability(answer.clone().detach()) - truth;
        self.values.push((error.clone().square() * focus.clone()).sum());
        self.slopes.push(((error * focus).detach() * answer).sum());
    }

    /// Une grandeur à deviner.
    fn measure(&mut self, answer: Tensor<4>, truth: Tensor<4>, focus: Tensor<4>) {
        let error = ((answer - truth).abs() * focus).sum();
        self.values.push(error.clone().detach());
        self.slopes.push(error);
    }

    fn total(self, images: usize) -> Loss {
        let sum = |parts: Vec<Tensor<1>>| Tensor::cat(parts, 0).sum().div_scalar(images as f64);
        Loss { slope: sum(self.slopes), value: Tensor::cat(self.values, 0).div_scalar(images as f64) }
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
