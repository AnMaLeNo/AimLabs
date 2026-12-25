//! L'œil d'un programme de visée : le détecteur, avec le modèle choisi dans l'interface.

use std::borrow::Cow;
use std::time::Instant;

use aimlabs_bridge::{DrawnShape, Frame, Game, Tone, Vision};
use aimlabs_detector::{Detector, Engine, Error, Model};

use crate::people::{Part, Sighting};

/// Le côté d'une image que le détecteur accepte est un multiple du premier, et ne dépasse pas le second.
const GRAIN: u32 = 32;
const LARGEST: u32 = 1024;
/// La part de son temps qu'une carte graphique donne au réseau quand elle dessine aussi le jeu. Le reste suffit à l'image
/// suivante, qui est prête quand il a fini celle-ci.
const SHARE: f64 = 0.6;
/// Regards donnés à une image vide pour savoir combien de temps il en faut.
const TRIES: usize = 40;

pub struct Eye {
    detector: Detector,
    model: String,
    /// Images par seconde qu'il peut regarder sur la carte graphique du jeu. Rien s'il n'en occupe pas une.
    shared_rate: Option<f64>,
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

    /// Prêt à regarder des images de `side` pixels de côté : la première n'attendra pas.
    pub fn open(model: &str, side: u32) -> Result<Self, Error> {
        let mut detector = Detector::open(Model::named(model)?, Engine::Auto)?;
        detector.prepare(side)?;
        let shared_rate = match detector.engine() {
            Engine::Cuda => Some(SHARE / look_time(&mut detector, side)?),
            _ => None,
        };
        Ok(Self { detector, model: model.to_owned(), shared_rate })
    }

    /// Le modèle qui sert.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// La même vision, sans demander plus d'images qu'il n'en regardera si la carte graphique dessine aussi le jeu : le réseau
    /// attendrait derrière les autres.
    pub fn paced(&self, vision: Vision, game: &Game) -> Vision {
        let rate = self.shared_rate.filter(|_| !game.is_remote());
        Vision { max_rate: rate.map_or(0.0, |rate| rate as f32), ..vision }
    }

    /// Regarde le plus grand carré que le détecteur accepte au milieu de l'image : elle en est un, sauf sur un petit écran.
    pub fn look(&mut self, frame: &Frame) -> Result<Glance, Error> {
        let (pixels, side, [left, top]) = middle(frame);
        let seen = self.detector.look(&pixels, side)?;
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

    /// De quoi montrer ce qu'il voit par-dessus la partie.
    pub fn outlines(&self) -> Vec<DrawnShape> {
        let outline =
            |[x, y, width, height]: [f32; 4], tone, label| DrawnShape::Box { x, y, width, height, tone, label };
        let outlines = self.people.iter().flat_map(|person| {
            let head = person.head.map(|[x, y, half_width, half_height]| {
                let around = [x - half_width, y - half_height, 2.0 * half_width, 2.0 * half_height];
                outline(around, Tone::Head, String::new())
            });
            let body = outline(person.body, Tone::Seen, format!("{:.0} %", 100.0 * person.confidence));
            [Some(body), head].into_iter().flatten()
        });
        outlines.collect()
    }
}

/// Secondes que prend un regard quand rien ne le gêne : le quart le plus rapide de plusieurs.
fn look_time(detector: &mut Detector, side: u32) -> Result<f64, Error> {
    let blank = vec![0; 3 * side as usize * side as usize];
    let mut times = Vec::with_capacity(TRIES);
    for _ in 0..TRIES {
        let start = Instant::now();
        detector.look(&blank, side)?;
        times.push(start.elapsed().as_secs_f64());
    }
    times.sort_by(f64::total_cmp);
    Ok(times[TRIES / 4])
}

/// Le carré que le détecteur peut regarder au milieu de cette image : ses pixels, son côté, et son coin dans l'image.
fn middle(frame: &Frame) -> (Cow<'_, [u8]>, u32, [f32; 2]) {
    let (width, height) = (frame.width(), frame.height());
    let side = (width.min(height) / GRAIN * GRAIN).min(LARGEST);
    if (width, height) == (side, side) {
        return (Cow::Borrowed(frame.pixels()), side, [0.0; 2]);
    }
    let [left, top] = [(width - side) / 2, (height - side) / 2];
    let columns = 3 * left as usize..3 * (left + side) as usize;
    let rows = frame.rows().skip(top as usize).take(side as usize);
    let pixels = rows.flat_map(|row| &row[columns.clone()]).copied().collect();
    (Cow::Owned(pixels), side, [left as f32, top as f32])
}

#[cfg(test)]
mod tests {
    use aimlabs_bridge::{Angles, ImageGeometry};

    use super::*;

    /// Une image dont chaque pixel dit sa colonne et sa ligne.
    fn frame(width: u32, height: u32) -> Frame {
        let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0])).collect();
        Frame::new(ImageGeometry { width, height, focal: 300.0 }, Angles { yaw: 0.0, pitch: 0.0 }, pixels)
    }

    #[test]
    fn a_square_is_looked_at_as_it_is() {
        let frame = frame(96, 96);
        let (pixels, side, corner) = middle(&frame);
        assert!(matches!(pixels, Cow::Borrowed(_)) && (side, corner) == (96, [0.0; 2]));
    }

    #[test]
    fn a_small_screen_leaves_a_smaller_square_in_the_middle() {
        let frame = frame(120, 90);
        let (pixels, side, corner) = middle(&frame);
        assert_eq!((side, corner), (64, [28.0, 13.0]));
        assert_eq!(
            (pixels.len(), &pixels[..3], &pixels[pixels.len() - 3..]),
            (3 * 64 * 64, &[28, 13, 0][..], &[91, 76, 0][..])
        );
    }
}
