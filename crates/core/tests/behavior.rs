//! D'une partie jouée à ce qu'on en dit : le jeu enregistre, le fichier se relit, l'analyse retrouve la façon de jouer.

use aimlabs_core::behavior::{BehaviorReport, Moment, Recording, Reference, report};
use aimlabs_core::bench::{BenchConfig, BenchPlayer, CrossingConfig, CrossingSpeeds};
use aimlabs_core::bot::{BotCommand, ImageGeometry, TimedCommand};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{Act, ArenaSettings, Settings, Stage};
use aimlabs_core::sim::{Held, Pressed, Sim, Step};
use aimlabs_core::view::focal;
use glam::{Vec2, Vec3};

const RATE: f64 = 240.0;

/// Joue dans l'arène, où la cible surgit à découvert : dès qu'elle est en vue depuis `reaction` secondes, la vue saute
/// dessus et le bouton s'enfonce 80 ms. Rend le fichier de la partie.
fn play_the_arena(seconds: f64, reaction: f64) -> Vec<u8> {
    let settings = Settings {
        stage: Stage::Arena,
        arena: ArenaSettings { seed: Some(3), acts: vec![Act::PopUp], ..ArenaSettings::default() },
        recording: true,
        ..Settings::default()
    };
    let mut sim = Sim::new(Roster::default(), settings);
    sim.set_playing(true);
    let screen = ImageGeometry { width: 1920, height: 1080, focal: focal(1080) };
    let mut file = Vec::new();
    let (mut seen_since, mut pressed_at) = (None, f64::NEG_INFINITY);
    for step in 0..(seconds * RATE) as u64 {
        let now = step as f64 / RATE;
        let mut pressed = Pressed::default();
        let mut mouse = Vec2::ZERO;
        let visible = sim.truth(screen).targets.first().is_some_and(|target| target.visible > 0.0);
        seen_since = if visible { seen_since.or(Some(now)) } else { None };
        if seen_since.is_some_and(|since| now - since >= reaction) && now - pressed_at > 0.4 {
            let (yaw, pitch) = sim.view().angles_to(sim.targets()[0].position + Vec3::Y * 1.2);
            let turn = Vec2::new(sim.view().yaw - yaw, sim.view().pitch - pitch).map(f32::to_degrees);
            mouse = turn / sim.settings().controls.degrees_per_count();
            pressed.fire = true;
            pressed_at = now;
        }
        let held = Held { fire: now - pressed_at < 0.08, ..Held::default() };
        sim.step(Step { now, mouse, held, pressed, commands: &[] });
        file.extend(sim.take_recording().into_iter().flat_map(|chunk| chunk.bytes));
    }
    file
}

fn read(file: &[u8]) -> BehaviorReport {
    let recording = Recording::read(file).expect("un fichier que le jeu vient d'écrire");
    report("partie", 1_766_600_000, &recording, &Reference::default())
}

#[test]
fn an_inhuman_reaction_shows_and_a_human_one_passes() {
    let (fast, human) = (read(&play_the_arena(60.0, 0.0)), read(&play_the_arena(60.0, 0.25)));
    assert!(fast.reactions.appearances >= 8, "{:?}", fast.reactions);
    assert_eq!(fast.reactions.score, Some(0.0), "{:?}", fast.reactions);
    assert_eq!(human.reactions.score, Some(100.0), "{:?}", human.reactions);
    assert!(human.reactions.delays_ms.iter().all(|delay| *delay >= 245.0), "{:?}", human.reactions);
}

#[test]
fn the_summary_tells_what_was_played() {
    let session = read(&play_the_arena(30.0, 0.25)).session;
    assert_eq!((session.stage, session.weapon.as_str(), session.bot), (Stage::Arena, "classic", None));
    assert!((session.seconds - 30.0).abs() < 0.1, "{}", session.seconds);
    assert!(session.shots >= session.hits && session.hits > 0);
}

/// Changer d'arme, de terrain ou de programme commence une autre partie : un fichier n'a qu'une sorte de conditions.
#[test]
fn a_change_of_conditions_starts_another_file() {
    let mut sim = Sim::new(Roster::default(), Settings { recording: true, ..Settings::default() });
    let step = |now| Step { now, mouse: Vec2::ZERO, held: Held::default(), pressed: Pressed::default(), commands: &[] };
    sim.step(step(0.0));
    assert!(sim.take_recording().is_empty(), "on n'enregistre pas l'interface");
    sim.set_playing(true);
    let moving = Step { mouse: Vec2::new(5.0, 0.0), ..step(1.0) };
    sim.step(moving);
    sim.bot_connected(Some("Tireur"));
    sim.step(Step { now: 2.0, ..moving });
    sim.apply(GameCommand::SetRecording(false)).unwrap();
    let chunks = sim.take_recording();
    assert_eq!(chunks.iter().map(|chunk| (chunk.session, chunk.last)).collect::<Vec<_>>(), [(1, true), (2, true)]);
    let bots: Vec<_> = chunks.iter().map(|chunk| read(&chunk.bytes).session.bot).collect();
    assert_eq!(bots, [None, Some("Tireur".to_owned())]);
    assert_eq!(sim.recording_seconds(), None);
}

/// Une épreuve n'est pas une partie. Quand elle finit, le jeu ouvre l'interface aussitôt : il ne s'est rien passé, et rien ne
/// se garde.
#[test]
fn benches_leave_no_empty_file() {
    let mut sim = Sim::new(Roster::default(), Settings { recording: true, ..Settings::default() });
    let step = |now| Step { now, mouse: Vec2::ZERO, held: Held::default(), pressed: Pressed::default(), commands: &[] };
    let mut now = 0.0;
    for _ in 0..3 {
        let speeds = CrossingSpeeds::Fixed { passes: 1, speed: 100.0 };
        let bench = BenchConfig::Crossing(CrossingConfig { speeds, ..CrossingConfig::default() });
        sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Oracle }).unwrap();
        sim.set_playing(true);
        while sim.bench().is_some() {
            now += 0.01;
            sim.step(step(now));
        }
        // L'épreuve finit au milieu d'un pas : une partie est ouverte depuis une fraction de milliseconde.
        assert!(sim.recording_seconds().is_some_and(|seconds| seconds < 0.01));
        sim.set_playing(false);
        now += 5.0;
        sim.step(step(now));
        assert_eq!(sim.take_recording(), []);
    }
    // Dès que la main bouge, tout est gardé, depuis le début.
    sim.set_playing(true);
    sim.step(step(now + 1.0));
    sim.step(Step { mouse: Vec2::new(3.0, 0.0), ..step(now + 2.0) });
    sim.set_playing(false);
    let file: Vec<u8> = sim.take_recording().into_iter().flat_map(|chunk| chunk.bytes).collect();
    assert!((read(&file).session.seconds - 2.0).abs() < 1e-3);
}

/// Un programme qui tire par le pont appuie sans durée : c'est ce qui le distingue d'un doigt.
#[test]
fn a_shot_by_a_program_is_recorded_as_such() {
    let mut sim = Sim::new(Roster::default(), Settings { recording: true, ..Settings::default() });
    sim.set_playing(true);
    sim.bot_connected(Some("Tireur"));
    sim.apply(GameCommand::Arm(true)).unwrap();
    for number in 0..40 {
        let now = f64::from(number) * 0.25;
        let commands = [TimedCommand { at: now, command: BotCommand::Fire }];
        sim.step(Step {
            now,
            mouse: Vec2::ZERO,
            held: Held::default(),
            pressed: Pressed::default(),
            commands: &commands,
        });
    }
    let file: Vec<u8> = sim.take_recording().into_iter().flat_map(|chunk| chunk.bytes).collect();
    let report = read(&file);
    assert_eq!(report.measures[0].value, Some(0.0), "{:?}", report.measures[0]);
    assert_eq!(report.session.shots, 40);
}

/// D'une touche, on revient au départ : la vue saute d'un coup, comme aucune main ne le ferait. L'analyse n'enjambe pas les
/// pauses, et le saut en est une.
#[test]
fn going_back_to_the_start_is_not_a_gesture() {
    let mut sim = Sim::new(Roster::default(), Settings { recording: true, ..Settings::default() });
    sim.set_playing(true);
    let step = |now, mouse| Step { now, mouse, held: Held::default(), pressed: Pressed::default(), commands: &[] };
    sim.step(step(0.0, Vec2::ZERO));
    sim.step(step(1.0, Vec2::new(1000.0, 0.0)));
    sim.apply(GameCommand::Reset).unwrap();
    sim.step(step(2.0, Vec2::ZERO));
    sim.set_playing(false);
    let file: Vec<u8> = sim.take_recording().into_iter().flat_map(|chunk| chunk.bytes).collect();
    let events = Recording::read(&file[..]).unwrap().events;
    let turned = |yaw: f32| {
        events.iter().position(|(_, moment)| matches!(moment, Moment::Look { yaw: at, .. } if (at - yaw).abs() < 0.1))
    };
    let (away, back) =
        (turned(-70.0).unwrap(), events.iter().rposition(|(_, moment)| matches!(moment, Moment::Look { .. })).unwrap());
    assert!(matches!(events[back].1, Moment::Look { yaw: 0.0, .. }), "{events:?}");
    let between: Vec<Moment> = events[away + 1..back].iter().map(|(_, moment)| *moment).collect();
    assert!(between.starts_with(&[Moment::Paused, Moment::Playing]), "{between:?}");
}
