//! Des images de synthèse, tramées sur le processeur, en attendant celles du jeu : les vrais personnages, un ciel, un sol
//! quadrillé et des murs. De quoi entraîner et juger un réseau de bout en bout, pas de quoi le livrer.

mod cast;
mod raster;
mod scene;
mod scenery;

use std::error::Error;
use std::path::Path;

use aimlabs_detector::train::Sample;
use cast::Figure;

pub use scene::Setting;

/// Le petit monde d'où viennent les images.
pub struct Toy {
    cast: Vec<Figure>,
}

impl Toy {
    /// Lit les personnages du catalogue `dir` (`assets/ka`).
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        Ok(Self { cast: cast::load(dir.as_ref())? })
    }

    /// L'image numéro `number`, de `side` pixels de côté : la même à chaque fois.
    pub fn sample(&self, setting: Setting, number: u64, side: usize) -> Sample {
        // ESSAI : des marques moins denses pour apprendre, jamais pour évaluer.
        let thin = if setting == Setting::Anything {
            std::env::var("TOY_THIN").map_or(1, |thin| thin.parse().unwrap())
        } else {
            1
        };
        scene::Scene::draw(&self.cast, setting, number, side).render(side, thin)
    }
}
