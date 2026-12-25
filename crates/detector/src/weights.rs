//! Ce qu'un réseau a appris, couche par couche, hors de tout moteur.

/// Ce qui évite à la normalisation de diviser par zéro.
pub(crate) const EPSILON: f32 = 1e-5;

/// Ce qu'une couche a appris.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Weights {
    /// Sorties × entrées × hauteur × largeur.
    pub kernel: Vec<f32>,
    /// Ajouté à chaque sortie, à la fin.
    pub bias: Vec<f32>,
    /// La normalisation entre la convolution et le biais. L'apprentissage en a besoin ; pour exécuter le réseau, elle se fond
    /// dans le reste ([`Weights::folded`]).
    pub norm: Option<Norm>,
}

/// Ramène chaque sortie de la convolution à une moyenne nulle et un écart type de `scale`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Norm {
    pub scale: Vec<f32>,
    /// Les sorties de la convolution, mesurées pendant l'apprentissage.
    pub mean: Vec<f32>,
    pub variance: Vec<f32>,
}

impl Weights {
    /// La même couche, sans normalisation.
    pub fn folded(&self) -> Self {
        let Some(norm) = &self.norm else { return self.clone() };
        let gains: Vec<f32> = norm
            .scale
            .iter()
            .zip(&norm.variance)
            .map(|(scale, variance)| scale / (variance + EPSILON).sqrt())
            .collect();
        let each = self.kernel.len() / gains.len();
        let kernel = self
            .kernel
            .chunks_exact(each)
            .zip(&gains)
            .flat_map(|(kernel, gain)| kernel.iter().map(move |weight| weight * gain));
        let bias = self.bias.iter().zip(&norm.mean).zip(&gains).map(|((bias, mean), gain)| bias - mean * gain);
        Self { kernel: kernel.collect(), bias: bias.collect(), norm: None }
    }
}
