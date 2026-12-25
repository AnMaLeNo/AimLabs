//! La partie entière, sans fenêtre ni carte graphique : un vrai labo, un vrai pont, un vrai programme de visée.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use aimlabs_bridge::{Bot, Vision};
use aimlabs_core::bench::{AimConfig, CrossingConfig, CrossingSpeeds, HeadlineUnit};
use aimlabs_core::run::RunPlayer;
use aimlabs_core::settings::{Network, RangeSettings, Rules, VisionLimit};
use aimlabs_lab::{Game, LabOptions, Trainer};
use tempfile::TempDir;

use super::*;

const SCREEN: [u32; 2] = [1280, 720];

struct Place {
    lab: Lab,
    folder: TempDir,
}

impl Place {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let options = LabOptions {
            data_dir: folder.path().join("data"),
            bots_dir: folder.path().join("bots"),
            port: 0,
            catalog: Default::default(),
            builtin_models: Vec::new(),
            trainer: Trainer { command: Vec::new(), obstacle: || None },
        };
        Self { lab: Lab::open(options).unwrap(), folder }
    }

    /// Une partie dont le temps passe `rate` fois plus vite.
    fn play(&self, rate: f64) -> Play<'_> {
        self.open(rate, None).unwrap()
    }

    fn open(&self, rate: f64, bot: Option<&str>) -> Result<Play<'_>, GameError> {
        let opening = Opening {
            catalog: &Catalog::default(),
            settings: self.lab.settings(),
            bot_port: 0,
            bot: bot.map(str::to_owned),
            gpu: "Une carte".into(),
        };
        Play::open(&self.lab, Clock::hurried(rate), opening)
    }

    /// Les réglages tels que le disque les a gardés, une fois le labo fermé.
    fn close(self) -> Settings {
        drop(self.lab);
        serde_json::from_slice(&std::fs::read(self.folder.path().join("data").join(Lab::SETTINGS)).unwrap()).unwrap()
    }
}

/// Un programme qui ne fait que regarder, avec un interrupteur et un curseur. Dit chaque valeur que prend l'interrupteur.
fn watcher(play: &Play) -> Receiver<bool> {
    let address = play.desk.bot_address();
    let (says, said) = channel();
    std::thread::spawn(move || {
        let mut game = Bot::new("Veilleur")
            .version("7")
            .toggle("fire", "Tirer", "", false)
            .key("KeyV")
            .slider("margin", "Marge", "", 0.0..=1.0, 0.1, "", 0.5)
            .sees(Vision::square(64))
            .game(&address)
            .connect()
            .unwrap();
        let mut last = None;
        while let Ok(Some(_)) = game.next_frame() {
            if last.replace(game.toggle("fire")) != Some(game.toggle("fire")) && says.send(game.toggle("fire")).is_err()
            {
                return;
            }
        }
    });
    said
}

/// Joue jusqu'à ce que ce soit vrai, en donnant ses images au programme.
fn until(play: &mut Play, mut done: impl FnMut(&mut Play) -> bool) {
    let start = Instant::now();
    while !done(play) {
        assert!(start.elapsed() < Duration::from_secs(20), "cela n'arrive jamais");
        if let Some(cut) = play.step(SCREEN).cut {
            play.server.show(cut.label, |pixels| pixels.fill(0));
        }
        std::thread::sleep(Duration::from_micros(500));
    }
}

fn settle(play: &mut Play) {
    for _ in 0..3 {
        play.step(SCREEN);
    }
}

fn crossing() -> BenchConfig {
    BenchConfig::Crossing(CrossingConfig {
        speeds: CrossingSpeeds::Fixed { passes: 3, speed: 6.0 },
        distances: vec![10.0],
        ..CrossingConfig::default()
    })
}

#[test]
fn a_program_nobody_wrote_is_named() {
    let place = Place::new();
    let Err(GameError::Bot(why)) = place.open(1.0, Some("fantome")) else { panic!("le jeu s'est ouvert") };
    assert!(why.contains("fantome"), "{why}");
}

#[test]
fn the_click_that_enters_the_game_does_not_shoot() {
    let place = Place::new();
    let mut play = place.play(1.0);
    settle(&mut play);
    // L'arme se prend en main : elle ne tirerait pas avant.
    until(&mut play, |play| play.last_step > 1.0);
    assert!(!play.is_playing());
    play.press_button("MouseLeft");
    settle(&mut play);
    play.hands.release("MouseLeft");
    settle(&mut play);
    assert!(play.is_playing());
    assert_eq!(play.sim.stats().shots, 0);

    play.press_button("MouseLeft");
    settle(&mut play);
    assert_eq!(play.sim.stats().shots, 1);
}

#[test]
fn escape_opens_and_closes_the_interface_and_forgets_what_was_held() {
    let place = Place::new();
    let mut play = place.play(1.0);
    play.press_key("KeyW");
    play.press_key(ESCAPE);
    assert!(play.is_playing());
    play.press_key("KeyW");
    settle(&mut play);
    let start = play.sim.view().eye;
    until(&mut play, |play| play.sim.view().eye.distance(start) > 0.05);
    // Le relâchement ira à l'interface : la touche ne doit pas rester collée.
    play.press_key(ESCAPE);
    assert!(!play.is_playing());
    play.press_key(ESCAPE);
    until(&mut play, |play| play.last_step > 1.0);
    let here = play.sim.view().eye;
    settle(&mut play);
    assert!(play.sim.view().eye.distance(here) < 1e-3);
}

#[test]
fn a_bench_launched_from_the_interface_hides_it_then_brings_it_back() {
    let place = Place::new();
    let mut play = place.play(40.0);
    settle(&mut play);
    play.obey(GameCommand::StartBench { bench: crossing(), oracle: true }).unwrap();
    assert!(play.is_playing(), "l'interface couvrirait ce qu'on mesure");
    settle(&mut play);
    // Ni l'interface, ni une fenêtre qui passe devant n'interrompent une mesure.
    assert!(play.obey(GameCommand::Pause).is_err());
    play.leave();
    assert!(play.is_playing());

    until(&mut play, |play| play.ending.is_some());
    assert!(!play.is_playing());
    let run = play.take_ending().unwrap().unwrap();
    assert_eq!((run.player, run.headline.unit), (RunPlayer::Oracle, HeadlineUnit::Share));
    assert_eq!(run.headline.value, 1.0, "le jeu réussit tous les passages");
    assert!(!run.interrupted && !run.id.is_empty() && run.conditions.fps > 0.0);
    assert_eq!((run.conditions.view, run.conditions.gpu.as_str()), (SCREEN, "Une carte"));
    // Le résultat est gardé sous le même nom.
    play.close();
    let runs = place.folder.path().join("data/runs");
    drop(place.lab);
    assert!(runs.join(format!("{}.json", run.id)).exists());
}

#[test]
fn escape_stops_a_bench_and_shows_what_it_measured() {
    let place = Place::new();
    let mut play = place.play(40.0);
    play.press_key(ESCAPE);
    settle(&mut play);
    play.obey(GameCommand::StartBench { bench: crossing(), oracle: true }).unwrap();
    until(&mut play, |play| play.bench.as_ref().is_some_and(|bench| bench.done > 0));
    play.press_key(ESCAPE);
    settle(&mut play);
    assert!(!play.is_playing());
    assert!(play.take_ending().unwrap().unwrap().interrupted);

    // Arrêtée avant le premier passage, il n'y a rien à montrer.
    play.obey(GameCommand::StartBench { bench: crossing(), oracle: true }).unwrap();
    settle(&mut play);
    play.press_key(ESCAPE);
    settle(&mut play);
    assert_eq!(play.take_ending(), Some(None));
}

#[test]
fn a_person_who_aims_can_pause_their_own_bench() {
    let place = Place::new();
    let mut play = place.play(1.0);
    settle(&mut play);
    play.obey(GameCommand::StartBench { bench: BenchConfig::Aim(AimConfig::default()), oracle: false }).unwrap();
    settle(&mut play);
    play.leave();
    assert!(!play.is_playing());
    play.press_button("MouseLeft");
    settle(&mut play);
    assert!(play.is_playing() && play.sim.bench().is_some());
}

#[test]
fn a_program_receives_its_settings_and_its_key_changes_them() {
    let place = Place::new();
    let mut play = place.play(1.0);
    assert_eq!(play.obey(GameCommand::ResetBotParams), Err(NOBODY.to_owned()));
    let fire = watcher(&play);
    until(&mut play, |_| fire.try_recv() == Ok(false));
    play.press_key(ESCAPE);
    play.press_key("KeyV");
    until(&mut play, |_| fire.try_recv() == Ok(true));
    let margin = |value| GameCommand::SetBotParam { id: "margin".into(), value };
    play.obey(margin(ParamValue::Number(7.0))).unwrap();
    assert_eq!(play.server.status().unwrap().values["margin"], ParamValue::Number(1.0));
    assert!(play.obey(margin(ParamValue::Toggle(true))).is_err());
    assert!(play.obey(GameCommand::SetBotParam { id: "autre".into(), value: ParamValue::Toggle(true) }).is_err());

    // Il part et revient : ses réglages l'attendaient.
    play.server.dismiss();
    until(&mut play, |play| play.bot.is_none());
    let fire = watcher(&play);
    until(&mut play, |_| fire.try_recv() == Ok(true));
    play.obey(GameCommand::ResetBotParams).unwrap();
    until(&mut play, |_| fire.try_recv() == Ok(false));
    play.hands.release("KeyV");
    play.press_key("KeyV");
    until(&mut play, |_| fire.try_recv() == Ok(true));

    // Seul ce qui a été choisi est gardé.
    drop(play);
    let kept = &place.close().bot_params["Veilleur"];
    assert_eq!(*kept, BTreeMap::from([("fire".to_owned(), ParamValue::Toggle(true))]));
}

#[test]
fn a_result_of_a_program_says_which_one_and_with_what() {
    let place = Place::new();
    let mut play = place.play(40.0);
    play.obey(GameCommand::StartBench { bench: crossing(), oracle: false }).unwrap();
    settle(&mut play);
    let _bot = watcher(&play);
    until(&mut play, |play| play.sim.stats().shots > 0 || play.ending.is_some());
    let run = play.take_ending().unwrap().unwrap();
    let RunPlayer::Bot { name, version, params, values, remote } = run.player else { panic!("{:?}", run.player) };
    assert_eq!((name.as_str(), version.as_str(), remote), ("Veilleur", "7", false));
    assert_eq!((params.len(), &values["margin"]), (2, &ParamValue::Number(0.5)));
    assert_eq!((run.conditions.region, run.conditions.image), (Some([64, 64]), Some([64, 64])));
    assert!(run.conditions.latency.is_some_and(|latency| latency.total > 0.0));
}

#[test]
fn the_program_gets_the_middle_of_the_screen_as_fine_as_the_rules_say() {
    let place = Place::new();
    let mut play = place.play(1.0);
    settle(&mut play);
    assert!(play.step(SCREEN).cut.is_none(), "personne ne regarde");
    let _bot = watcher(&play);
    until(&mut play, |play| play.bot.is_some());
    let cut = play.step(SCREEN).cut.unwrap();
    assert_eq!((cut.cutting.origin, cut.cutting.region), ([608, 328], [64, 64]));
    assert_eq!((cut.label.image.width, cut.label.truth.is_none()), (64, true));
    assert_eq!(play.sim.frame(cut.label.id).unwrap().image, Some(cut.label.image));

    let rules = Rules { vision: VisionLimit::Low, truth: true, ..Rules::default() };
    play.obey(GameCommand::SetRules(rules)).unwrap();
    let cut = play.step(SCREEN).cut.unwrap();
    assert_eq!((cut.cutting.region, cut.label.image.width), ([64, 64], 32));
    assert!(cut.label.truth.is_some());
}

#[test]
fn what_the_interface_changes_is_applied_and_kept() {
    let place = Place::new();
    let mut play = place.play(1.0);
    settle(&mut play);
    let range = RangeSettings { distance: 23.0, ..RangeSettings::default() };
    play.obey(GameCommand::SetRange(range.clone())).unwrap();
    assert!((play.step(SCREEN).picture.figures[0].position.z + 23.0).abs() < 1e-3);

    assert!(play.desk.snapshot().bot_addresses.is_empty());
    play.obey(GameCommand::SetNetwork(Network { remote_bots: true, remote_lab: false })).unwrap();
    let port = play.server.address().port();
    let addresses = play.desk.snapshot().bot_addresses.clone();
    assert!(addresses.iter().all(|address| address.ends_with(&format!(":{port}")) && !address.starts_with("127.")));
    play.close();
    let kept = place.close();
    assert_eq!((kept.range, kept.network.remote_bots), (range, true));
}

#[test]
fn nobody_watching_the_graphics_card_rests() {
    let place = Place::new();
    let mut play = place.play(1.0);
    assert_eq!(play.max_fps(), Some(IDLE_FPS));
    play.press_key(ESCAPE);
    assert_eq!(play.max_fps(), None);
    play.press_key(ESCAPE);
    let _bot = watcher(&play);
    until(&mut play, |play| play.bot.is_some());
    assert_eq!(play.max_fps(), None, "le programme, lui, regarde");
}

#[test]
fn the_reticle_approaches_the_nearest_figure_ahead() {
    let view = |yaw: f32| View { eye: Vec3::Y * 1.65, yaw, pitch: 0.0, vertical_fov: 1.3 };
    let feet = [Vec3::new(-2.0, 0.0, -12.0), Vec3::new(0.4, 0.0, -12.0), Vec3::new(0.0, 0.0, 5.0)];
    assert_eq!(nearest(view(0.0), feet.into_iter()), Some(1));
    assert_eq!(nearest(view(0.17), feet.into_iter()), Some(0));
    assert_eq!(nearest(view(0.8), feet.into_iter()), None);
    assert_eq!(nearest(view(std::f32::consts::PI), feet.into_iter()), Some(2));
}
