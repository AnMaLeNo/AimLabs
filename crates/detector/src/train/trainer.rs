//! L'apprentissage, vu de dehors.

use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use burn_tensor::{DType, Device, FloatDType, Int, Tensor, TensorData};
use half::f16;
use half::slice::HalfFloatSliceExt;
use rand_pcg::Pcg32;
use rayon::prelude::*;
use safetensors::tensor::SafeTensors;
use serde::{Deserialize, Serialize};

use super::learner::{Learner, Numbers, State, values};
use super::sample::Sample;
use super::score::Score;
use super::targets::{self, FIELDS, MASKS};
use super::variation::{Look, cut, draw_view};
use super::view::View;
use crate::decode::Decoder;
use crate::engine::Engine;
use crate::evaluation::EvaluationRow;
use crate::maps::{CELL, Maps, PLANES};
use crate::model::{Card, Model, Packed, floats, write_whole};
use crate::net::Net;
use crate::plan::{COARSEST, Plan, Size};
use crate::weights::Weights;
use crate::{Detector, Error};

/// Comment apprendre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    /// Le nom du modèle qui en sortira.
    pub name: String,
    pub size: Size,
    /// Côté du carré que le réseau voit en apprenant, en pixels : un multiple de 32. Des échantillons plus grands en montrent
    /// chaque fois une autre partie.
    pub side: u32,
    /// Images par lot.
    pub batch: usize,
    /// Lots à apprendre.
    pub steps: u32,
    /// Le pas d'apprentissage à son plus haut. Il y monte pendant les premiers lots, puis redescend jusqu'à presque rien.
    pub rate: f64,
    pub seed: u64,
}

impl Recipe {
    /// Combien de lots ont appris les modèles livrés.
    pub const STEPS: u32 = 25_000;

    /// Celle des modèles livrés.
    pub fn new(name: impl Into<String>, size: Size) -> Self {
        Self { name: name.into(), size, side: 256, batch: 64, steps: Self::STEPS, rate: 3e-3, seed: 1 }
    }

    /// Le pas d'apprentissage du lot numéro `step`.
    fn rate(&self, step: u32) -> f64 {
        let (step, steps) = (f64::from(step), f64::from(self.steps));
        let rise = ((step + 1.0) / (steps / 20.0).clamp(1.0, 500.0)).min(1.0);
        let fall = 0.5 * (1.0 + (std::f64::consts::PI * step / steps).cos());
        self.rate * rise * (0.01 + 0.99 * fall)
    }
}

/// Prépare les lots d'un apprentissage. Il ne touche pas au réseau : un autre fil peut s'en charger pendant que la carte
/// apprend des lots précédents, et c'est ce qui la garde occupée.
#[derive(Debug, Clone)]
pub struct Tutor {
    recipe: Recipe,
    device: Device,
}

impl Tutor {
    /// Prépare le lot numéro `step`, sur tous les cœurs, et l'envoie à la carte : chaque image est vue autrement (un autre
    /// carré, un miroir, plus ou moins de lumière et de netteté), et reçoit ce que le réseau devrait en dire.
    ///
    /// # Panics
    /// Si un échantillon est plus petit que [`Recipe::side`].
    pub fn prepare<S: AsRef<Sample> + Sync>(&self, step: u32, samples: &[S]) -> Batch {
        let (count, side) = (samples.len(), self.recipe.side as usize);
        let grid = side / CELL;
        let area = grid * grid;
        let mut images = vec![0; count * side * side * 3];
        let mut masks = vec![0; count * MASKS * area];
        let mut fields = vec![f16::ZERO; count * FIELDS * area];
        let each_image = images.par_chunks_exact_mut(side * side * 3);
        let each_masks = masks.par_chunks_exact_mut(MASKS * area);
        let each_fields = fields.par_chunks_exact_mut(FIELDS * area);
        each_image.zip(each_masks).zip(each_fields).zip(samples).enumerate().for_each(
            |(index, (((image, masks), fields), sample))| {
                // Le même lot, repris après une interruption, donne les mêmes variations.
                let mut rng = Pcg32::new(self.recipe.seed ^ u64::from(step) << 32, index as u64);
                let view = draw_view(sample.as_ref(), side, &mut rng);
                cut(view, image);
                Look::draw(&mut rng).apply(image, side);
                let mut answers = vec![0.0; fields.len()];
                targets::write(view, masks, &mut answers);
                fields.convert_from_f32_slice(&answers);
            },
        );
        let fields = TensorData::new(fields, [count, FIELDS, grid, grid]);
        Batch {
            images: bytes(images, [count, side, side, 3], &self.device),
            masks: bytes(masks, [count, MASKS, grid, grid], &self.device),
            fields: Tensor::from_data(fields, (&self.device, DType::F16)),
        }
    }
}

/// Un lot prêt à être appris, dans la mémoire de la carte : voir [`Tutor::prepare`].
pub struct Batch {
    /// Les couleurs en dernier.
    images: Tensor<4, Int>,
    /// Plan par plan, comme les champs.
    masks: Tensor<4, Int>,
    fields: Tensor<4>,
}

impl Batch {
    /// Les images telles que le réseau les lit, les masques, les autres réponses attendues.
    pub(super) fn open(self) -> [Tensor<4>; 3] {
        [colors(self.images), self.masks.cast(FloatDType::F32), self.fields.cast(FloatDType::F32)]
    }
}

fn bytes(values: Vec<u8>, shape: [usize; 4], device: &Device) -> Tensor<4, Int> {
    Tensor::from_data(TensorData::new(values, shape), (device, DType::U8))
}

/// Des octets rouge, vert, bleu à ce que lit le réseau : des nombres de 0 à 1.
fn colors(images: Tensor<4, Int>) -> Tensor<4> {
    images.cast(FloatDType::F32).div_scalar(255.0)
}

/// Un apprentissage en cours.
///
/// ```no_run
/// # use aimlabs_detector::{Engine, Size, train::{Recipe, Sample, Trainer}};
/// # fn samples(step: u32) -> Vec<Sample> { vec![] }
/// let mut trainer = Trainer::new(Recipe::new("essai", Size::Small), None, Engine::Auto)?;
/// let tutor = trainer.tutor();
/// while let Some(step) = trainer.next_step() {
///     trainer.learn(tutor.prepare(step, &samples(step)));
///     if step % 100 == 0 {
///         println!("{step} : {}", trainer.loss());
///         trainer.save("essai.apprentissage")?;
///     }
/// }
/// trainer.model().save("essai.safetensors")?;
/// # Ok::<(), aimlabs_detector::Error>(())
/// ```
pub struct Trainer {
    recipe: Recipe,
    learner: Learner,
    device: Device,
    /// Le modèle dont on est parti.
    from: Option<Card>,
    /// Les écarts que la carte a calculés, ou calculera, depuis la dernière fois qu'on les a lus.
    losses: Vec<Tensor<1>>,
    evaluation: Vec<EvaluationRow>,
}

/// L'en-tête d'un apprentissage gardé dans un fichier.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    recipe: Recipe,
    step: u32,
    from: Option<Card>,
}

const SAVED: &str = "aimlabs-training";

impl Trainer {
    /// Commence un apprentissage, de zéro ou à partir d'un modèle de la même taille.
    pub fn new(recipe: Recipe, from: Option<&Model>, engine: Engine) -> Result<Self, Error> {
        if recipe.side == 0 || !(recipe.side as usize).is_multiple_of(COARSEST) {
            return Err(Error::Side(recipe.side));
        }
        if let Some(model) = from.filter(|model| model.card().size != recipe.size) {
            return Err(Error::OtherSize { name: model.card().name.clone() });
        }
        let device = engine.device()?;
        let plan = Plan::new(recipe.size);
        let learner = Learner::new(plan, from.map(Model::weights), recipe.seed, &device);
        let from = from.map(|model| model.card().clone());
        Ok(Self { recipe, learner, device, from, losses: Vec::new(), evaluation: Vec::new() })
    }

    pub fn recipe(&self) -> &Recipe {
        &self.recipe
    }

    /// De quoi préparer ses lots.
    pub fn tutor(&self) -> Tutor {
        Tutor { recipe: self.recipe.clone(), device: self.device.clone() }
    }

    /// Le modèle dont cet apprentissage est parti.
    pub fn from(&self) -> Option<&Card> {
        self.from.as_ref()
    }

    /// Le numéro du prochain lot, ou rien si la recette est finie.
    pub fn next_step(&self) -> Option<u32> {
        let step = self.learner.state.step;
        (step < self.recipe.steps).then_some(step)
    }

    /// Apprend d'un lot. Rend la main dès que la carte graphique a tout ce qu'il lui faut, sans attendre qu'elle ait fini.
    pub fn learn(&mut self, batch: Batch) {
        let rate = self.recipe.rate(self.learner.state.step);
        self.losses.push(self.learner.learn(batch, rate));
    }

    /// L'écart moyen entre les réponses du réseau et la vérité, depuis la dernière fois qu'on l'a demandé. Attend la carte
    /// graphique : le demander à chaque lot ralentirait l'apprentissage.
    pub fn loss(&mut self) -> f32 {
        if self.losses.is_empty() {
            return f32::NAN;
        }
        let losses = Tensor::cat(std::mem::take(&mut self.losses), 0);
        losses.mean().into_scalar()
    }

    /// Juge le modèle sur le milieu de ces images, qu'il ne doit jamais avoir apprises. Sa carte le dira.
    pub fn evaluate(&mut self, samples: &[Sample]) -> &[EvaluationRow] {
        let side = self.recipe.side as usize;
        let folded: Vec<Weights> = self.learner.weights().iter().map(Weights::folded).collect();
        let net = Net::new(&self.learner.plan, &folded, &self.device);
        let grid = side / CELL;
        let (mut score, mut decoder) = (Score::default(), Decoder::default());
        for samples in samples.chunks(16) {
            let mut images = vec![0; samples.len() * side * side * 3];
            images.par_chunks_exact_mut(side * side * 3).zip(samples).for_each(|(image, sample)| {
                cut(View::centered(sample, side), image);
            });
            let images = bytes(images, [samples.len(), side, side, 3], &self.device);
            let answers = net.forward(colors(images));
            let answers = answers.into_data().try_into_vec::<f32>().expect("des f32");
            for (sample, answers) in samples.iter().zip(answers.chunks_exact(PLANES * grid * grid)) {
                score.add(sample, &decoder.decode(Maps::packed(answers, grid)));
            }
        }
        self.evaluation = score.rows();
        &self.evaluation
    }

    /// Le modèle tel qu'il est à présent.
    pub fn model(&self) -> Model {
        let card = Card {
            name: self.recipe.name.clone(),
            size: self.recipe.size,
            side: self.recipe.side,
            steps: self.from.as_ref().map_or(0, |from| from.steps) + self.learner.state.step,
            created_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs()),
            evaluation: self.evaluation.clone(),
        };
        Model::new(card, self.learner.weights())
    }

    /// Garde l'apprentissage dans un fichier, pour le reprendre plus tard exactement où il en est.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let path = path.as_ref();
        let State { step, numbers, average, first, second } = &self.learner.state;
        let tensors = [
            ("learned", &numbers.learned),
            ("measured", &numbers.measured),
            ("average.learned", &average.learned),
            ("average.measured", &average.measured),
            ("first", first),
            ("second", second),
        ];
        let tensors = tensors.map(|(name, numbers)| (name, Packed::floats(&values(numbers))));
        let saved = Saved { recipe: self.recipe.clone(), step: *step, from: self.from.clone() };
        let header = serde_json::to_string(&saved).expect("une recette s'écrit en JSON");
        let header = HashMap::from([(SAVED.to_owned(), header)]);
        let bytes = safetensors::serialize(tensors.iter().map(|(name, numbers)| (name, numbers)), Some(header));
        let bytes = bytes.expect("des tableaux bien formés");
        write_whole(path, &bytes).map_err(|source| Error::File { path: path.into(), source })
    }

    /// Reprend un apprentissage gardé par [`Trainer::save`].
    pub fn resume(path: impl AsRef<Path>, engine: Engine) -> Result<Self, Error> {
        let path = path.as_ref();
        let device = engine.device()?;
        let bytes = std::fs::read(path).map_err(|source| Error::File { path: path.into(), source })?;
        Self::parse(&bytes, device).map_err(|reason| Error::BadModel { path: path.into(), reason })
    }

    fn parse(bytes: &[u8], device: Device) -> Result<Self, String> {
        let (_, header) = SafeTensors::read_metadata(bytes).map_err(|error| error.to_string())?;
        let header = header.metadata().as_ref().and_then(|metadata| metadata.get(SAVED));
        let header = header.ok_or("ce n'est pas un apprentissage")?;
        let Saved { recipe, step, from } = serde_json::from_str(header).map_err(|error| error.to_string())?;
        let tensors = SafeTensors::deserialize(bytes).map_err(|error| error.to_string())?;
        let read = |name: &str| -> Result<Tensor<1>, String> {
            let numbers = floats(&tensors.tensor(name).map_err(|error| error.to_string())?)?;
            let count = numbers.len();
            Ok(Tensor::from_data(TensorData::new(numbers, [count]), &device))
        };
        let state = State {
            step,
            numbers: Numbers { learned: read("learned")?, measured: read("measured")? },
            average: Numbers { learned: read("average.learned")?, measured: read("average.measured")? },
            first: read("first")?,
            second: read("second")?,
        };
        let learner = Learner::resume(Plan::new(recipe.size), state, &device);
        Ok(Self { recipe, learner, device, from, losses: Vec::new(), evaluation: Vec::new() })
    }
}

/// Juge un modèle tel qu'un programme de visée s'en sert, image par image, sur le milieu d'images qu'il n'a jamais
/// apprises.
pub fn evaluate(detector: &mut Detector, samples: &[Sample]) -> Result<Vec<EvaluationRow>, Error> {
    let side = detector.card().side;
    let mut image = vec![0; 3 * (side * side) as usize];
    let mut score = Score::default();
    for sample in samples {
        cut(View::centered(sample, side as usize), &mut image);
        score.add(sample, &detector.look(&image, side)?);
    }
    Ok(score.rows())
}
