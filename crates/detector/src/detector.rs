use crate::Error;
use crate::decode::Decoder;
use crate::engine::{Engine, Runner};
use crate::model::{Card, Model};
use crate::plan::{COARSEST, Plan};
use crate::seen::Seen;
use crate::weights::Weights;

/// Un modèle prêt à regarder des images.
pub struct Detector {
    card: Card,
    plan: Plan,
    weights: Vec<Weights>,
    engine: Engine,
    /// Un réseau prêt par taille d'image déjà vue. Il n'y en a presque toujours qu'une.
    runners: Vec<(u32, Box<dyn Runner>)>,
    decoder: Decoder,
}

impl Detector {
    /// Prépare un modèle sur un moteur, pour des images de la taille que sa carte conseille.
    ///
    /// Avec [`Engine::Auto`], c'est le plus rapide de ceux qui marchent ici ; s'il ne reste que le processeur, une ligne sur la
    /// sortie d'erreur dit pourquoi. Un moteur demandé par son nom qui ne marche pas est une erreur.
    ///
    /// Le tout premier lancement sur une carte NVIDIA prend une demi-minute : Burn y cherche les noyaux de calcul les plus
    /// rapides. Il s'en souvient ensuite.
    pub fn open(model: Model, engine: Engine) -> Result<Self, Error> {
        let card = model.card().clone();
        let plan = Plan::new(card.size);
        let weights: Vec<Weights> = model.weights().iter().map(Weights::folded).collect();
        let mut refusal = None;
        for candidate in engine.candidates() {
            match candidate.prepare(&plan, &weights, card.side as usize) {
                Ok(runner) => {
                    if let Some(refusal) = refusal {
                        eprintln!("{refusal}. Le détecteur se rabat sur « {candidate} ».");
                    }
                    let runners = vec![(card.side, runner)];
                    return Ok(Self { card, plan, weights, engine: *candidate, runners, decoder: Decoder::default() });
                }
                Err(error) => refusal = Some(error),
            }
        }
        Err(refusal.expect("il y a toujours un moteur à essayer"))
    }

    /// Le moteur qui sert, jamais [`Engine::Auto`].
    pub fn engine(&self) -> Engine {
        self.engine
    }

    pub fn card(&self) -> &Card {
        &self.card
    }

    /// Regarde une image carrée de `side` pixels de côté, un multiple de 32 : ses pixels ligne par ligne depuis le haut, trois
    /// octets chacun, rouge, vert, bleu.
    ///
    /// Les pixels doivent être ceux de l'écran, sans réduction : le modèle a appris à cette échelle. La taille, elle, est
    /// libre ; la première image d'une taille nouvelle attend que le moteur s'y prépare.
    pub fn look(&mut self, rgb: &[u8], side: u32) -> Result<Seen<'_>, Error> {
        if !(64..=1024).contains(&side) || !(side as usize).is_multiple_of(COARSEST) {
            return Err(Error::Side(side));
        }
        let expected = 3 * side as usize * side as usize;
        if rgb.len() != expected {
            return Err(Error::Pixels { side, expected, found: rgb.len() });
        }
        let known = self.runners.iter().position(|(other, _)| *other == side);
        let index = match known {
            Some(index) => index,
            None => {
                self.runners.push((side, self.engine.prepare(&self.plan, &self.weights, side as usize)?));
                self.runners.len() - 1
            }
        };
        let maps = self.runners[index].1.run(rgb).map_err(|reason| Error::Engine { engine: self.engine, reason })?;
        Ok(self.decoder.decode(maps))
    }
}
