//! Le registre des images : ce que montrait chacune des dernières, pour juger et exécuter ce qu'un programme en dit.

use std::collections::VecDeque;

use crate::bot::ImageGeometry;
use crate::hit::Zone;
use crate::view::View;

/// Secondes gardées, bien davantage que le retard d'un programme utile : au-delà, ses commandes ne se rapportent plus à rien.
const KEPT: f64 = 1.0;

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
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Frames {
    kept: VecDeque<Frame>,
}

impl Frames {
    /// Les numéros se suivent à partir de 1 : zéro n'est aucune image.
    pub fn push(&mut self, at: f64, view: View, on_target: Option<(usize, Zone)>) -> Frame {
        let id = self.kept.back().map_or(1, |last| last.id + 1);
        while self.kept.front().is_some_and(|oldest| at - oldest.at > KEPT) {
            self.kept.pop_front();
        }
        let frame = Frame { id, at, view, on_target, image: None };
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
