//! L'atelier : il tire des scènes au sort, les fait dessiner, et dit ce que chaque image montre.

use std::iter::once;
use std::ops::Range;
use std::path::Path;

use aimlabs_assets::Catalog;
use aimlabs_core::hit::Zone;
use aimlabs_detector::train::{Mark, RANGES, Sample};
use aimlabs_scene::{Hands, Studio, StudioImage, StudioScene};
use glam::Vec2;
use rayon::prelude::*;

use crate::Error;
use crate::scenes::{Place, World, is_down};

/// Points connus par pixel, dans chaque sens : un suffit pour apprendre, il en faut deux pour juger (voir [`Sample::new`]).
const TO_LEARN: usize = 1;
const TO_JUDGE: usize = 2;
/// Combien d'images d'examen se dessinent d'un coup.
const TOGETHER: usize = 64;

/// De quoi fabriquer des échantillons, tous d'une même taille.
pub struct Workshop {
    world: World,
    studio: Studio,
    side: u32,
}

impl Workshop {
    /// `assets` : le dossier du catalogue des personnages. `side` : le côté des images, en pixels.
    pub fn open(assets: impl AsRef<Path>, side: u32) -> Result<Self, Error> {
        let catalog = Catalog::open(assets.as_ref())?;
        Ok(Self { world: World::new(&catalog), studio: Studio::open(catalog, side)?, side })
    }

    /// Les leçons de ces numéros : tout ce que le jeu peut montrer.
    pub fn lessons(&mut self, numbers: Range<u64>) -> Result<Vec<Sample>, Error> {
        let scenes: Vec<StudioScene> = numbers.map(|number| self.world.lesson(number, self.side)).collect();
        self.draw(&scenes, TO_LEARN)
    }

    /// `count` images d'examen pour chacune des distances où un modèle est jugé : le jeu tel qu'on y joue sur un écran de
    /// `lines` lignes, le réticule près de la tête d'une cible. Aucune leçon ne les montre.
    pub fn exam(&mut self, place: Place, lines: u32, count: usize) -> Result<Vec<Sample>, Error> {
        let numbers = (0..(count * RANGES.len()) as u64).map(|number| (number, RANGES[number as usize % RANGES.len()]));
        let scenes: Vec<StudioScene> =
            numbers.map(|(number, range)| self.world.exam(number, range, place, lines)).collect();
        let mut samples = Vec::with_capacity(scenes.len());
        for scenes in scenes.chunks(TOGETHER) {
            samples.extend(self.draw(scenes, TO_JUDGE)?);
        }
        Ok(samples)
    }

    /// Combien de mains différentes peut avoir le joueur : celles de chaque personnage, avec chaque arme.
    pub fn pairs(&self) -> usize {
        self.world.pairs()
    }

    /// Des images du même jeu sans personne, et les mains que le joueur y a : tout ce que le modèle y voit est faux. Chacune des
    /// [`Workshop::pairs`] vient à son tour.
    pub fn deserted(&mut self, lines: u32, numbers: Range<u64>) -> Result<Vec<(Hands, Sample)>, Error> {
        let scenes: Vec<StudioScene> = numbers.map(|number| self.world.deserted(number, lines)).collect();
        let samples = self.draw(&scenes, TO_LEARN)?;
        Ok(scenes.into_iter().filter_map(|scene| scene.hands).zip(samples).collect())
    }

    /// Le studio dit ce que montre le milieu de chaque pixel ; un échantillon a besoin de points comptés depuis son coin, là où
    /// est le réticule. Chaque scène se dessine donc une fois pour l'image, puis une fois par point, l'image décalée de ce qui
    /// manque pour l'amener au milieu.
    fn draw(&mut self, scenes: &[StudioScene], density: usize) -> Result<Vec<Sample>, Error> {
        let points = density * density;
        let moved = |scene: &StudioScene, point: usize| {
            let step = Vec2::new((point % density) as f32, (point / density) as f32) / density as f32;
            StudioScene { center: scene.center + step - 0.5, ..scene.clone() }
        };
        let drawings: Vec<StudioScene> = scenes
            .iter()
            .flat_map(|scene| once(scene.clone()).chain((0..points).map(move |point| moved(scene, point))))
            .collect();
        let mut images = self.studio.render(&drawings)?;
        let side = self.side as usize;
        let sample = |(scene, images): (&StudioScene, &mut [StudioImage])| {
            let row = density * side;
            let marks: Vec<Mark> = (0..row * row)
                .map(|index| {
                    let (x, y) = (index % row, index / row);
                    let image = &images[1 + y % density * density + x % density];
                    mark(scene, image, y / density * side + x / density)
                })
                .collect();
            let distance = |figure: &aimlabs_scene::Figure| (figure.position - scene.eye).with_y(0.0).length();
            let distances = scene.figures.iter().map(distance).collect();
            Sample::new(side, std::mem::take(&mut images[0].rgb), &marks, distances)
        };
        Ok(scenes.par_iter().zip(images.par_chunks_exact_mut(1 + points)).map(sample).collect())
    }
}

/// Ce que montre le milieu de ce pixel, pour qui veut tirer : une cible abattue ne se touche plus.
fn mark(scene: &StudioScene, image: &StudioImage, pixel: usize) -> Mark {
    match image.at(pixel) {
        Some((_, figure)) if is_down(&scene.figures[figure]) => Mark::NOTHING,
        Some((Zone::Head, figure)) => Mark::head(figure as u8),
        Some((_, figure)) => Mark::body(figure as u8),
        None if image.shows_hands(pixel) => Mark::HANDS,
        None => Mark::NOTHING,
    }
}
