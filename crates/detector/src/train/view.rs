//! Un carré d'un échantillon, retourné ou non : ce que voit le réseau, et ce qu'il y a dedans.

use super::sample::{Mark, Run, Sample};

/// Points par pixel, dans chaque sens, où l'on sait ce que montre l'image.
pub(super) const DENSITY: usize = Sample::DENSITY;

/// Le carré d'un échantillon que voit le réseau.
#[derive(Debug, Clone, Copy)]
pub(super) struct View<'a> {
    pub sample: &'a Sample,
    /// Son coin supérieur gauche dans l'échantillon, et son côté, en pixels.
    pub left: usize,
    pub top: usize,
    pub side: usize,
    /// La droite et la gauche échangées.
    pub mirrored: bool,
}

impl<'a> View<'a> {
    /// Le milieu de l'échantillon.
    ///
    /// # Panics
    /// S'il est plus petit que cela.
    pub fn centered(sample: &'a Sample, side: usize) -> Self {
        assert!(side <= sample.side, "un échantillon de {} pixels est trop petit pour en montrer {side}", sample.side);
        let edge = (sample.side - side) / 2;
        Self { sample, left: edge, top: edge, side, mirrored: false }
    }

    /// Ce que montre la ligne de points `y`, en points depuis le bord gauche du carré. De gauche à droite, ou l'inverse si le
    /// carré est retourné.
    pub fn row(&self, y: usize) -> impl Iterator<Item = Run> + use<'a> {
        let width = (DENSITY * self.side) as u16;
        let start = (DENSITY * self.left) as u16;
        let last = (DENSITY * self.sample.side) as u16;
        let mirrored = self.mirrored;
        self.sample.surface.row(DENSITY * self.top + y).iter().filter_map(move |run| {
            let (from, to) = if mirrored {
                // Le premier point est au bord droit du carré. À celui de l'échantillon, il n'y en a pas : le dernier le remplace.
                let to = if run.to == last { last + 1 } else { run.to };
                let end = start + width + 1;
                (end.saturating_sub(to), end.saturating_sub(run.from))
            } else {
                (run.from.saturating_sub(start), run.to.saturating_sub(start))
            };
            let to = to.min(width);
            (from < to).then_some(Run { from, to, mark: run.mark })
        })
    }

    /// Ce que montre l'image en ce point, en pixels depuis le coin du carré.
    pub fn at(&self, x: f32, y: f32) -> Mark {
        let [x, y] = [x, y].map(|value| (value * DENSITY as f32).round());
        let inside = 0.0..(DENSITY * self.side) as f32;
        if !inside.contains(&x) || !inside.contains(&y) {
            return Mark::NOTHING;
        }
        let run = self.row(y as usize).find(|run| (run.from..run.to).contains(&(x as u16)));
        run.map_or(Mark::NOTHING, |run| run.mark)
    }
}
