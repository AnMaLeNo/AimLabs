//! L'œil d'un programme de visée : le détecteur, avec le modèle choisi dans l'interface.

use aimlabs_bridge::Frame;
use aimlabs_detector::{Detector, Engine, Error, Model};

use crate::people::{Part, Sighting};

/// Le côté d'une image que le détecteur accepte est un multiple de ce nombre, et ne dépasse pas l'autre.
const GRAIN: u32 = 32;
const LARGEST: u32 = 1024;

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

    /// Regarde le plus grand carré que le détecteur accepte au milieu de l'image : elle en est un, sauf sur un petit écran.
    pub fn look(&mut self, frame: &Frame) -> Result<Glance, Error> {
        let (width, height) = (frame.width(), frame.height());
        let side = (width.min(height) / GRAIN * GRAIN).min(LARGEST);
        let [left, top] = [(width - side) / 2, (height - side) / 2];
        let cropped: Vec<u8>;
        let pixels = if (width, height) == (side, side) {
            frame.pixels()
        } else {
            let columns = 3 * left as usize..3 * (left + side) as usize;
            let rows = frame.rows().skip(top as usize).take(side as usize);
            cropped = rows.flat_map(|row| &row[columns.clone()]).copied().collect();
            &cropped
        };
        let seen = self.detector.look(pixels, side)?;
        let [left, top] = [left as f32, top as f32];
        let people = seen.people.iter().map(|person| Sighting {
            body: [person.body.x + left, person.body.y + top, person.body.width, person.body.height],
            head: person.head.map(|head| [head.x + left, head.y + top, head.half_width, head.half_height]),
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
