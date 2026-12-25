//! Le réseau, décrit une seule fois : chaque moteur l'exécute et l'entraînement l'apprend d'après ce plan.
//!
//! C'est un encodeur et un décodeur convolutifs. L'encodeur réduit l'image de deux en deux jusqu'à des cases de 32 pixels,
//! pour voir quelqu'un en entier ; le décodeur remonte jusqu'aux cases de [`CELL`](crate::maps::CELL) pixels en ajoutant à
//! chaque étage le détail que l'encodeur y avait. Rien n'y dépend de la taille de l'image.

use serde::{Deserialize, Serialize};

/// Combien de nombres le réseau dit de chaque case. Le module `maps` les nomme.
pub(crate) const PLANES: usize = 40;

/// Le côté de l'image doit en être un multiple : l'encodeur la réduit cinq fois de moitié.
pub(crate) const COARSEST: usize = 32;

/// La taille d'un réseau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    Small,
    Large,
}

/// Une convolution, puis une activation : la partie positive. Seule la dernière n'est pas activée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layer {
    pub inputs: usize,
    pub outputs: usize,
    pub kernel: usize,
    pub stride: usize,
    /// Zéros ajoutés autour de ce qu'elle lit, pour ne pas rétrécir.
    pub border: usize,
    pub activated: bool,
}

/// Une étape du calcul. Les valeurs sont numérotées : 0 est l'image, `n` le résultat de l'étape `n - 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// La couche suivante, appliquée à la valeur `from`.
    Convolve { from: usize },
    /// La valeur `deep`, agrandie deux fois (chaque case en donne quatre), plus la valeur `detail`.
    Merge { deep: usize, detail: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Plan {
    pub layers: Vec<Layer>,
    steps: Vec<Step>,
}

/// Ce qui sait calculer les deux sortes d'étapes, sur des valeurs qui lui sont propres.
pub(crate) trait Machine {
    type Value;

    /// Applique la couche numéro `index`.
    fn convolve(&mut self, index: usize, layer: &Layer, from: &Self::Value) -> Self::Value;

    /// Agrandit `deep` deux fois et lui ajoute `detail`.
    fn merge(&mut self, deep: &Self::Value, detail: &Self::Value) -> Self::Value;
}

/// Ce qui sait remonter les mêmes étapes à l'envers, de la pente de la réponse à celle de chaque couche.
#[cfg(feature = "train")]
pub(crate) trait Climber {
    type Slope;

    /// La couche numéro `index` a donné ce dont voici la pente. Rend celle de ce qu'elle a lu, si `wanted`.
    fn convolve(&mut self, index: usize, layer: &Layer, slope: Self::Slope, wanted: bool) -> Option<Self::Slope>;

    /// Un agrandissement et son détail ont donné ce dont voici la pente. Rend celle de ce qui a été agrandi, puis celle du
    /// détail.
    fn merge(&mut self, slope: Self::Slope) -> [Self::Slope; 2];

    fn add(&mut self, a: Self::Slope, b: Self::Slope) -> Self::Slope;
}

impl Plan {
    pub fn new(size: Size) -> Self {
        match size {
            Size::Small => Self::build([16, 32, 64, 96, 128], [1, 1, 1, 0], 48),
            Size::Large => Self::build([32, 64, 96, 128, 192], [1, 1, 1, 0], 64),
        }
    }

    /// `channels` : les canaux à chaque étage de l'encodeur ; `depth` : ses convolutions en plus de celle qui réduit ;
    /// `last` : les canaux avant la réponse.
    fn build(channels: [usize; 5], depth: [usize; 4], last: usize) -> Self {
        let mut plan = Self::default();
        let mut value = plan.convolve(0, 3, channels[0], 3, 2);
        let mut details = Vec::new();
        for (stage, extra) in depth.into_iter().enumerate() {
            let (before, width) = (channels[stage], channels[stage + 1]);
            value = plan.convolve(value, before, width, 3, 2);
            for _ in 0..extra {
                value = plan.convolve(value, width, width, 3, 1);
            }
            details.push((value, width));
        }
        let mut deepest = details.pop();
        while let (Some((deep, wide)), Some((detail, width))) = (deepest, details.pop()) {
            let narrowed = plan.convolve(deep, wide, width, 1, 1);
            let merged = plan.push(Step::Merge { deep: narrowed, detail });
            value = plan.convolve(merged, width, width, 3, 1);
            deepest = Some((value, width));
        }
        value = plan.convolve(value, channels[1], last, 3, 1);
        plan.convolve(value, last, PLANES, 1, 1);
        if let Some(layer) = plan.layers.last_mut() {
            layer.activated = false;
        }
        plan
    }

    pub fn parameters(&self) -> usize {
        self.layers.iter().map(|layer| layer.kernel_len() + layer.outputs).sum()
    }

    /// Fait passer une image dans le réseau et rend sa réponse.
    pub fn run<M: Machine>(&self, machine: &mut M, image: M::Value) -> M::Value {
        let mut values = vec![image];
        let mut layers = self.layers.iter().enumerate();
        for step in &self.steps {
            let value = match *step {
                Step::Convolve { from } => {
                    let (index, layer) = layers.next().expect("une couche par convolution");
                    machine.convolve(index, layer, &values[from])
                }
                Step::Merge { deep, detail } => machine.merge(&values[deep], &values[detail]),
            };
            values.push(value);
        }
        values.swap_remove(values.len() - 1)
    }

    /// Remonte la pente de la réponse jusqu'à la première couche.
    #[cfg(feature = "train")]
    pub fn climb<C: Climber>(&self, climber: &mut C, slope: C::Slope) {
        // Une valeur qui a servi deux fois reçoit la somme de deux pentes.
        let mut slopes: Vec<Option<C::Slope>> = (0..self.steps.len()).map(|_| None).collect();
        slopes.push(Some(slope));
        let mut layers = self.layers.iter().enumerate().rev();
        for step in self.steps.iter().rev() {
            let slope = slopes.pop().flatten().expect("chaque valeur sert à la suite");
            let mut give = |to: usize, slope: C::Slope, climber: &mut C| {
                slopes[to] = Some(match slopes[to].take() {
                    Some(other) => climber.add(other, slope),
                    None => slope,
                });
            };
            match *step {
                Step::Convolve { from } => {
                    let (index, layer) = layers.next().expect("une couche par convolution");
                    // Personne n'a besoin de la pente de l'image.
                    if let Some(slope) = climber.convolve(index, layer, slope, from > 0) {
                        give(from, slope, climber);
                    }
                }
                Step::Merge { deep, detail } => {
                    let [to_deep, to_detail] = climber.merge(slope);
                    give(deep, to_deep, climber);
                    give(detail, to_detail, climber);
                }
            }
        }
    }

    fn convolve(&mut self, from: usize, inputs: usize, outputs: usize, kernel: usize, stride: usize) -> usize {
        self.layers.push(Layer { inputs, outputs, kernel, stride, border: kernel / 2, activated: true });
        self.push(Step::Convolve { from })
    }

    /// Ajoute une étape et rend le numéro de sa valeur.
    fn push(&mut self, step: Step) -> usize {
        self.steps.push(step);
        self.steps.len()
    }
}

impl Layer {
    /// Sorties × entrées × hauteur × largeur du noyau.
    pub fn kernel_shape(&self) -> [usize; 4] {
        [self.outputs, self.inputs, self.kernel, self.kernel]
    }

    pub fn kernel_len(&self) -> usize {
        self.kernel_shape().iter().product()
    }
}
