//! Ce que montre l'interface d'un programme lancé, un bot ou un entraînement : ce qu'il écrit, et ce que le labo en dit.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::api::{LogLine, LogSource};
use crate::lock;
use crate::notices::Notices;

/// Au-delà, les plus anciennes lignes s'en vont, sauf les notes.
const LINES: usize = 2000;
/// Au-delà, la fin d'une ligne est coupée.
const LINE_CHARS: usize = 2000;
/// Un programme bavard n'envoie pas plus souvent ses lignes à un navigateur.
const PACE: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct Journal {
    lines: Mutex<Lines>,
    changed: watch::Sender<()>,
    notices: Notices,
}

#[derive(Default)]
struct Lines {
    kept: VecDeque<Kept>,
    /// Combien de lignes ont été écrites en tout : le numéro de la prochaine.
    written: u64,
    /// Le numéro qui suit la dernière ligne partie faute de place.
    gone: u64,
    /// Combien de fois le journal est reparti de zéro.
    restarts: u64,
}

struct Kept {
    number: u64,
    line: LogLine,
    /// Une note : elle reste quand un autre programme est lancé, et quand la place manque.
    lasting: bool,
}

impl Journal {
    /// Va aussi dans le terminal, pour qui a lancé une épreuve sans ouvrir l'interface.
    pub fn write(&self, from: LogSource, text: &str) {
        tracing::info!(target: "bot", "{text}");
        self.push(from, text, false);
    }

    /// Ce qu'on doit pouvoir retrouver plus tard. Va aussi dans le terminal.
    pub fn note(&self, text: &str) {
        tracing::warn!("{text}");
        self.push(LogSource::Lab, text, true);
    }

    /// Ce que la personne doit savoir tout de suite : l'interface le lui montre, où qu'elle en soit.
    pub fn notice(&self, text: &str) {
        self.note(text);
        self.notices.give(text);
    }

    pub fn notices(&self) -> &Notices {
        &self.notices
    }

    /// Un autre programme va parler : il ne reste que les notes du labo.
    pub fn restart(&self) {
        let mut lines = lock(&self.lines);
        lines.kept.retain(|kept| kept.lasting);
        lines.restarts += 1;
        drop(lines);
        self.changed.send_replace(());
    }

    pub fn reader(self: &Arc<Self>) -> Reader {
        Reader { journal: self.clone(), changed: self.changed.subscribe(), place: None, rest: Instant::now() }
    }

    fn push(&self, from: LogSource, text: &str, lasting: bool) {
        let mut text = text.to_owned();
        if let Some((end, _)) = text.char_indices().nth(LINE_CHARS) {
            text.truncate(end);
            text.push('…');
        }
        let mut lines = lock(&self.lines);
        if lines.kept.len() == LINES {
            let oldest = lines.kept.iter().position(|kept| !kept.lasting).unwrap_or(0);
            if let Some(kept) = lines.kept.remove(oldest) {
                lines.gone = lines.gone.max(kept.number + 1);
            }
        }
        let number = lines.written;
        lines.kept.push_back(Kept { number, line: LogLine { from, text }, lasting });
        lines.written += 1;
        drop(lines);
        self.changed.send_replace(());
    }

    fn since(&self, place: &mut Option<Place>) -> Option<News> {
        let lines = lock(&self.lines);
        let end = Place { restarts: lines.restarts, next: lines.written };
        let from = place.filter(|place| place.restarts == lines.restarts && place.next >= lines.gone);
        if from == Some(end) {
            return None;
        }
        *place = Some(end);
        let known = from.map_or(0, |place| lines.kept.partition_point(|kept| kept.number < place.next));
        let lines = lines.kept.iter().skip(known).map(|kept| kept.line.clone()).collect();
        Some(News { reset: from.is_none(), lines })
    }
}

/// Où en est un lecteur.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Place {
    restarts: u64,
    next: u64,
}

/// Ce qu'un lecteur n'a pas encore vu.
#[derive(Debug, PartialEq, Eq)]
pub struct News {
    /// Ces lignes remplacent toutes les précédentes : le journal est reparti de zéro, ou le lecteur a pris trop de
    /// retard pour qu'on lui donne la suite.
    pub reset: bool,
    pub lines: Vec<LogLine>,
}

/// Un lecteur du journal, à son rythme.
pub struct Reader {
    journal: Arc<Journal>,
    changed: watch::Receiver<()>,
    place: Option<Place>,
    /// Pas de nouvelles avant cet instant.
    rest: Instant,
}

impl Reader {
    /// Attend du nouveau. La première fois, tout ce qui est gardé, même si c'est rien. L'attente peut être abandonnée
    /// et reprise sans rien perdre.
    pub async fn next(&mut self) -> News {
        tokio::time::sleep_until(self.rest).await;
        loop {
            self.changed.mark_unchanged();
            if let Some(news) = self.journal.since(&mut self.place) {
                self.rest = Instant::now() + PACE;
                return news;
            }
            // Le journal vit au moins aussi longtemps que ce lecteur, qui le tient : l'attente ne peut pas échouer.
            let _ = self.changed.changed().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(news: &News) -> Vec<&str> {
        news.lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn a_reader_gets_each_line_once() {
        let journal = Arc::new(Journal::default());
        let mut place = None;
        assert_eq!(journal.since(&mut place), Some(News { reset: true, lines: vec![] }));
        assert_eq!(journal.since(&mut place), None);
        journal.write(LogSource::Output, "un");
        journal.write(LogSource::Output, "deux");
        let news = journal.since(&mut place).unwrap();
        assert_eq!((news.reset, texts(&news)), (false, vec!["un", "deux"]));
        assert_eq!(journal.since(&mut place), None);
    }

    #[test]
    fn a_reader_left_far_behind_starts_over_with_what_is_kept() {
        let journal = Arc::new(Journal::default());
        let mut place = None;
        journal.since(&mut place);
        for number in 0..LINES + 5 {
            journal.write(LogSource::Output, &number.to_string());
        }
        let news = journal.since(&mut place).unwrap();
        assert!(news.reset);
        assert_eq!(news.lines.len(), LINES);
        assert_eq!(news.lines[0].text, "5");
    }

    #[test]
    fn a_note_outlives_a_talkative_program() {
        let journal = Arc::new(Journal::default());
        journal.write(LogSource::Output, "avant");
        journal.note("un fichier était abîmé");
        let mut place = None;
        journal.since(&mut place);
        for number in 0..LINES {
            journal.write(LogSource::Output, &number.to_string());
            // Qui suit de près ne revoit jamais une ligne, et n'en manque aucune.
            let news = journal.since(&mut place).unwrap();
            assert_eq!((news.reset, texts(&news)), (false, vec![number.to_string().as_str()]));
        }
        let kept = journal.since(&mut None).unwrap();
        assert_eq!((kept.lines.len(), texts(&kept)[..2].to_vec()), (LINES, vec!["un fichier était abîmé", "1"]));
    }

    #[test]
    fn a_restart_keeps_only_the_notes() {
        let journal = Arc::new(Journal::default());
        let mut place = None;
        journal.write(LogSource::Output, "du programme d'avant");
        journal.note("un fichier était abîmé");
        journal.since(&mut place);
        journal.restart();
        journal.write(LogSource::Lab, "lancé");
        let news = journal.since(&mut place).unwrap();
        assert_eq!((news.reset, texts(&news)), (true, vec!["un fichier était abîmé", "lancé"]));
    }

    #[test]
    fn a_line_without_end_is_cut() {
        let journal = Arc::new(Journal::default());
        journal.write(LogSource::Output, &"é".repeat(LINE_CHARS + 10));
        let news = journal.since(&mut None).unwrap();
        assert_eq!(news.lines[0].text.chars().count(), LINE_CHARS + 1);
    }
}
