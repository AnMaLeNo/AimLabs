//! Un échantillon, retourné ou non : ce que voit le réseau, et ce qu'il y a dedans.

use super::sample::{Mark, Run, Sample};

/// Ce que le réseau voit d'un échantillon.
#[derive(Debug, Clone, Copy)]
pub(super) struct View<'a> {
    pub sample: &'a Sample,
    /// La droite et la gauche échangées.
    pub mirrored: bool,
}

impl<'a> View<'a> {
    /// L'échantillon tel quel.
    pub fn of(sample: &'a Sample) -> Self {
        Self { sample, mirrored: false }
    }

    /// Son côté, en pixels.
    pub fn side(&self) -> usize {
        self.sample.side
    }

    /// Marques par pixel, dans chaque sens.
    pub fn density(&self) -> usize {
        self.sample.density
    }

    /// Ce que montre la ligne de points `y`, en points depuis le bord gauche. De gauche à droite, ou l'inverse si l'échantillon
    /// est retourné.
    pub fn row(&self, y: usize) -> impl Iterator<Item = Run> + use<'a> {
        let width = (self.density() * self.side()) as u16;
        let mirrored = self.mirrored;
        self.sample.surface.row(y).iter().filter_map(move |run| {
            if !mirrored {
                return Some(*run);
            }
            // Le premier point passe au bord droit, où il n'y en a pas ; le dernier prend la place du premier, laissée vide.
            let to = if run.to == width { width + 1 } else { run.to };
            let (from, to) = (width + 1 - to, (width + 1 - run.from).min(width));
            (from < to).then_some(Run { from, to, mark: run.mark })
        })
    }

    /// Ce que montre l'image en ce point, en pixels depuis son coin.
    pub fn at(&self, x: f32, y: f32) -> Mark {
        let [x, y] = [x, y].map(|value| (value * self.density() as f32).round());
        let inside = 0.0..(self.density() * self.side()) as f32;
        if !inside.contains(&x) || !inside.contains(&y) {
            return Mark::NOTHING;
        }
        let run = self.row(y as usize).find(|run| (run.from..run.to).contains(&(x as u16)));
        run.map_or(Mark::NOTHING, |run| run.mark)
    }
}
