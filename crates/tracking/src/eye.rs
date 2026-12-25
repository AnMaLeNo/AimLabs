//! L'œil d'un programme de visée : le détecteur, avec le modèle choisi dans l'interface.

use aimlabs_bridge::Frame;
use aimlabs_detector::{Detector, Engine, Error, Model};

use crate::people::{Part, Sighting};

pub struct Eye {
    detector: Detector,
    model: String,
}

/// Ce que montre une image.
#[derive(Debug, Clone, Default)]
pub struct Glance {
    pub people: Vec<Sighting>,
    /// La probabilité que quelqu'un soit sous le réticule, et que ce soit sa tête.
    pub center: [f32; 2],
}

impl Eye {
    /// Les modèles qu'on peut lui donner : ceux du détecteur, puis ceux qu'on a entraînés dans le labo.
    pub fn models() -> Vec<String> {
        let folder = std::env::var_os("AIMLABS_MODELS").and_then(|folder| std::fs::read_dir(folder).ok());
        let files = folder.into_iter().flatten().flatten().map(|entry| entry.path());
        let trained = files.filter(|path| path.extension().is_some_and(|extension| extension == "safetensors"));
        let trained = trained.filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()));
        let mut trained: Vec<String> = trained.filter(|name| !Model::BUILTIN.contains(&name.as_str())).collect();
        trained.sort();
        Model::BUILTIN.map(str::to_owned).into_iter().chain(trained).collect()
    }

    pub fn open(model: &str) -> Result<Self, Error> {
        Ok(Self { detector: Detector::open(Model::named(model)?, Engine::Auto)?, model: model.to_owned() })
    }

    /// Le modèle qui sert.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Se prépare à des images de `side` pixels de côté : la première n'attendra pas.
    pub fn prepare(&mut self, side: u32) -> Result<(), Error> {
        self.detector.prepare(side)
    }

    /// Regarde une image carrée.
    pub fn look(&mut self, frame: &Frame) -> Result<Glance, Error> {
        let seen = self.detector.look(frame.pixels(), frame.width())?;
        let people = seen.people.iter().map(|person| Sighting {
            body: [person.body.x, person.body.y, person.body.width, person.body.height],
            head: person.head.map(|head| [head.x, head.y, head.half_width, head.half_height]),
            confidence: person.confidence,
        });
        let center = seen.center();
        Ok(Glance { people: people.collect(), center: [center.person, center.head] })
    }
}

impl Glance {
    /// La probabilité que cette partie du corps soit sous le réticule.
    pub fn center(&self, part: Part) -> f32 {
        let [person, head] = self.center;
        if part == Part::Head { head } else { person }
    }
}
