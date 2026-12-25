//! N'importe quelle suite d'entrées, même absurde, doit laisser le jeu debout.

use std::collections::BTreeMap;

use aimlabs_core::behavior::{Recording, Reference, report};
use aimlabs_core::bench::{AimConfig, BenchConfig, BenchPlayer, CrossingConfig, CrossingSpeeds, SituationsConfig};
use aimlabs_core::bot::{BotCommand, ImageGeometry, TimedCommand};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{Act, ArenaSettings, Controls, Loadout, Path, RangeSettings, Rules, Settings, Stage};
use aimlabs_core::sim::{Held, Pressed, Sim, Step};
use glam::Vec2;
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg32;

fn a_demand(rng: &mut Pcg32) -> GameCommand {
    let length = |rng: &mut Pcg32| [0.0, 0.3, 4.0, 25.0, 1e4][rng.random_range(0..5)];
    let target = || ["jett", "mannequin-2", "personne"];
    match rng.random_range(0..15) {
        0 => GameCommand::SetStage([Stage::Showcase, Stage::Range, Stage::Arena][rng.random_range(0..3)]),
        1 => GameCommand::SetRange(RangeSettings {
            target: target()[rng.random_range(0..3)].into(),
            path: [Path::Still, Path::Line, Path::Square, Path::Circle][rng.random_range(0..4)],
            size: length(rng),
            speed: length(rng),
            distance: length(rng),
        }),
        2 => GameCommand::SetArena(ArenaSettings {
            target: target()[rng.random_range(0..3)].into(),
            acts: Act::ALL[..rng.random_range(0..4)].to_vec(),
            distance: length(rng),
            seed: None,
        }),
        3 => GameCommand::SetLoadout(Loadout {
            weapon: ["vandal", "operator", "rien"][rng.random_range(0..3)].into(),
            ..Loadout::default()
        }),
        4 => GameCommand::SetRules(Rules { look: rng.random(), fire: rng.random(), ..Rules::default() }),
        5 => GameCommand::SetRecording(rng.random()),
        6 => GameCommand::Reset,
        7 | 8 => GameCommand::Arm(rng.random()),
        9 => GameCommand::StopBench,
        10 => {
            let speeds = CrossingSpeeds::Limit { passes: 2, slowest: 2.0, fastest: 50.0 };
            let bench = BenchConfig::Crossing(CrossingConfig { speeds, ..CrossingConfig::default() });
            GameCommand::StartBench { bench, player: anyone(rng) }
        }
        11 => {
            let bench = BenchConfig::Situations(SituationsConfig { trials: 1, ..SituationsConfig::default() });
            GameCommand::StartBench { bench, player: anyone(rng) }
        }
        12 => {
            let bench = BenchConfig::Aim(AimConfig { acquisitions: 2, ..AimConfig::default() });
            GameCommand::StartBench { bench, player: anyone(rng) }
        }
        13 => GameCommand::SetControls(Controls {
            sensitivity: [0.0, 0.2, 1.0, 40.0][rng.random_range(0..4)],
            ..Controls::default()
        }),
        _ => GameCommand::Quit,
    }
}

fn anyone(rng: &mut Pcg32) -> BenchPlayer {
    [BenchPlayer::Human, BenchPlayer::Bot, BenchPlayer::Oracle][rng.random_range(0..3)]
}

fn a_decision(rng: &mut Pcg32, frame: u64) -> BotCommand {
    let frame = (frame + 2).saturating_sub(rng.random_range(0..2000));
    match rng.random_range(0..6) {
        0 => BotCommand::Turn { right: rng.random_range(-500.0..500.0), up: rng.random_range(-500.0..500.0) },
        1 => BotCommand::AimAt { frame, x: rng.random_range(-1e4..1e4), y: rng.random_range(-1e4..1e4) },
        2 => BotCommand::Fire,
        3 => BotCommand::FireAt { frame, after_us: rng.random_range(0..500_000) },
        4 => BotCommand::HoldFire,
        _ => BotCommand::Mark { frame },
    }
}

#[test]
fn nothing_that_can_be_asked_breaks_the_game() {
    let screen = ImageGeometry { width: 640, height: 360, focal: 235.0 };
    for seed in 0..15 {
        let mut rng = Pcg32::seed_from_u64(seed);
        let mut sim = Sim::new(Roster::default(), Settings::default());
        let (mut now, mut frame) = (0.0, 0);
        for _ in 0..1500 {
            match rng.random_range(0..60) {
                0 => sim.set_playing(rng.random()),
                1 => sim.bot_connected([None, Some("a"), Some("b")][rng.random_range(0..3)]),
                2..5 => drop(sim.apply(a_demand(&mut rng))),
                _ => {}
            }
            // Des pas de toute durée, et une horloge qui recule parfois.
            now += [0.0, 0.001, 0.007, 0.016, 0.3, -0.01][rng.random_range(0..6)];
            let count = rng.random_range(0..4);
            let commands: Vec<TimedCommand> = (0..count)
                .map(|_| {
                    let at = now + rng.random_range(-0.05..0.05);
                    TimedCommand { at, command: a_decision(&mut rng, frame) }
                })
                .collect();
            let held = Held {
                forward: rng.random(),
                left: rng.random(),
                right: rng.random(),
                sprint: rng.random(),
                fire: rng.random(),
                assist: rng.random(),
                ..Held::default()
            };
            let pressed = Pressed { fire: rng.random(), jump: rng.random(), reload: rng.random_bool(0.02) };
            let mouse = Vec2::new(rng.random_range(-900.0..900.0), rng.random_range(-900.0..900.0));
            let report = sim.step(Step { now, mouse, held, pressed, commands: &commands });
            assert!(report.frame > frame, "les numéros d'image se suivent");
            frame = report.frame;
            if rng.random() {
                sim.image_sent(frame, screen);
            }

            let view = sim.view();
            assert!(view.eye.is_finite() && view.eye.y >= 1.65 && view.yaw.is_finite(), "{view:?}");
            assert!(view.pitch.to_degrees().abs() <= 89.001, "{view:?}");
            assert!(sim.truth(screen).targets.iter().all(|target| (0.0..=1.0).contains(&target.visible)));
            assert!(sim.stats().hits <= sim.stats().shots);
            assert!(sim.commands().refused <= sim.commands().received);
            if let Some(bench) = sim.bench() {
                assert!((0.0..=1.0).contains(&bench.progress) && bench.succeeded <= bench.done, "{bench:?}");
            }
        }
        // Tout ce qui a été enregistré se relit et s'analyse.
        sim.apply(GameCommand::StopBench).expect("s'arrêter est toujours permis");
        let mut sessions: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        for chunk in sim.take_recording() {
            sessions.entry(chunk.session).or_default().extend(chunk.bytes);
        }
        for file in sessions.values() {
            let recording = Recording::read(&file[..]).expect("un fichier que le jeu vient d'écrire");
            let report = report("partie", 0, &recording, &Reference::default());
            assert!(report.session.hits <= report.session.shots, "{report:?}");
            assert!(report.reactions.delays_ms.iter().all(|delay| *delay >= 0.0), "{report:?}");
            assert!(report.measures.iter().flat_map(|measure| measure.value).all(f32::is_finite), "{report:?}");
        }
    }
}

/// Le jeu la garde dans une ressource que plusieurs fils consultent.
#[test]
fn the_simulation_can_be_shared_between_threads() {
    fn check<T: Send + Sync>() {}
    check::<Sim>();
}
