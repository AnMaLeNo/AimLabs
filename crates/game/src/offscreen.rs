//! Le jeu sans fenêtre : la même boucle, aussi vite que la machine le peut.

use aimlabs_core::run::Run;
use aimlabs_lab::Lab;

use crate::clock::Clock;
use crate::engine::{Engine, Graphics};
use crate::play::{Opening, Play};
use crate::{GameError, GameOptions};

pub fn run(lab: &Lab, options: GameOptions, size: [u32; 2]) -> Result<Option<Run>, GameError> {
    let GameOptions { settings, roster, bot_port, trial, mut watch, .. } = options;
    let clock = Clock::start();
    let (graphics, _) = Graphics::open(None)?;
    let mut play = Play::open(lab, clock, Opening { roster, settings, bot_port, gpu: graphics.name() })?;
    let mut engine = Engine::new(graphics, play.server(), clock, size)?;
    let sitting = trial.is_some();
    if let Some(trial) = trial {
        play.sit(trial)?;
    }
    let ending = loop {
        engine.wait_for_room()?;
        let shown = play.step(size);
        let sent = engine.draw(shown);
        engine.await_image(sent);
        let watched_enough =
            watch.as_mut().is_some_and(|watch| engine.take_finished().into_iter().any(|times| watch(times).is_break()));
        if let Some(ending) = play.take_ending().filter(|_| sitting) {
            break ending;
        }
        if play.is_quitting() || watched_enough {
            break None;
        }
    };
    play.close();
    Ok(ending)
}
