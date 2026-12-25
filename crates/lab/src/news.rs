//! Ce qui vient d'être gardé ou a changé : des résultats, des parties.

use std::collections::BTreeMap;

use tokio::sync::watch;

/// La dernière version de chaque chose, par nom. Un lecteur lent ne reçoit que la dernière de chacune, mais aucune ne lui
/// échappe.
pub struct News<T>(watch::Sender<Versions<T>>);

struct Versions<T> {
    known: BTreeMap<String, Version<T>>,
    /// Le numéro de la dernière nouvelle.
    last: u64,
}

struct Version<T> {
    /// Zéro : on la connaît, mais ce n'est pas une nouvelle.
    number: u64,
    value: T,
}

impl<T> Default for News<T> {
    fn default() -> Self {
        Self(watch::Sender::new(Versions { known: BTreeMap::new(), last: 0 }))
    }
}

impl<T: Clone + PartialEq> News<T> {
    /// Une chose vient d'apparaître.
    pub fn announce(&self, name: &str, value: T) {
        self.0.send_modify(|versions| versions.tell(name, value));
    }

    /// Ce qu'on constate d'une chose qui était peut-être déjà là : ce n'est une nouvelle que si elle a changé.
    pub fn observe(&self, name: &str, value: &T) {
        self.0.send_if_modified(|versions| match versions.known.get(name) {
            Some(known) if known.value == *value => false,
            Some(_) => {
                versions.tell(name, value.clone());
                true
            }
            None => {
                versions.known.insert(name.to_owned(), Version { number: 0, value: value.clone() });
                false
            }
        });
    }

    /// Elle n'existe plus : ceux qui ne l'ont pas encore lue ne la verront pas.
    pub fn forget(&self, name: &str) {
        self.0.send_if_modified(|versions| {
            versions.known.remove(name);
            false
        });
    }

    /// Un lecteur de ce qui arrivera désormais.
    pub fn reader(&self) -> Reader<T> {
        let feed = self.0.subscribe();
        let read = feed.borrow().last;
        Reader { feed, read }
    }
}

impl<T> Versions<T> {
    fn tell(&mut self, name: &str, value: T) {
        self.last += 1;
        self.known.insert(name.to_owned(), Version { number: self.last, value });
    }
}

pub struct Reader<T> {
    feed: watch::Receiver<Versions<T>>,
    /// Le numéro de la dernière nouvelle lue.
    read: u64,
}

impl<T: Clone> Reader<T> {
    /// Attend la nouvelle suivante, dans l'ordre. L'attente peut être abandonnée et reprise.
    pub async fn next(&mut self) -> T {
        loop {
            if let Some(value) = self.unread() {
                return value;
            }
            if self.feed.changed().await.is_err() {
                // Le labo se ferme : il n'y aura plus de nouvelles.
                std::future::pending::<()>().await;
            }
        }
    }

    fn unread(&mut self) -> Option<T> {
        let versions = self.feed.borrow_and_update();
        let unread = versions.known.values().filter(|version| version.number > self.read);
        let Version { number, value } = unread.min_by_key(|version| version.number)?;
        self.read = *number;
        Some(value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tout ce qu'un lecteur n'a pas encore lu, dans l'ordre où il le recevrait.
    fn rest(reader: &mut Reader<u32>) -> Vec<u32> {
        std::iter::from_fn(|| reader.unread()).collect()
    }

    #[test]
    fn only_what_appears_or_changes_is_news() {
        let news = News::default();
        let mut reader = news.reader();
        // La liste, lue pour la première fois : rien n'a changé.
        news.observe("a", &1);
        news.observe("b", &2);
        assert!(rest(&mut reader).is_empty());
        news.announce("c", 3);
        news.observe("a", &10);
        news.observe("b", &2);
        news.observe("c", &3);
        assert_eq!(rest(&mut reader), [3, 10]);
        assert!(rest(&mut reader).is_empty());
        // Un lecteur qui arrive n'apprend que la suite.
        let mut late = news.reader();
        news.announce("d", 4);
        assert_eq!((rest(&mut late), rest(&mut reader)), (vec![4], vec![4]));
    }

    #[test]
    fn a_slow_reader_gets_the_last_version_of_each_thing() {
        let news = News::default();
        let mut slow = news.reader();
        for round in 0..100 {
            for thing in 0..50 {
                news.announce(&thing.to_string(), 1000 * round + thing);
            }
        }
        assert_eq!(rest(&mut slow), (0..50).map(|thing| 99_000 + thing).collect::<Vec<_>>());
        // Ce qui a disparu avant d'être lu ne se lit pas.
        news.announce("0", 1);
        news.announce("1", 2);
        news.forget("0");
        assert_eq!(rest(&mut slow), [2]);
    }
}
