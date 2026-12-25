//! Les épreuves, jouées en temps simulé : ce que voit le détecteur est calculé, le reste est la vraie simulation.

use aimlabs_bridge::{Angles, BotCommand, ImageGeometry, TimedCommand, Viewpoint, Zone};
use aimlabs_core::bench::{
    AimHeight, BenchConfig, BenchOutcome, BenchResult, Case, CrossingConfig, CrossingPass, CrossingSpeeds,
    SituationsConfig,
};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{Path, RangeSettings, Settings};
use aimlabs_core::sim::{Event, Sim, Step};
use aimlabs_tracking::rehearsal::{Conditions, rehearse};
use aimlabs_tracking::{Part, Sighting};

use crate::trigger::{Decision, Look, Trigger, Tuning};

/// Ce que le programme obtient d'une RTX 3080 où le jeu tourne aussi, sans limite d'images.
const SHARED_CARD: Conditions = Conditions {
    image: ImageGeometry { width: 384, height: 384, focal: 469.15 },
    period: 0.0017,
    latency: 0.0038,
    noise: 0.2,
};

const BODY: Tuning = Tuning { part: Part::Body, anticipate: true, confidence: 0.5, single: true };
const HEAD: Tuning = Tuning { part: Part::Head, ..BODY };

fn sit(bench: BenchConfig, tuning: Tuning) -> BenchOutcome {
    let mut trigger = Trigger::new();
    rehearse(bench, &Roster::default(), SHARED_CARD, |seen| {
        let on_it = match tuning.part {
            Part::Head => seen.center == Some(Zone::Head),
            Part::Body => seen.center.is_some(),
        };
        let look = Look {
            time: seen.time,
            view: seen.view,
            people: &seen.people,
            center: f32::from(on_it),
            armed: seen.armed,
            ready: seen.ready,
            latency: SHARED_CARD.latency,
        };
        match trigger.look(&look, tuning) {
            Decision::Keep => vec![],
            Decision::Hold => vec![BotCommand::HoldFire],
            Decision::FireAt(at) => {
                vec![BotCommand::FireAt { frame: seen.frame, after_us: ((at - seen.time) * 1e6) as u32 }]
            }
        }
    })
}

/// Six passages à cette vitesse, à 5 et 20 m.
fn pass(height: AimHeight, speed: f32, tuning: Tuning) -> Vec<CrossingPass> {
    let speeds = CrossingSpeeds::Fixed { speed, passes: 6 };
    let config = CrossingConfig { heights: vec![height], speeds, distances: vec![5.0, 20.0], ..Default::default() };
    match sit(BenchConfig::Crossing(config), tuning).result {
        BenchResult::Crossing(result) => result.series.into_iter().flat_map(|series| series.passes).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_bullet_for_each_pass_right_in_the_middle() {
    for (height, tuning) in [(AimHeight::Chest, BODY), (AimHeight::Pelvis, BODY), (AimHeight::Head, HEAD)] {
        for speed in [2.0, 30.0, 150.0] {
            for pass in pass(height, speed, tuning) {
                assert!(pass.success && pass.shots[0].at.abs() < 0.08, "{height:?}, {speed} m/s : {pass:?}");
            }
        }
    }
}

#[test]
fn a_head_that_does_not_come_under_the_reticle_is_left_alone() {
    assert!(pass(AimHeight::Chest, 5.0, HEAD).iter().all(|pass| pass.shots.is_empty()));
}

#[test]
fn without_anticipation_it_waits_to_be_on_the_target() {
    let waiting = Tuning { anticipate: false, ..BODY };
    for pass in pass(AimHeight::Chest, 5.0, waiting) {
        assert!(pass.success && pass.shots[0].delay_ms > Some(0.0), "{pass:?}");
    }
    assert!(pass(AimHeight::Chest, 150.0, waiting).iter().all(|pass| !pass.success), "trop tard, à cette vitesse");
}

#[test]
fn a_player_who_moves_the_view_is_no_obstacle() {
    // La main accélère ou freine sur la cible, la cible sort d'un mur, quelqu'un d'autre se tient à côté.
    let cases = vec![Case::PeekHeld, Case::PeekOtherNear, Case::SweepRamp, Case::FlickThrough, Case::FlickSide];
    let config = SituationsConfig { cases, trials: 4, ..SituationsConfig::default() };
    let BenchResult::Situations(result) = sit(BenchConfig::Situations(config), BODY).result else { panic!() };
    for trial in &result.trials {
        assert!(trial.success && trial.shots == 1, "{trial:?}");
    }
}

/// Quelqu'un d'immobile à 10 m, le réticule dessus du début à la fin, dans la vraie simulation.
struct FaceOff {
    weapon: &'static str,
    /// Secondes entre deux images.
    period: f64,
    /// Ce qu'on voit de lui : x, y, largeur, hauteur, en pixels depuis le réticule.
    body: [f32; 4],
    /// Quand l'assistance est armée, et quelles images ne le montrent pas.
    armed: fn(f64) -> bool,
    blind: fn(u32) -> bool,
}

/// Debout, de face.
const STANDING: [f32; 4] = [-21.0, -21.0, 42.0, 98.0];
const USUAL: FaceOff = FaceOff { weapon: "classic", period: 0.002, body: STANDING, armed: |_| true, blind: |_| false };

impl FaceOff {
    /// Les instants des balles, en tant de secondes.
    fn play(&self, trigger: &mut Trigger, seconds: f64) -> Vec<f64> {
        let range = RangeSettings { path: Path::Still, distance: 10.0, ..RangeSettings::default() };
        let mut settings = Settings { range, ..Settings::default() };
        settings.loadout.weapon = self.weapon.into();
        let mut sim = Sim::new(Roster::default(), settings);
        sim.set_playing(true);
        sim.bot_connected(Some("Tireur"));
        let center = SHARED_CARD.image.width as f32 / 2.0;
        let [x, y, width, height] = self.body;
        let person = Sighting { body: [center + x, center + y, width, height], head: None, confidence: 0.95 };
        let mut shots = Vec::new();
        let mut on_the_way: Vec<TimedCommand> = Vec::new();
        for image in 1..=(seconds / self.period) as u32 {
            let now = f64::from(image) * self.period;
            sim.apply(GameCommand::Arm((self.armed)(now))).unwrap();
            let arrived = on_the_way.extract_if(.., |command| command.at <= now).collect::<Vec<_>>();
            let (held, pressed) = Default::default();
            let report = sim.step(Step { now, mouse: Default::default(), held, pressed, commands: &arrived });
            let shot = |event: &Event| if let Event::Shot(shot) = event { Some(shot.at) } else { None };
            shots.extend(report.events.iter().filter_map(shot));
            sim.image_sent(report.frame, SHARED_CARD.image);
            let people = if (self.blind)(image) { vec![] } else { vec![person] };
            let look = Look {
                time: now,
                view: Viewpoint { image: SHARED_CARD.image, aim: Angles { yaw: 0.0, pitch: 0.0 } },
                people: &people,
                center: if people.is_empty() { 0.0 } else { 1.0 },
                armed: sim.armed(),
                ready: sim.weapon_is_ready(),
                latency: SHARED_CARD.latency,
            };
            let command = match trigger.look(&look, BODY) {
                Decision::Keep => continue,
                Decision::Hold => BotCommand::HoldFire,
                Decision::FireAt(at) => BotCommand::FireAt { frame: report.frame, after_us: ((at - now) * 1e6) as u32 },
            };
            on_the_way.push(TimedCommand { at: now + SHARED_CARD.latency, command });
        }
        shots
    }
}

#[test]
fn a_reticle_that_stays_on_someone_gets_one_bullet() {
    // Même au coin de ce qu'on en voit : une épaule, un pied, une arme levée.
    for body in [STANDING, [-39.0, -1.0, 40.0, 80.0]] {
        assert_eq!(FaceOff { body, ..USUAL }.play(&mut Trigger::new(), 4.0).len(), 1);
    }
}

#[test]
fn armed_with_the_reticle_already_on_someone_it_fires_at_once() {
    let late = FaceOff { armed: |now| now > 1.0, ..USUAL };
    let shots = late.play(&mut Trigger::new(), 4.0);
    assert!(matches!(shots[..], [shot] if shot < 1.02), "{shots:?}");
    // La touche tenue, relâchée, tenue : deux demandes.
    let twice = FaceOff { armed: |now| (1.0..2.0).contains(&now) || now > 3.0, ..USUAL };
    assert_eq!(twice.play(&mut Trigger::new(), 4.0).len(), 2);
}

#[test]
fn it_waits_for_the_weapon_to_be_ready() {
    // L'Operator se réarme en 1,67 s. La cible se cache après la première balle, et revient avant qu'il soit prêt.
    let hidden = FaceOff { weapon: "operator", blind: |image| (200..700).contains(&image), ..USUAL };
    let shots = hidden.play(&mut Trigger::new(), 5.0);
    assert!(matches!(shots[..], [first, second] if second - first < 1.69), "{shots:?}");
}

#[test]
fn an_image_that_misses_someone_does_not_cost_a_second_bullet() {
    let shots = FaceOff { blind: |image| image % 1000 == 0, ..USUAL }.play(&mut Trigger::new(), 20.0);
    assert_eq!(shots.len(), 1, "{shots:?}");
}

#[test]
fn a_slow_network_is_enough_for_someone_who_stands_there() {
    for images_per_second in [30.0, 15.0, 5.0] {
        let slow = FaceOff { period: 1.0 / images_per_second, ..USUAL };
        assert_eq!(slow.play(&mut Trigger::new(), 6.0).len(), 1, "{images_per_second} images par seconde");
    }
}

#[test]
fn a_game_that_starts_again_is_a_new_game() {
    let mut trigger = Trigger::new();
    for _ in 0..2 {
        assert_eq!(USUAL.play(&mut trigger, 3.0).len(), 1);
    }
}

#[test]
#[ignore = "mesure longue : ce que vaut un changement, sans carte graphique"]
fn measure() {
    for (name, height, tuning) in [("corps", AimHeight::Chest, BODY), ("tête", AimHeight::Head, HEAD)] {
        let config = CrossingConfig { heights: vec![height], ..CrossingConfig::default() };
        let outcome = sit(BenchConfig::Crossing(config), tuning);
        println!("traversée, {name} : {:.0} m/s", outcome.headline.value);
        let BenchResult::Crossing(result) = outcome.result else { panic!() };
        for series in result.series {
            println!("  {} m : {:.0} m/s", series.distance, series.limit.map_or(0.0, |limit| limit.value));
        }
    }
    let outcome = sit(BenchConfig::Situations(SituationsConfig::default()), BODY);
    println!("situations, corps : {:.0} %", 100.0 * outcome.headline.value);
    let BenchResult::Situations(result) = outcome.result else { panic!() };
    for trial in result.trials.iter().filter(|trial| !trial.success) {
        println!("  raté : {trial:?}");
    }
}
