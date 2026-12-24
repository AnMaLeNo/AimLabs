//! Les épreuves de bout en bout, en temps simulé : ce que le jeu en dit quand il les passe lui-même, et quand un
//! programme aux défauts connus les passe.

use std::collections::VecDeque;

use aimlabs_core::bench::{
    AimConfig, BenchConfig, BenchOutcome, BenchPlayer, BenchResult, CrossingConfig, HeadlineUnit, SituationsConfig,
};
use aimlabs_core::bot::{ImageGeometry, TimedCommand};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::Settings;
use aimlabs_core::sim::{Event, Held, Pressed, Report, Sim, Step};
use glam::Vec2;

const IMAGE: ImageGeometry = ImageGeometry { width: 384, height: 384, focal: 703.7 };

/// Joue une épreuve jusqu'au bout, à tant de pas par seconde. `decide` voit chaque image et rend ses commandes.
fn play(
    bench: BenchConfig,
    oracle: bool,
    rate: f64,
    mut decide: impl FnMut(&Sim, &Report) -> Vec<TimedCommand>,
) -> BenchOutcome {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.bot_connected(Some("essai"));
    sim.apply(GameCommand::StartBench { bench, oracle }).expect("une épreuve jouable");
    let mut waiting: VecDeque<TimedCommand> = VecDeque::new();
    for step in 0..(3600.0 * rate) as u64 {
        let now = step as f64 / rate;
        let ready = waiting.iter().take_while(|command| command.at <= now).count();
        let commands: Vec<TimedCommand> = waiting.drain(..ready).collect();
        let report = sim.step(Step {
            now,
            mouse: Vec2::ZERO,
            held: Held::default(),
            pressed: Pressed::default(),
            commands: &commands,
        });
        sim.image_sent(report.frame, IMAGE);
        waiting.extend(decide(&sim, &report));
        for event in report.events {
            if let Event::BenchFinished(outcome) = event {
                return *outcome;
            }
        }
    }
    panic!("l'épreuve ne finit pas : {:?}", sim.bench());
}

fn nobody(_: &Sim, _: &Report) -> Vec<TimedCommand> {
    Vec::new()
}

#[test]
fn the_oracle_reaches_the_ceiling_of_the_crossing() {
    let bench = BenchConfig::Crossing(CrossingConfig::default());
    let outcome = play(bench, true, 500.0, nobody);
    assert_eq!(outcome.player, BenchPlayer::Oracle);
    println!("{:?} en {} s", outcome.headline, outcome.seconds);
    assert_eq!(outcome.headline.unit, HeadlineUnit::MetresPerSecond);
    assert!(outcome.headline.value > 95.0);
}

#[test]
fn the_oracle_hits_in_every_situation() {
    let bench = BenchConfig::Situations(SituationsConfig::default());
    let outcome = play(bench, true, 240.0, nobody);
    let BenchResult::Situations(result) = &outcome.result else { panic!() };
    for trial in &result.trials {
        println!("{trial:?}");
    }
    println!("{:?} en {} s", outcome.headline, outcome.seconds);
    assert_eq!(result.trials.len(), 80);
    assert_eq!(outcome.headline.value, 1.0);
}

#[test]
fn the_oracle_aims_almost_perfectly() {
    let bench = BenchConfig::Aim(AimConfig::default());
    let outcome = play(bench, true, 240.0, nobody);
    println!("{:?} en {} s", outcome.headline, outcome.seconds);
    assert!(outcome.headline.value > 0.9, "{:?}", outcome.headline);
}
