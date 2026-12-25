//! Ce qui attend d'être chargé, et dans quel ordre.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// À quel point un modèle est attendu, du plus pressé au moins pressé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Urgency {
    InHand,
    InSight,
    Elsewhere,
}

/// Les chargements demandés dont personne ne s'occupe encore, du premier demandé au dernier.
#[derive(Debug)]
pub(crate) struct Requests<T>(Mutex<Vec<Request<T>>>);

#[derive(Debug)]
struct Request<T> {
    /// De quoi le reconnaître.
    id: usize,
    urgency: Urgency,
    job: T,
}

impl<T> Default for Requests<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Requests<T> {
    pub fn add(&self, id: usize, urgency: Urgency, job: T) {
        self.list().push(Request { id, urgency, job });
    }

    /// Une nouvelle image commence : n'est pressé que ce qu'elle redemandera.
    pub fn calm_down(&self) {
        self.list().iter_mut().for_each(|request| request.urgency = Urgency::Elsewhere);
    }

    pub fn hurry(&self, id: usize, urgency: Urgency) {
        if let Some(request) = self.list().iter_mut().find(|request| request.id == id) {
            request.urgency = urgency;
        }
    }

    /// Le plus pressé ; entre deux aussi pressés, le premier demandé.
    pub fn next(&self) -> Option<T> {
        let mut list = self.list();
        let index = (0..list.len()).min_by_key(|&index| list[index].urgency)?;
        Some(list.remove(index).job)
    }

    /// Un fil qui se serait arrêté en tenant la liste ne l'aurait pas laissée à moitié écrite.
    fn list(&self) -> MutexGuard<'_, Vec<Request<T>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_player_looks_at_now_comes_first() {
        let requests = Requests::default();
        for figure in 0..3 {
            requests.add(figure, Urgency::InSight, figure);
        }
        // À l'image suivante, il a changé de terrain : il ne voit plus que le troisième, et une arme dans sa main.
        requests.calm_down();
        requests.hurry(2, Urgency::InSight);
        requests.add(3, Urgency::InHand, 3);
        let order: Vec<usize> = std::iter::from_fn(|| requests.next()).collect();
        assert_eq!(order, [3, 2, 0, 1]);
    }
}
