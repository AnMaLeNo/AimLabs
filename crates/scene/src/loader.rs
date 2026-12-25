//! Le chargement en tâche de fond : des fils qui prennent toujours d'abord ce que l'image en cours attend le plus.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use rayon::{ThreadPool, ThreadPoolBuilder};

/// La place d'un modèle : vide tant qu'il est en route, puis lui, ou rien s'il n'a pas pu être lu.
pub(crate) type Slot<T> = Arc<OnceLock<Option<Arc<T>>>>;

/// À quel point un modèle est attendu, du plus pressé au moins pressé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Urgency {
    InHand,
    InSight,
    Elsewhere,
}

/// `S` : ce dont les fils se servent pour charger.
pub(crate) struct Loader<S> {
    /// Chaque chargement en tient une copie jusqu'à ce qu'il soit fini.
    shared: Arc<Shared<S>>,
    threads: ThreadPool,
    /// L'adresse de chaque place que l'image en cours a trouvée vide.
    awaited: HashSet<usize>,
}

struct Shared<S> {
    source: S,
    /// Les modèles demandés dont aucun fil ne s'occupe encore, du premier demandé au dernier.
    requests: Mutex<Vec<Request<S>>>,
    troubles: Mutex<Vec<String>>,
}

struct Request<S> {
    /// L'adresse de la place qui l'attend.
    place: usize,
    urgency: Urgency,
    load: Load<S>,
}

type Load<S> = Box<dyn FnOnce(&Shared<S>) + Send>;

impl<S: Send + Sync + 'static> Loader<S> {
    pub fn new(source: S, threads: usize) -> Self {
        let threads = ThreadPoolBuilder::new().num_threads(threads).thread_name(|index| format!("modèles {index}"));
        Self {
            shared: Arc::new(Shared { source, requests: Mutex::default(), troubles: Mutex::default() }),
            threads: threads.build().expect("des fils pour charger les modèles"),
            awaited: HashSet::new(),
        }
    }

    pub fn source(&self) -> &S {
        &self.shared.source
    }

    /// Une nouvelle image commence : ce qu'elle ne demandera pas n'est plus ni attendu ni pressé.
    pub fn begin_image(&mut self) {
        self.awaited.clear();
        lock(&self.shared.requests).iter_mut().for_each(|request| request.urgency = Urgency::Elsewhere);
    }

    /// Ce modèle, s'il est là ; à la première demande, met `load` sur la liste.
    pub fn fetch<T: Send + Sync + 'static, E: Display + 'static>(
        &mut self,
        slots: &mut HashMap<String, Slot<T>>,
        id: &str,
        urgency: Urgency,
        load: fn(&S, &str) -> Result<T, E>,
    ) -> Option<Arc<T>> {
        if let Some(slot) = slots.get(id) {
            if let Some(loaded) = slot.get() {
                return loaded.clone();
            }
            self.awaited.insert(address(slot));
            if let Some(request) = lock(&self.shared.requests).iter_mut().find(|other| other.place == address(slot)) {
                request.urgency = request.urgency.min(urgency);
            }
            return None;
        }
        let slot = Slot::default();
        slots.insert(id.to_owned(), slot.clone());
        self.awaited.insert(address(&slot));
        let (place, id) = (address(&slot), id.to_owned());
        let load = move |shared: &Shared<S>| {
            let loaded = load(&shared.source, &id).map_err(|error| shared.complain(error.to_string()));
            let _ = slot.set(loaded.ok().map(Arc::new));
        };
        lock(&self.shared.requests).push(Request { place, urgency, load: Box::new(load) });
        let shared = self.shared.clone();
        self.threads.spawn_fifo(move || shared.load_next());
        None
    }

    /// Combien de ces modèles l'image en cours attend encore.
    pub fn missing<T>(&self, slots: &HashMap<String, Slot<T>>) -> usize {
        slots.values().filter(|slot| slot.get().is_none() && self.awaited.contains(&address(slot))).count()
    }

    /// Ce qui n'a pas pu être lu depuis le dernier appel.
    pub fn take_troubles(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.shared.troubles))
    }
}

impl<S> Drop for Loader<S> {
    /// Attend les chargements en cours et abandonne les autres : un programme qui se termine pendant qu'un de ses fils parle à
    /// la carte graphique plante.
    fn drop(&mut self) {
        lock(&self.shared.requests).clear();
        while Arc::strong_count(&self.shared) > 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl<S> Shared<S> {
    /// Garde cette phrase, si une autre ne l'a pas déjà dite : la même panne peut toucher tous les modèles.
    fn complain(&self, trouble: String) {
        let mut troubles = lock(&self.troubles);
        if !troubles.contains(&trouble) {
            troubles.push(trouble);
        }
    }

    /// Charge le plus pressé ; entre deux aussi pressés, le premier demandé.
    fn load_next(&self) {
        let next = {
            let mut requests = lock(&self.requests);
            let first = (0..requests.len()).min_by_key(|&index| requests[index].urgency);
            first.map(|index| requests.remove(index))
        };
        if let Some(request) = next {
            (request.load)(self);
        }
    }
}

/// De quoi reconnaître une place.
fn address<T>(slot: &Slot<T>) -> usize {
    Arc::as_ptr(slot).addr()
}

/// Un fil qui se serait arrêté en tenant une liste ne l'aurait pas laissée à moitié écrite.
pub(crate) fn lock<T>(list: &Mutex<T>) -> MutexGuard<'_, T> {
    list.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ce que les fils ont commencé à charger, dans l'ordre. Tant qu'on tient `gate`, le premier n'avance pas.
    #[derive(Default)]
    struct Source {
        gate: Mutex<()>,
        begun: Mutex<Vec<String>>,
    }

    fn load(source: &Arc<Source>, id: &str) -> Result<(), String> {
        lock(&source.begun).push(id.to_owned());
        drop(lock(&source.gate));
        if id.starts_with("absent") { Err("il n'existe pas".into()) } else { Ok(()) }
    }

    type Slots = HashMap<String, Slot<()>>;

    /// Un chargeur à un seul fil.
    fn loader() -> (Loader<Arc<Source>>, Arc<Source>, Slots) {
        let source = Arc::new(Source::default());
        (Loader::new(source.clone(), 1), source, Slots::new())
    }

    fn until(done: impl Fn() -> bool) {
        while !done() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn what_the_player_looks_at_now_comes_first() {
        let (mut loader, source, mut slots) = loader();
        let gate = lock(&source.gate);
        for id in ["a", "b", "c", "d"] {
            loader.fetch(&mut slots, id, Urgency::InSight, load);
        }
        until(|| lock(&source.begun).len() == 1);
        // Le joueur s'est tourné : il ne voit plus que « d », et il a changé d'arme.
        loader.begin_image();
        loader.fetch(&mut slots, "d", Urgency::InSight, load);
        loader.fetch(&mut slots, "arme", Urgency::InHand, load);
        // Un autre « d », hors de vue, ne rend pas le premier moins pressé.
        loader.fetch(&mut slots, "d", Urgency::Elsewhere, load);
        assert_eq!(loader.missing(&slots), 2, "les autres ne sont plus attendus");
        drop(gate);
        until(|| lock(&source.begun).len() == 5);
        assert_eq!(*lock(&source.begun), ["a", "arme", "d", "b", "c"]);
    }

    #[test]
    fn what_cannot_be_loaded_is_said_once_and_no_longer_awaited() {
        let (mut loader, _, mut slots) = loader();
        for id in ["absent", "absent aussi"] {
            loader.fetch(&mut slots, id, Urgency::InSight, load);
        }
        until(|| loader.missing(&slots) == 0);
        assert_eq!(loader.fetch(&mut slots, "absent", Urgency::InSight, load), None);
        assert_eq!(loader.take_troubles(), ["il n'existe pas"]);
        assert!(loader.take_troubles().is_empty());
    }

    #[test]
    fn leaving_waits_for_the_work_in_progress_and_drops_the_rest() {
        let (mut loader, source, mut slots) = loader();
        let gate = lock(&source.gate);
        for id in ["a", "b", "c"] {
            loader.fetch(&mut slots, id, Urgency::InSight, load);
        }
        until(|| lock(&source.begun).len() == 1);
        std::thread::scope(|scope| {
            let leaving = scope.spawn(move || drop(loader));
            std::thread::sleep(Duration::from_millis(20));
            assert!(!leaving.is_finished(), "« a » se charge encore");
            drop(gate);
        });
        assert_eq!(*lock(&source.begun), ["a"]);
        assert!(slots["a"].get().is_some() && slots["b"].get().is_none());
    }
}
