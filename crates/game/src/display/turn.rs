//! Le tour de l'écran : un fil attend l'image d'écran suivante à la place du jeu.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// `T` : une image d'écran. Le système n'en prête qu'une à la fois.
pub struct Turns<T> {
    /// Présents jusqu'à la fermeture.
    asks: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
    closing: Arc<AtomicBool>,
    given: Receiver<Option<T>>,
    place: Place<T>,
}

enum Place<T> {
    /// Personne ne l'a demandée.
    Unasked,
    /// Le système n'en a pas encore de libre.
    Awaited,
    Free(T),
}

/// Ce que l'écran répond.
#[derive(Debug, PartialEq, Eq)]
pub enum Turn<T> {
    /// À nous : l'image à remplir.
    Ours(T),
    /// Pas encore.
    Later,
    /// L'écran a changé : il faut le reconfigurer avant de redemander.
    Lost,
}

impl<T: Send + 'static> Turns<T> {
    /// `attempt` attend une image d'écran un moment, pas sans fin : à la fermeture, c'est entre deux essais que le fil finit.
    pub fn new(mut attempt: impl FnMut() -> Turn<T> + Send + 'static) -> io::Result<Self> {
        let (asks, asked) = channel();
        let (gives, given) = channel();
        let closing = Arc::new(AtomicBool::new(false));
        let told = closing.clone();
        let mut acquire = move || {
            while !told.load(Ordering::Relaxed) {
                match attempt() {
                    Turn::Ours(image) => return Some(image),
                    Turn::Later => {}
                    Turn::Lost => break,
                }
            }
            None
        };
        let thread = thread::Builder::new()
            .name("jeu-ecran".into())
            .spawn(move || while asked.recv().is_ok() && gives.send(acquire()).is_ok() {})?;
        Ok(Self { asks: Some(asks), thread: Some(thread), closing, given, place: Place::Unasked })
    }

    /// L'image d'écran, si elle est là avant la fin de `patience` ; sinon, elle reste demandée.
    pub fn take(&mut self, patience: Duration) -> Turn<T> {
        self.wait(patience);
        match std::mem::replace(&mut self.place, Place::Unasked) {
            Place::Free(image) => Turn::Ours(image),
            Place::Awaited => {
                self.place = Place::Awaited;
                Turn::Later
            }
            Place::Unasked => Turn::Lost,
        }
    }

    /// Attend l'image demandée, sans la prendre.
    pub fn wait(&mut self, patience: Duration) {
        if let Place::Awaited = self.place {
            self.place = match self.given.recv_timeout(patience) {
                Ok(Some(image)) => Place::Free(image),
                Err(RecvTimeoutError::Timeout) => Place::Awaited,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => Place::Unasked,
            };
        }
    }

    /// Garde pour plus tard l'image qu'on vient de prendre.
    pub fn keep(&mut self, image: T) {
        self.place = Place::Free(image);
    }

    /// Demande l'image d'écran suivante. À n'appeler qu'après avoir rendu la précédente.
    pub fn ask(&mut self) {
        if self.asks.as_ref().is_some_and(|asks| asks.send(()).is_ok()) {
            self.place = Place::Awaited;
        }
    }
}

impl<T> Drop for Turns<T> {
    /// Le fil finit avant nous : le pilote plante si on ferme la fenêtre pendant qu'il l'attend.
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        self.asks = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const REFRESH: Duration = Duration::from_millis(16);

    /// Un écran qui prête une image numérotée toutes les 16 ms.
    fn screen() -> Turns<u32> {
        let mut number = 0;
        let mut turns = Turns::new(move || {
            thread::sleep(REFRESH);
            number += 1;
            Turn::Ours(number)
        })
        .unwrap();
        assert_eq!(turns.take(Duration::ZERO), Turn::Lost, "rien n'était demandé");
        turns.ask();
        turns
    }

    /// Joue pendant ce temps des images d'une milliseconde. Rend combien il y en a eu, et combien l'écran en a pris.
    fn play(seconds: f64, turns: &mut Turns<u32>, synchronized: bool) -> (u32, u32) {
        let (mut played, mut shown) = (0, 0);
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < seconds {
            thread::sleep(Duration::from_millis(1));
            played += 1;
            if let Turn::Ours(_) = turns.take(Duration::ZERO) {
                shown += 1;
                turns.ask();
            }
            if synchronized {
                turns.wait(Duration::from_secs(1));
            }
        }
        (played, shown)
    }

    #[test]
    fn the_game_does_not_wait_for_the_screen() {
        let (played, shown) = play(0.4, &mut screen(), false);
        assert!(played > 150, "{played} images en 0,4 s");
        assert!((10..=25).contains(&shown), "{shown} montrées");
    }

    #[test]
    fn a_synchronized_game_gives_the_screen_every_image() {
        let (played, shown) = play(0.4, &mut screen(), true);
        assert!((10..=25).contains(&played), "{played} images en 0,4 s");
        assert!(played - shown <= 1, "{shown} montrées sur {played}");
    }

    #[test]
    fn a_screen_that_changed_says_so_once() {
        let mut answers = [Turn::Lost, Turn::Later, Turn::Ours("nouvelle")].into_iter();
        let mut turns = Turns::new(move || answers.next().unwrap()).unwrap();
        turns.ask();
        assert_eq!(turns.take(Duration::from_secs(5)), Turn::Lost);
        turns.ask();
        assert_eq!(turns.take(Duration::from_secs(5)), Turn::Ours("nouvelle"));
        // Prise et pas servie, elle se garde.
        turns.keep("nouvelle");
        assert_eq!(turns.take(Duration::ZERO), Turn::Ours("nouvelle"));
    }

    #[test]
    fn a_window_nothing_shows_can_still_be_closed() {
        let witness = Arc::new(());
        let held = witness.clone();
        let mut turns: Turns<u32> = Turns::new(move || {
            let _held = &held;
            thread::sleep(REFRESH);
            Turn::Later
        })
        .unwrap();
        turns.ask();
        assert_eq!(turns.take(Duration::from_millis(50)), Turn::Later);
        drop(turns);
        assert_eq!(Arc::strong_count(&witness), 1, "le fil tourne encore");
    }
}
