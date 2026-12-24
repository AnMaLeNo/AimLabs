//! Ce que la simulation promet au jeu : la visée, les tirs, les cibles, et un temps vraiment continu.

use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{Path, RangeSettings, Settings};
use aimlabs_core::sim::{Event, Held, Hit, Pressed, Shooter, Sim, Step};
use glam::Vec2;

/// Une cible immobile à dix mètres, en face.
fn facing_a_target() -> Sim {
    let range = RangeSettings { path: Path::Still, ..RangeSettings::default() };
    let mut sim = Sim::new(Roster::default(), Settings { range, ..Settings::default() });
    sim.set_playing(true);
    sim
}

fn step(now: f64) -> Step<'static> {
    Step { now, mouse: Vec2::ZERO, held: Held::default(), pressed: Pressed::default(), commands: &[] }
}

#[test]
fn a_click_on_the_target_hits_it() {
    let mut sim = facing_a_target();
    sim.step(step(0.0));
    let report = sim.step(Step { pressed: Pressed { fire: true, ..Pressed::default() }, ..step(0.1) });
    let Event::Shot(shot) = &report.events[0] else { panic!("{:?}", report.events) };
    assert_eq!((shot.at, shot.by), (0.1, Shooter::Player));
    assert!(matches!(shot.hit, Hit::Target { index: 0, .. }), "{shot:?}");
    assert_eq!(sim.stats().hits, 1);
}

#[test]
fn a_reset_clears_the_counters() {
    let mut sim = facing_a_target();
    sim.step(step(0.0));
    sim.step(Step { pressed: Pressed { fire: true, ..Pressed::default() }, ..step(0.1) });
    sim.apply(GameCommand::Reset).unwrap();
    assert_eq!(sim.stats().shots, 0);
    assert_eq!(sim.targets()[0].health, 100);
}
