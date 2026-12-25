//! Ce que la simulation promet au jeu : la visée, les tirs, les cibles, et un temps vraiment continu.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use aimlabs_core::bot::{BotCommand, ImageGeometry, TimedCommand};
use aimlabs_core::control::GameCommand;
use aimlabs_core::hit::Zone;
use aimlabs_core::roster::{Roster, Weapon};
use aimlabs_core::settings::{Act, ArenaSettings, Loadout, Path, RangeSettings, Rules, Settings, Stage};
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{Event, Held, Hit, Pressed, Report, Shooter, Shot, Sim, Step};
use aimlabs_core::view::focal;
use glam::{Vec2, Vec3};

/// L'image de tout l'écran.
fn screen() -> ImageGeometry {
    ImageGeometry { width: 1920, height: 1080, focal: focal(1080) }
}

const FIRE: Pressed = Pressed { fire: true, jump: false, reload: false };
const NOTHING_HELD: Held =
    Held { forward: false, back: false, left: false, right: false, sprint: false, fire: false, assist: false };

fn step(now: f64) -> Step<'static> {
    Step { now, mouse: Vec2::ZERO, held: NOTHING_HELD, pressed: Pressed::default(), commands: &[] }
}

fn holding(weapon: &str) -> Loadout {
    Loadout { weapon: weapon.into(), ..Loadout::default() }
}

/// Une cible immobile à dix mètres, en face, et la partie commencée à l'instant zéro.
fn facing_a_target(weapon: &str) -> Sim {
    let range = RangeSettings { path: Path::Still, ..RangeSettings::default() };
    let mut sim = Sim::new(Roster::default(), Settings { range, loadout: holding(weapon), ..Settings::default() });
    sim.set_playing(true);
    sim.step(step(0.0));
    sim
}

/// Le même stand, avec un programme connecté et armé.
fn with_a_bot(weapon: &str) -> Sim {
    let mut sim = facing_a_target(weapon);
    sim.bot_connected(Some("essai"));
    sim.apply(GameCommand::Arm(true)).expect("rien n'empêche d'armer");
    sim
}

fn shots(report: &Report) -> Vec<Shot> {
    report.events.iter().filter_map(|event| if let Event::Shot(shot) = event { Some(*shot) } else { None }).collect()
}

/// Un pas jusqu'à `now`, pendant lequel le programme envoie ces commandes.
fn order(sim: &mut Sim, now: f64, commands: &[(f64, BotCommand)]) -> Report {
    let commands: Vec<_> = commands.iter().map(|(at, command)| TimedCommand { at: *at, command: *command }).collect();
    sim.step(Step { commands: &commands, ..step(now) })
}

// ---------------------------------------------------------------------------------------------- le temps continu

/// Une décision du programme, qui ne cite pas de numéro d'image : ils changent avec la cadence.
enum Decision {
    Now(BotCommand),
    /// Tire tant de microsecondes après la première image de la fenêtre.
    FireAfter(u32),
    /// Amène le réticule sur la cible telle que cette image la montre, ou sur un point s'il n'y en a pas.
    AimAtTarget,
}

/// Le temps est coupé en fenêtres de 50 ms, dans lesquelles la souris va à vitesse constante ; les touches changent entre
/// deux. `cut` dit en combien de pas jouer chaque fenêtre.
fn play(stage: Stage, cut: impl Fn(usize) -> usize) -> (Vec<Shot>, Vec<Event>, Sim) {
    const WINDOW: f64 = 0.05;
    let settings = Settings {
        stage,
        range: RangeSettings { speed: 3.0, distance: 25.0, ..RangeSettings::default() },
        arena: ArenaSettings { distance: 6.0, seed: Some(5), ..ArenaSettings::default() },
        loadout: holding("vandal"),
        ..Settings::default()
    };
    let mut sim = Sim::new(Roster::default(), settings);
    sim.set_playing(true);
    sim.bot_connected(Some("essai"));
    sim.apply(GameCommand::Arm(true)).expect("rien n'empêche d'armer");
    sim.step(step(0.0));

    let image = ImageGeometry { width: 400, height: 400, focal: 700.0 };
    let mut events = Vec::new();
    for window in 0..240 {
        let start = window as f64 * WINDOW;
        let phase = window as f32;
        let mouse = Vec2::new((phase * 0.7).sin() * 40.0, (phase * 0.4).cos() * 6.0);
        let held = Held {
            forward: window % 40 < 25,
            sprint: window % 80 < 30,
            left: window % 50 > 30,
            right: window % 30 < 10,
            fire: window % 20 < 12,
            ..NOTHING_HELD
        };
        let pressed = Pressed { fire: window % 20 == 0, jump: window % 33 == 5, reload: window == 150 };
        let decisions = [
            (0.0123, Decision::Now(BotCommand::Turn { right: 0.8, up: -0.1 })),
            (0.0177, Decision::Now(BotCommand::Fire)),
            (0.0311, Decision::AimAtTarget),
            (0.0312, Decision::Now(BotCommand::Fire)),
            (0.0313, Decision::FireAfter(141_700)),
        ];

        // Ce qui est tenu ou enfoncé compte à la fin d'un pas : on le donne avec le premier, sans durée.
        let report = sim.step(Step { held, pressed, ..step(start) });
        sim.image_sent(report.frame, image);
        let seen = sim.truth(image).targets.first().map(|target| target.body);
        let [x, y, width, height] = seen.unwrap_or([190.0, 214.0, 0.0, 0.0]);
        let frame = report.frame;
        events.extend(report.events);

        let mut decisions = decisions.into_iter().filter(|_| window % 4 == 3).peekable();
        let steps = cut(window);
        for number in 1..=steps {
            let now = start + WINDOW * number as f64 / steps as f64;
            let mut commands = Vec::new();
            while let Some((after, decision)) = decisions.next_if(|(after, _)| start + after <= now) {
                let command = match decision {
                    Decision::Now(command) => command,
                    Decision::FireAfter(after_us) => BotCommand::FireAt { frame, after_us },
                    Decision::AimAtTarget => BotCommand::AimAt { frame, x: x + width / 2.0, y: y + 0.4 * height },
                };
                commands.push(TimedCommand { at: start + after, command });
            }
            let mouse = mouse / steps as f32;
            events.extend(sim.step(Step { now, mouse, held, pressed: Pressed::default(), commands: &commands }).events);
        }
    }
    let shots = events.iter().filter_map(|event| if let Event::Shot(shot) = event { Some(*shot) } else { None });
    (shots.collect(), events, sim)
}

/// Les mêmes gestes et les mêmes commandes donnent la même partie, que le jeu tourne à 20, 60 ou 1000 images par seconde,
/// ou à une cadence qui change sans arrêt.
#[test]
fn the_way_time_is_cut_into_steps_changes_nothing() {
    for stage in [Stage::Range, Stage::Arena] {
        let (expected, events, reference) = play(stage, |_| 50);
        assert!(expected.len() > 60, "{} balles seulement", expected.len());
        assert!(expected.iter().any(|shot| shot.by == Shooter::Bot));
        assert!(stage == Stage::Arena || reference.stats().hits >= 5, "{:?}", reference.stats());
        for cut in [|_: usize| 1, |_| 3, |window| 1 + window * 7 % 23] {
            let (shots, other_events, sim) = play(stage, cut);
            assert_eq!(shots.len(), expected.len());
            for (shot, expected) in shots.iter().zip(&expected) {
                assert!((shot.at - expected.at).abs() < 1e-6, "{shot:?} au lieu de {expected:?}");
                assert_eq!((shot.by, shot.hit), (expected.by, expected.hit), "à {} s", shot.at);
                assert!(shot.to.distance(expected.to) < 5e-3 * (1.0 + expected.from.distance(expected.to)));
            }
            assert_eq!(other_events.len(), events.len());
            assert_eq!(sim.stats(), reference.stats());
            assert!(sim.view().eye.distance(reference.view().eye) < 2e-3);
            assert!((sim.view().yaw - reference.view().yaw).abs() < 1e-5);
            assert!((sim.view().pitch - reference.view().pitch).abs() < 1e-5);
            assert!(sim.targets()[0].position.distance(reference.targets()[0].position) < 1e-5);
        }
    }
}

#[test]
fn an_automatic_weapon_keeps_its_cadence_between_two_images() {
    let mut sim = facing_a_target("vandal");
    let held = Held { fire: true, ..NOTHING_HELD };
    let mut fired = shots(&sim.step(Step { held, pressed: FIRE, ..step(0.1) }));
    for number in 1..=20 {
        fired.extend(shots(&sim.step(Step { held, ..step(0.1 + 0.05 * f64::from(number)) })));
    }
    assert_eq!(fired.len(), 10);
    for (number, shot) in fired.iter().enumerate() {
        assert!((shot.at - (0.1 + number as f64 / 9.75)).abs() < 1e-9, "{shot:?}");
    }
}

/// Une commande arrivée avant l'image, ou qui l'a doublée, agit au bord du pas le plus proche.
#[test]
fn a_command_dated_outside_the_step_acts_at_its_edge() {
    let mut sim = with_a_bot("classic");
    sim.step(step(1.0));
    assert_eq!(shots(&order(&mut sim, 1.1, &[(0.4, BotCommand::Fire)]))[0].at, 1.0);
    assert_eq!(shots(&order(&mut sim, 2.0, &[(7.0, BotCommand::Fire)]))[0].at, 2.0);
}

// ---------------------------------------------------------------------------------------------- le joueur

#[test]
fn a_click_on_the_target_hits_it() {
    let mut sim = facing_a_target("classic");
    let report = sim.step(Step { pressed: FIRE, ..step(0.1) });
    let shot = shots(&report)[0];
    assert_eq!((shot.at, shot.by), (0.1, Shooter::Player));
    assert!(matches!(shot.hit, Hit::Target { index: 0, zone: Zone::Head | Zone::Body }), "{shot:?}");
    assert!((shot.to.z + 10.0).abs() < 0.3, "{shot:?}");
    assert_eq!((sim.stats().shots, sim.stats().hits), (1, 1));
}

/// Le jeu peut redire à chaque image qu'on joue et qui est connecté : seul un changement compte.
#[test]
fn saying_again_what_is_already_so_changes_nothing() {
    let mut sim = with_a_bot("vandal");
    let held = Held { fire: true, ..NOTHING_HELD };
    order(&mut sim, 0.1, &[(0.05, BotCommand::Turn { right: 1.0, up: 0.0 })]);
    sim.step(Step { held, pressed: FIRE, ..step(0.2) });
    for number in 1..=10 {
        sim.set_playing(true);
        sim.bot_connected(Some("essai"));
        sim.step(Step { held, ..step(0.2 + 0.1 * f64::from(number)) });
    }
    assert_eq!(sim.stats().shots, 10, "la rafale continue");
    assert_eq!(sim.commands().received, 1);
}

#[test]
fn a_semi_automatic_weapon_fires_once_per_press() {
    let mut sim = facing_a_target("classic");
    let held = Held { fire: true, ..NOTHING_HELD };
    sim.step(Step { held, pressed: FIRE, ..step(0.1) });
    sim.step(Step { held, ..step(2.0) });
    assert_eq!(sim.stats().shots, 1, "le bouton est resté enfoncé");
    sim.step(Step { pressed: FIRE, ..step(2.1) });
    assert_eq!(sim.stats().shots, 2, "un clic plus court qu'un pas compte");
    sim.step(Step { pressed: FIRE, ..step(2.15) });
    assert_eq!(sim.stats().shots, 2, "elle se réarme encore");
}

#[test]
fn a_button_already_down_when_play_resumes_does_not_fire() {
    let mut sim = facing_a_target("vandal");
    let held = Held { fire: true, ..NOTHING_HELD };
    sim.step(Step { held, pressed: FIRE, ..step(0.1) });
    sim.set_playing(false);
    sim.step(Step { held, ..step(1.0) });
    sim.set_playing(true);
    sim.step(Step { held, ..step(2.0) });
    sim.step(Step { held, ..step(3.0) });
    assert_eq!(sim.stats().shots, 1);
    sim.step(Step { held, pressed: FIRE, ..step(3.5) });
    assert_eq!(sim.stats().shots, 2, "il suffit d'appuyer de nouveau");
}

#[test]
fn a_weapon_does_not_fire_while_it_is_taken_or_reloaded() {
    let mut sim = facing_a_target("classic");
    sim.apply(GameCommand::SetLoadout(holding("operator"))).unwrap();
    sim.step(Step { mouse: Vec2::new(500.0, 0.0), pressed: FIRE, ..step(1.4) });
    assert_eq!(sim.stats().shots, 0, "l'Operator se prend en main en 1,5 s");
    sim.step(Step { pressed: FIRE, ..step(1.6) });
    assert_eq!(sim.stats().shots, 1);
    let reload = Pressed { reload: true, ..Pressed::default() };
    assert_eq!(sim.step(Step { pressed: reload, ..step(4.0) }).events, [Event::Reload { at: 4.0 }]);
    assert_eq!(sim.step(Step { pressed: reload, ..step(5.0) }).events, [], "elle se recharge déjà");
    sim.step(Step { pressed: FIRE, ..step(7.6) });
    assert_eq!(sim.stats().shots, 1, "3,7 s pour recharger");
    sim.step(Step { pressed: FIRE, ..step(7.8) });
    assert_eq!(sim.stats().shots, 2);
}

/// Une lame ne touche que ce qui est à portée de bras. Le coup part quand même, et ne rencontre rien.
#[test]
fn a_blade_only_reaches_what_is_close() {
    let mut roster = Roster::default();
    roster.weapons.insert("melee".into(), Weapon { range: 1.4, reload_seconds: None, ..Weapon::default() });
    let strike = |distance: f32| {
        let range = RangeSettings { path: Path::Still, distance, ..RangeSettings::default() };
        let mut sim = Sim::new(roster.clone(), Settings { range, loadout: holding("melee"), ..Settings::default() });
        sim.set_playing(true);
        let before = sim.step(step(0.0));
        assert!(before.on_target.is_some(), "le réticule est dessus, de près comme de loin");
        shots(&sim.step(Step { pressed: FIRE, ..step(1.0) }))[0]
    };
    assert!(matches!(strike(1.3).hit, Hit::Target { .. }));
    let missed = strike(10.0);
    assert_eq!(missed.hit, Hit::Nothing);
    assert!((missed.from.distance(missed.to) - 1.4).abs() < 1e-4);
}

#[test]
fn the_mouse_turns_the_view_right_and_down() {
    let mut sim = facing_a_target("classic");
    sim.step(Step { mouse: Vec2::new(100.0, 50.0), ..step(0.1) });
    let view = sim.view();
    assert!((view.yaw.to_degrees() + 7.0).abs() < 1e-3 && (view.pitch.to_degrees() + 3.5).abs() < 1e-3, "{view:?}");
    sim.step(Step { mouse: Vec2::new(0.0, -1e5), ..step(0.2) });
    assert!((sim.view().pitch.to_degrees() - 89.0).abs() < 1e-3, "on ne passe pas par-dessus la tête");
}

#[test]
fn recoil_lifts_the_view_and_the_hand_brings_it_back() {
    let mut sim = facing_a_target("classic");
    sim.step(Step { pressed: FIRE, ..step(0.1) });
    assert!((sim.view().pitch.to_degrees() - 0.35).abs() < 1e-4);
    sim.step(step(0.1 + 0.025));
    assert!((sim.view().pitch.to_degrees() - 0.20).abs() < 1e-4, "6° par seconde");
    sim.step(step(0.3));
    assert_eq!(sim.view().pitch, 0.0);
}

/// Tout en haut, un tir ne peut plus lever la vue : le rattrapage ne doit pas la faire descendre pour autant.
#[test]
fn recoil_at_the_top_does_not_push_the_view_down() {
    let mut sim = facing_a_target("classic");
    sim.step(Step { mouse: Vec2::new(0.0, -1e5), ..step(0.1) });
    sim.step(Step { pressed: FIRE, ..step(0.2) });
    sim.step(step(1.0));
    assert!((sim.view().pitch.to_degrees() - 89.0).abs() < 1e-3, "{}", sim.view().pitch.to_degrees());
}

#[test]
fn the_player_walks_runs_and_jumps() {
    let speed = |held: Held| {
        let mut sim = facing_a_target("classic");
        sim.step(Step { held, ..step(0.1) });
        sim.step(Step { held, ..step(1.1) });
        let before = sim.view().eye;
        sim.step(Step { held, ..step(1.6) });
        before.distance(sim.view().eye) / 0.5
    };
    let forward = Held { forward: true, ..NOTHING_HELD };
    let back = Held { back: true, ..NOTHING_HELD };
    assert!((speed(forward) - 6.0).abs() < 1e-3);
    assert!((speed(Held { left: true, ..forward }) - 6.0).abs() < 1e-3, "pas plus vite en diagonale");
    assert!((speed(Held { sprint: true, ..forward }) - 9.5).abs() < 1e-3);
    assert!((speed(Held { sprint: true, ..back }) - 6.0).abs() < 1e-3, "on ne court qu'en avant");

    let mut sim = facing_a_target("classic");
    let jump = Pressed { jump: true, ..Pressed::default() };
    sim.step(Step { pressed: jump, ..step(0.1) });
    let highest = (1..200).map(|number| {
        sim.step(Step { pressed: jump, ..step(0.1 + 0.005 * f64::from(number)) });
        sim.view().eye.y - 1.65
    });
    let highest = highest.fold(0.0, f32::max);
    assert!((highest - 25.0 / 19.6).abs() < 2e-3, "{highest} m, sans second élan en l'air");
}

#[test]
fn walls_stop_the_player() {
    let settings = Settings { stage: Stage::Arena, ..Settings::default() };
    let mut sim = Sim::new(Roster::default(), settings);
    sim.set_playing(true);
    let held = Held { forward: true, sprint: true, ..NOTHING_HELD };
    sim.step(Step { held, ..step(0.0) });
    sim.step(Step { held, ..step(3.0) });
    // Mur du milieu : sa face est à 12 m moins la moitié de ses 30 cm, et le corps a 35 cm de rayon.
    assert!((sim.view().eye.z + 12.0 - 0.15 - 0.35).abs() < 1e-3, "{}", sim.view().eye);
    // En glissant de côté, on contourne le mur et on passe.
    let held = Held { right: true, ..held };
    sim.step(Step { held, ..step(3.0) });
    sim.step(Step { held, ..step(6.0) });
    assert!(sim.view().eye.z < -13.0, "{}", sim.view().eye);
}

/// Dans l'interface, la main n'agit plus ; la cible continue de marcher, et le programme de tirer.
#[test]
fn the_world_and_the_bot_go_on_while_the_interface_is_open() {
    let settings = Settings { loadout: holding("classic"), ..Settings::default() };
    let mut sim = Sim::new(Roster::default(), settings);
    sim.bot_connected(Some("essai"));
    sim.apply(GameCommand::Arm(true)).unwrap();
    sim.step(step(0.0));
    let before = sim.targets()[0].position;
    let held = Held { forward: true, fire: true, ..NOTHING_HELD };
    let commands = [TimedCommand { at: 0.5, command: BotCommand::Fire }];
    let report = sim.step(Step { held, pressed: FIRE, mouse: Vec2::splat(100.0), commands: &commands, ..step(1.0) });
    assert_eq!(shots(&report).iter().map(|shot| shot.by).collect::<Vec<_>>(), [Shooter::Bot]);
    assert_eq!((sim.view().eye, sim.view().yaw), (Vec3::Y * 1.65, 0.0));
    assert!(sim.targets()[0].position.distance(before) > 1.0);
}

// ---------------------------------------------------------------------------------------------- le programme

/// Un tir demandé pendant le réarmement est perdu : il ne part pas plus tard, quand plus personne ne l'a voulu.
#[test]
fn a_shot_asked_while_rearming_is_lost() {
    let mut sim = with_a_bot("classic");
    let asked = [(0.1, BotCommand::Fire), (0.15, BotCommand::Fire), (0.24, BotCommand::Fire)];
    assert_eq!(shots(&order(&mut sim, 1.0, &asked)).len(), 1, "le Classic se réarme en 148 ms");
    assert_eq!(shots(&order(&mut sim, 2.0, &[(1.1, BotCommand::Fire), (1.249, BotCommand::Fire)])).len(), 2);
    assert_eq!(sim.commands().refused, 0, "les règles n'y sont pour rien");
}

#[test]
fn a_planned_shot_leaves_at_its_instant() {
    let mut sim = with_a_bot("classic");
    let frame = sim.step(step(1.0)).frame;
    let plan = |after_us| BotCommand::FireAt { frame, after_us };
    let report = order(&mut sim, 1.016, &[(1.004, plan(6_200))]);
    assert!((shots(&report)[0].at - 1.0062).abs() < 1e-9);

    // Un nouveau plan remplace l'ancien.
    assert_eq!(shots(&order(&mut sim, 1.3, &[(1.21, plan(250_000)), (1.22, plan(400_000))])), []);
    assert!((shots(&order(&mut sim, 1.5, &[]))[0].at - 1.4).abs() < 1e-9);

    // Un instant déjà passé : tout de suite.
    assert_eq!(shots(&order(&mut sim, 1.8, &[(1.7, plan(100_000))]))[0].at, 1.7);

    // Annulé par le programme, ou par le joueur qui désarme l'assistance.
    assert_eq!(shots(&order(&mut sim, 3.0, &[(2.0, plan(1_500_000)), (2.1, BotCommand::HoldFire)])), []);
    order(&mut sim, 3.1, &[(3.05, plan(2_300_000))]);
    sim.apply(GameCommand::Arm(false)).unwrap();
    assert_eq!(shots(&order(&mut sim, 4.0, &[])), []);
}

/// Le programme désigne un point d'une image ; la vue a tourné depuis, et le réticule doit y arriver quand même.
#[test]
fn aiming_at_an_old_image_makes_up_for_what_the_view_did_since() {
    let mut sim = with_a_bot("classic");
    let image = ImageGeometry { width: 400, height: 300, focal: 650.0 };
    let seen = sim.step(Step { mouse: Vec2::new(-60.0, 12.0), ..step(0.1) }).frame;
    sim.image_sent(seen, image);
    let then = sim.view();
    // Un point de l'image : 120 pixels à droite du milieu, 80 au-dessus.
    let expected = then.rotation() * Vec3::new(120.0, 80.0, -650.0).normalize();

    sim.step(Step { mouse: Vec2::new(200.0, -40.0), ..step(0.2) });
    assert!(sim.view().forward().angle_between(expected) > 0.05);
    order(&mut sim, 0.3, &[(0.25, BotCommand::AimAt { frame: seen, x: 320.0, y: 70.0 })]);
    assert!(sim.view().forward().angle_between(expected) < 1e-3, "{:?}", sim.view());
}

#[test]
fn turning_is_to_the_right_and_up() {
    let mut sim = with_a_bot("classic");
    order(&mut sim, 0.1, &[(0.05, BotCommand::Turn { right: 10.0, up: 4.0 })]);
    let view = sim.view();
    assert!((view.yaw.to_degrees() + 10.0).abs() < 1e-4 && (view.pitch.to_degrees() - 4.0).abs() < 1e-4);
}

#[test]
fn what_the_rules_forbid_is_refused_and_counted() {
    let turn = BotCommand::Turn { right: 5.0, up: 0.0 };
    let all = [(0.1, turn), (0.2, BotCommand::Fire)];

    let mut sim = with_a_bot("classic");
    sim.apply(GameCommand::Arm(false)).unwrap();
    order(&mut sim, 1.0, &all);
    assert_eq!((sim.commands().received, sim.commands().refused), (2, 2), "l'assistance n'est pas armée");
    assert_eq!((sim.view().yaw, sim.stats().shots), (0.0, 0));

    // La touche qui l'arme tant qu'on la tient.
    sim.step(Step { held: Held { assist: true, ..NOTHING_HELD }, ..step(1.5) });
    assert!(sim.armed());
    order(&mut sim, 2.0, &[(1.6, BotCommand::Fire)]);
    assert!(!sim.armed() && sim.stats().shots == 1);

    for (rules, turned, fired) in [
        (Rules { look: false, ..Rules::default() }, false, true),
        (Rules { fire: false, ..Rules::default() }, true, false),
    ] {
        let mut sim = with_a_bot("classic");
        sim.apply(GameCommand::SetRules(rules)).unwrap();
        order(&mut sim, 1.0, &all);
        assert_eq!((sim.view().yaw != 0.0, sim.stats().shots == 1, sim.commands().refused), (turned, fired, 1));
    }

    let unknown = BotCommand::AimAt { frame: 99, x: 0.0, y: 0.0 };
    let mut sim = with_a_bot("classic");
    order(&mut sim, 1.0, &[(0.5, unknown)]);
    assert_eq!(sim.commands().refused, 1, "aucune image ne porte ce numéro");
}

#[test]
fn the_register_tells_what_each_image_showed() {
    let mut sim = facing_a_target("classic");
    let on = sim.step(step(0.5));
    assert!(on.on_target.is_some());
    let off = sim.step(Step { mouse: Vec2::new(500.0, 0.0), ..step(0.6) });
    assert_eq!((off.frame, off.on_target), (on.frame + 1, None));
    let kept = sim.frame(on.frame).unwrap();
    assert_eq!((kept.at, kept.on_target, kept.view.yaw), (0.5, on.on_target, 0.0));
    for number in 0..2000 {
        sim.step(step(0.7 + 0.001 * f64::from(number)));
    }
    assert!(sim.frame(on.frame).is_none(), "il ne garde que les dernières");
}

// ---------------------------------------------------------------------------------------------- les cibles, les terrains

/// Tire sur la cible, à la tête, jusqu'à ce qu'elle tombe ; rend l'instant.
fn kill(sim: &mut Sim, now: f64) -> f64 {
    let head = sim.targets()[0].position + Vec3::Y * 1.68;
    let (yaw, pitch) = sim.view().angles_to(head);
    let turn = Vec2::new(sim.view().yaw - yaw, sim.view().pitch - pitch).map(f32::to_degrees);
    let mouse = turn / sim.settings().controls.degrees_per_count();
    let report = sim.step(Step { mouse, pressed: FIRE, ..step(now) });
    assert!(report.events.contains(&Event::Down { at: now, target: 0 }), "{:?}", report.events);
    now
}

#[test]
fn a_dead_target_lies_where_it_fell_then_stands_up() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.set_playing(true);
    sim.step(step(0.0));
    sim.step(step(0.7));
    let died = kill(&mut sim, 0.7);
    let place = sim.targets()[0].position;
    assert_eq!((sim.stats().kills, sim.stats().headshots), (1, 1));

    sim.step(step(died + 0.5));
    let target = &sim.targets()[0];
    assert!(!target.alive && target.position == place && (target.tilt - FRAC_PI_2).abs() < 1e-6, "{target:?}");
    assert_eq!(sim.step(step(died + 2.0)).on_target, None, "un corps à terre ne se touche plus");

    let report = sim.step(step(died + 3.5));
    assert_eq!(report.events, [Event::Up { at: died + 3.0, target: 0 }]);
    let target = &sim.targets()[0];
    assert!(target.alive && target.health == 100 && target.tilt == 0.0 && target.position != place, "{target:?}");
}

/// L'ancien jeu gardait le minuteur de réapparition : une cible remise debout était soignée trois secondes plus tard.
#[test]
fn a_reset_stands_everyone_up_once() {
    let mut sim = facing_a_target("classic");
    let died = kill(&mut sim, 0.5);
    sim.step(step(died + 1.0));
    sim.apply(GameCommand::Reset).unwrap();
    assert!(sim.targets()[0].alive);
    assert_eq!((sim.stats().shots, sim.stats().kills), (0, 0));

    // Une balle au corps, puis on attend l'heure de l'ancien minuteur.
    sim.step(Step { mouse: Vec2::new(0.0, 60.0), pressed: FIRE, ..step(died + 1.5) });
    let wounded = sim.targets()[0].health;
    assert!(wounded < 100 && wounded > 0, "{wounded}");
    assert_eq!(sim.step(step(died + 5.0)).events, []);
    assert_eq!(sim.targets()[0].health, wounded);
}

/// Qui s'est perdu dans le stand revient d'une touche.
#[test]
fn a_reset_brings_the_player_back_to_the_start() {
    let mut sim = facing_a_target("classic");
    let start = sim.view();
    let held = Held { right: true, back: true, ..NOTHING_HELD };
    sim.step(Step { mouse: Vec2::new(900.0, -200.0), held, ..step(0.1) });
    sim.step(step(1.5));
    assert!(sim.view().eye.distance(start.eye) > 3.0 && sim.view().yaw < -1.0, "{:?}", sim.view());
    sim.apply(GameCommand::Reset).unwrap();
    assert_eq!(sim.view(), start);
    // Sans élan : il y reste.
    sim.step(step(2.0));
    assert_eq!(sim.view(), start);
}

#[test]
fn the_showcase_lines_everyone_up() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.apply(GameCommand::SetStage(Stage::Showcase)).unwrap();
    let places: Vec<Vec3> = sim.targets().iter().map(|target| target.position).collect();
    assert_eq!(places, [-4.0, -2.0, 0.0, 2.0, 4.0].map(|x| Vec3::new(x, 0.0, -12.0)));
    assert!(sim.targets().iter().all(|target| target.yaw == 0.0));
}

/// Un personnage animé change de forme : ce qu'on touche est ce qui est dessiné.
#[test]
fn a_target_can_change_shape() {
    let mut sim = facing_a_target("classic");
    assert!(sim.step(step(0.1)).on_target.is_some());
    // Tout le corps un mètre plus à droite.
    let body: Vec<Vec3> = [(0.8, 1.0), (1.2, 1.0), (1.0, 2.0)].map(|(x, y)| Vec3::new(x, y, 0.0)).to_vec();
    sim.set_shape(0, Arc::new(Shape::new(&body, &[[0, 1, 2]], &[Zone::Head])));
    assert_eq!(sim.step(step(0.2)).on_target, None);
    let right = Vec2::new((1.0_f32 / 10.0).atan().to_degrees() / 0.07, 0.0);
    assert_eq!(sim.step(Step { mouse: right, ..step(0.3) }).on_target, Some((0, Zone::Head)));
}

#[test]
fn the_range_changes_while_playing() {
    let mut sim = facing_a_target("classic");
    sim.step(Step { mouse: Vec2::new(0.0, 60.0), pressed: FIRE, ..step(0.1) });
    let wounded = sim.targets()[0].health;
    assert!((1..100).contains(&wounded), "{wounded}");
    let far = RangeSettings { distance: 20.0, path: Path::Circle, size: 3.0, ..RangeSettings::default() };
    sim.apply(GameCommand::SetRange(far.clone())).unwrap();
    assert_eq!(sim.targets()[0].health, wounded, "la même cible, sur un autre trajet");
    sim.step(step(1.0));
    let position = sim.targets()[0].position;
    assert!((position.distance(Vec3::new(0.0, 0.0, -20.0)) - 3.0).abs() < 1e-5, "{position}");
    let toward_start = Vec3::new(sim.targets()[0].yaw.sin(), 0.0, sim.targets()[0].yaw.cos());
    assert!(toward_start.dot(-position.normalize()) > 0.999_99, "elle fait toujours face au départ");
    sim.apply(GameCommand::SetRange(RangeSettings { target: "sova".into(), ..far })).unwrap();
    assert_eq!((sim.targets()[0].agent.as_str(), sim.targets()[0].health), ("sova", 100));
}

/// Dans l'arène, une cible sort de derrière les murs ; on relève les moments où un joueur au départ peut la voir.
fn appearances(acts: Vec<Act>, seed: u32) -> Vec<(f64, f64)> {
    let arena = ArenaSettings { acts, seed: Some(seed), ..ArenaSettings::default() };
    let mut sim = Sim::new(Roster::default(), Settings { stage: Stage::Arena, arena, ..Settings::default() });
    let mut seen: Vec<(f64, f64)> = Vec::new();
    for number in 0..6000 {
        let now = f64::from(number) * 0.01;
        sim.step(step(now));
        let visible = sim.truth(screen()).targets.first().is_some_and(|target| target.visible > 0.0);
        match seen.last_mut().filter(|(_, until)| now - *until < 0.015) {
            Some((_, until)) if visible => *until = now,
            _ if visible => seen.push((now, now)),
            _ => {}
        }
    }
    seen
}

#[test]
fn the_arena_target_appears_at_unpredictable_times_and_hides_again() {
    let seen = appearances(Vec::new(), 1);
    assert!((10..40).contains(&seen.len()), "{} apparitions en une minute", seen.len());
    let gaps: Vec<f64> = seen.windows(2).map(|pair| pair[1].0 - pair[0].1).collect();
    assert!(gaps.iter().all(|gap| *gap > 0.9), "au moins une seconde cachée : {gaps:?}");
    let (shortest, longest) = gaps.iter().fold((9.0_f64, 0.0_f64), |(low, high), gap| (low.min(*gap), high.max(*gap)));
    assert!(longest - shortest > 1.0, "{gaps:?}");
    assert_eq!(seen, appearances(Vec::new(), 1), "la même graine donne la même suite");
    assert_ne!(seen, appearances(Vec::new(), 2));
}

#[test]
fn a_pop_up_shows_for_the_time_it_should() {
    let seen = appearances(vec![Act::PopUp], 4);
    assert!(seen.len() > 10);
    assert!(seen.iter().all(|(from, until)| (0.38..1.22).contains(&(until - from))), "{seen:?}");
}

#[test]
fn a_target_killed_in_the_arena_comes_back_hidden() {
    let arena = ArenaSettings { acts: vec![Act::PopUp], seed: Some(2), ..ArenaSettings::default() };
    let mut sim = Sim::new(Roster::default(), Settings { stage: Stage::Arena, arena, ..Settings::default() });
    sim.set_playing(true);
    let mut now = 0.0;
    while sim.step(step(now)).events.is_empty() && !sim.targets()[0].shown {
        now += 0.01;
    }
    let died = kill(&mut sim, now + 0.01);
    sim.step(step(died + 0.6));
    assert!(sim.targets()[0].shown, "le corps reste un instant");
    sim.step(step(died + 0.8));
    assert!(!sim.targets()[0].shown);
    let report = sim.step(step(died + 2.0));
    assert_eq!(report.events, [Event::Up { at: died + 1.2, target: 0 }]);
    assert!(sim.targets()[0].alive && !sim.targets()[0].shown);
}

// ---------------------------------------------------------------------------------------------- la vérité

#[test]
fn the_truth_frames_the_target_on_the_image() {
    let mut sim = facing_a_target("classic");
    sim.step(step(0.1));
    let image = ImageGeometry { width: 800, height: 600, focal: 700.0 };
    let truth = sim.truth(image);
    let target = &truth.targets[0];
    // Un mannequin d'1,8 m à 10 m, vu d'1,65 m : les pieds 115 pixels sous le milieu, le sommet 10 au-dessus.
    let [x, y, width, height] = target.body;
    assert!((x + width / 2.0 - 400.0).abs() < 1.0 && (y - 289.3).abs() < 2.0, "{target:?}");
    assert!((y + height - 416.0).abs() < 3.0 && (width - 54.6).abs() < 3.0, "{target:?}");
    let [x, y, width, height] = target.head;
    assert!((x + width / 2.0 - 400.0).abs() < 1.0 && (y - 289.3).abs() < 2.0, "{target:?}");
    assert!((width - 11.2).abs() < 1.5 && (12.0..17.5).contains(&height), "{target:?}");
    assert_eq!((target.visible, target.distance, truth.on_target.is_some()), (1.0, 10.0, true));

    // De dos, il n'y a rien à encadrer.
    sim.step(Step { mouse: Vec2::new(180.0 / 0.07, 0.0), ..step(0.2) });
    assert_eq!(sim.truth(image).targets, []);
}

#[test]
fn a_target_behind_a_wall_is_there_but_not_visible() {
    let arena = ArenaSettings { acts: vec![Act::Cross], seed: Some(1), ..ArenaSettings::default() };
    let mut sim = Sim::new(Roster::default(), Settings { stage: Stage::Arena, arena, ..Settings::default() });
    let mut shares = Vec::new();
    for number in 0..3000 {
        sim.step(step(f64::from(number) * 0.005));
        shares.push(sim.truth(screen()).targets[0].visible);
    }
    assert_eq!(shares[0], 0.0, "elle attend derrière un mur");
    assert!(shares.contains(&1.0), "elle passe à découvert");
    assert!(shares.iter().any(|share| (0.2..0.8).contains(share)), "et sort peu à peu");
}
