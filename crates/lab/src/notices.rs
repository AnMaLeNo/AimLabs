//! Les avis : ce que la personne doit savoir sans avoir à le chercher. Un disque plein, un fichier abîmé.

use tokio::sync::watch;

/// Chaque avis est montré à toutes les pages ouvertes quand il arrive. S'il n'y en a pas, il attend la première qui
/// s'ouvrira ; les suivantes ne l'apprennent plus.
#[derive(Default)]
pub struct Notices(watch::Sender<Given>);

#[derive(Default)]
struct Given {
    texts: Vec<String>,
    /// Combien ont été montrés au moins une fois.
    shown: usize,
}

impl Notices {
    pub fn give(&self, text: &str) {
        self.0.send_modify(|given| given.texts.push(text.to_owned()));
    }

    pub fn reader(&self) -> Reader {
        let feed = self.0.subscribe();
        let next = feed.borrow().shown;
        Reader { feed, next }
    }

    /// Ce lecteur a vraiment montré tous ceux qu'il a pris.
    pub fn confirm(&self, reader: &Reader) {
        self.0.send_if_modified(|given| {
            given.shown = given.shown.max(reader.next);
            false
        });
    }
}

pub struct Reader {
    feed: watch::Receiver<Given>,
    /// Le numéro du prochain à lire.
    next: usize,
}

impl Reader {
    /// Attend l'avis suivant. L'attente peut être abandonnée et reprise.
    pub async fn next(&mut self) -> String {
        loop {
            if let Some(text) = self.unread() {
                return text;
            }
            if self.feed.changed().await.is_err() {
                // Le labo se ferme : il n'y en aura plus.
                std::future::pending::<()>().await;
            }
        }
    }

    fn unread(&mut self) -> Option<String> {
        let text = self.feed.borrow_and_update().texts.get(self.next).cloned()?;
        self.next += 1;
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest(reader: &mut Reader) -> Vec<String> {
        std::iter::from_fn(|| reader.unread()).collect()
    }

    #[test]
    fn a_notice_waits_for_someone_and_is_not_repeated() {
        let notices = Notices::default();
        notices.give("un");
        // Une page qui part avant de l'avoir reçu ne l'emporte pas avec elle.
        assert_eq!(rest(&mut notices.reader()), ["un"]);
        let mut first = notices.reader();
        assert_eq!(rest(&mut first), ["un"]);
        notices.confirm(&first);
        let mut second = notices.reader();
        assert!(rest(&mut second).is_empty());
        // Ceux qui sont là apprennent tous la suite, même si l'un va plus vite que l'autre.
        notices.give("deux");
        assert_eq!(rest(&mut second), ["deux"]);
        notices.confirm(&second);
        assert_eq!(rest(&mut first), ["deux"]);
    }
}
