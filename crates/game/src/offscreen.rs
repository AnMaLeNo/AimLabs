//! Le jeu sans fenêtre : la même boucle, aussi vite que la machine le peut et que le bot le demande.

use aimlabs_core::run::Run;
use aimlabs_lab::Lab;

use crate::clock::Clock;
use crate::engine::{Engine, Graphics};
use crate::pace::Pace;
use crate::play::{Ending, Opening, Play};
use crate::{FrameTimes, GameError, GameOptions, next_image};

pub fn run(lab: &Lab, options: GameOptions, size: [u32; 2]) -> Result<Option<Run>, GameError> {
    let GameOptions { settings, catalog, bot_port, bot, trial, mut watch, .. } = options;
    let clock = Clock::start();
    let (graphics, _) = Graphics::open(None)?;
    let opening = Opening { catalog: &catalog, settings, bot_port, bot, gpu: graphics.name() };
    let mut play = Play::open(lab, clock, opening)?;
    let mut engine = Engine::new(graphics, catalog, play.server(), clock, size)?;
    let mut pace = Pace::default();
    let sitting = trial.is_some();
    if let Some(trial) = trial {
        play.sit(trial)?;
    }
    let ending = loop {
        let finished = match frame(&mut play, &mut engine) {
            Ok(finished) => finished,
            Err(error) => break Err(error),
        };
        let watched_enough =
            watch.as_mut().is_some_and(|watch| finished.into_iter().any(|times| watch(times).is_break()));
        if let Some(ending) = play.take_ending().filter(|_| sitting) {
            break ending.into_result();
        }
        if play.is_quitting() || watched_enough {
            break Ok(None);
        }
        pace.wait(play.offscreen_fps());
    };
    let last = play.close(ending.as_ref().err());
    Ending::at_closing(ending, last.filter(|_| sitting))
}

/// Une image de plus. Rend celles que la carte graphique a finies entre-temps : gardées, elles s'empileraient sans fin.
fn frame(play: &mut Play, engine: &mut Engine) -> Result<Vec<FrameTimes>, GameError> {
    engine.wait_for_room()?;
    if let Some(drawn) = next_image(play, engine)? {
        engine.await_image(drawn, false);
    }
    Ok(engine.take_finished())
}
