//! Le registre des images : ce que montrait chacune des dernières, pour juger et exécuter ce qu'un programme en dit.

use std::collections::VecDeque;

use crate::bot::ImageGeometry;
use crate::hit::Zone;
use crate::view::View;

/// Secondes pendant lesquelles on se souvient d'une image. Un bot lent, ou une liaison qui hoquette, en cite de vieilles de
/// plusieurs dixièmes de seconde.
const KEPT: f64 = 2.0;
/// Et jamais plus d'images que cela, soit 3 Mo : le jeu en fait trois fois moins en deux secondes, à 5 500 par seconde.
const MOST: usize = 1 << 15;

/// Ce que le registre garde d'une image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub id: u64,
    /// L'instant de ce qu'elle montre.
    pub at: f64,
    pub view: View,
    /// La cible sous le réticule et la partie du corps.
    pub on_target: Option<(usize, Zone)>,
    /// L'image livrée au programme, s'il en a reçu une.
    pub image: Option<ImageGeometry>,
    /// Le programme a déjà dit que la cible y était sous le réticule.
    pub marked: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Frames {
    kept: VecDeque<Frame>,
}

impl Frames {
    /// Les numéros se suivent à partir de 1 : zéro n'est aucune image.
    pub fn push(&mut self, at: f64, view: View, on_target: Option<(usize, Zone)>) -> Frame {
        let id = self.kept.back().map_or(1, |last| last.id + 1);
        while self.kept.len() == MOST || self.kept.front().is_some_and(|oldest| at - oldest.at > KEPT) {
            self.kept.pop_front();
        }
        let frame = Frame { id, at, view, on_target, image: None, marked: false };
        self.kept.push_back(frame);
        frame
    }

    pub fn get(&self, id: u64) -> Option<&Frame> {
        let first = self.kept.front()?.id;
        self.kept.get(usize::try_from(id.checked_sub(first)?).ok()?)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Frame> {
        let first = self.kept.front()?.id;
        self.kept.get_mut(usize::try_from(id.checked_sub(first)?).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    /// Le jeu fait de 30 à 5 500 images par seconde : la mémoire du registre est une durée, pas un nombre d'images.
    #[test]
    fn an_image_is_remembered_for_two_seconds_at_any_frame_rate() {
        let view = View::new(Vec3::ZERO, 0.0, 0.0);
        for rate in [30.0, 500.0, 5500.0] {
            let mut frames = Frames::default();
            let mut last = 0;
            for number in 0..(3.0 * rate) as u32 {
                last = frames.push(f64::from(number) / rate, view, None).id;
            }
            let back = |seconds: f64| last - (seconds * rate) as u64;
            assert_eq!(frames.get(back(1.95)).map(|frame| frame.id), Some(back(1.95)), "à {rate} images/s");
            assert_eq!(frames.get(back(2.1)), None, "à {rate} images/s");
        }
    }

    #[test]
    fn the_registry_never_takes_more_than_its_share_of_memory() {
        let mut frames = Frames::default();
        for number in 0..100_000 {
            frames.push(f64::from(number) * 1e-6, View::new(Vec3::ZERO, 0.0, 0.0), None);
        }
        assert_eq!(frames.kept.len(), MOST);
        assert!(MOST * size_of::<Frame>() <= 3 << 20, "{} octets par image", size_of::<Frame>());
        assert_eq!(frames.get(100_000).map(|frame| frame.id), Some(100_000));
    }
}
