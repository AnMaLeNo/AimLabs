//! La partie entière, sans fenêtre ni carte graphique : un vrai labo, un vrai pont, un vrai bot.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use aimlabs_bridge::{Bot, Game as Watching, Vision};
use aimlabs_core::bench::{AimConfig, BenchResult, CrossingConfig, CrossingSpeeds, HeadlineUnit};
use aimlabs_core::run::{Run, RunPlayer};
use aimlabs_core::settings::{Network, RangeSettings, Rules, VisionLimit};
use aimlabs_lab::{Game, LabOptions, Trainer};
use tempfile::TempDir;

use super::*;

const SCREEN: [u32; 2] = [1280, 720];

struct Home {
    lab: Lab,
    folder: TempDir,
}

impl Home {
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

/// Un bot qui ne fait que regarder, avec un interrupteur et un curseur. Dit à chaque image où est l'interrupteur, et s'en va
/// quand plus personne ne l'écoute.
fn watcher(play: &Play) -> Receiver<bool> {
    let address = play.desk.bot_address();
    let (says, said) = channel();
    std::thread::spawn(move || {
        let mut game = connected(&address);
        while game.next_frame().is_ok() && says.send(game.toggle("fire")).is_ok() {}
    });
    said
}

fn connected(address: &str) -> Watching {
    let bot = Bot::new("Veilleur").version("7").toggle("fire", "Tirer", "", false).key("KeyV");
    let bot = bot.slider("margin", "Marge", "", 0.0..=1.0, 0.1, "", 0.5);
    bot.sees(Vision::square(64)).game(address).connect().unwrap()
}

/// Joue jusqu'à ce que ce soit vrai, en donnant ses images au bot.
fn until(play: &mut Play, mut done: impl FnMut(&mut Play) -> bool) {
    let start = Instant::now();
    while !done(play) {
        assert!(start.elapsed() < Duration::from_secs(20), "cela n'arrive jamais");
        advance(play, Readiness::Ready);
        std::thread::sleep(Duration::from_micros(500));
    }
}

/// Une image, quand la scène dit cela de la précédente.
fn advance(play: &mut Play, readiness: Readiness) {
    play.hear_scene(readiness);
    if let Some(cut) = play.step(SCREEN).cut {
        play.server.show(cut.label, |pixels| pixels.fill(0));
    }
}

fn settle(play: &mut Play) {
    for _ in 0..3 {
        advance(play, Readiness::Ready);
    }
}

fn launch(play: &mut Play, bench: BenchConfig, player: BenchPlayer) {
    play.obey(GameCommand::StartBench { bench, player }).unwrap();
}

/// Ce que montre l'interface.
fn seen(play: &mut Play) -> GameSnapshot {
    play.publish();
    GameSnapshot::clone(&play.desk.snapshot())
}

fn crossing() -> BenchConfig {
    BenchConfig::Crossing(CrossingConfig {
        speeds: CrossingSpeeds::Fixed { passes: 3, speed: 6.0 },
        distances: vec![10.0],
        ..CrossingConfig::default()
    })
}

#[test]
fn a_bot_nobody_wrote_is_named() {
    let home = Home::new();
    let Err(GameError::Bot(why)) = home.open(1.0, Some("fantome")) else { panic!("le jeu s'est ouvert") };
    assert!(why.contains("fantome"), "{why}");
}

#[test]
fn the_click_that_enters_the_game_does_not_shoot() {
    let home = Home::new();
    let mut play = home.play(1.0);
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
    let home = Home::new();
    let mut play = home.play(1.0);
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
    let home = Home::new();
    let mut play = home.play(40.0);
    settle(&mut play);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    assert!(play.is_playing(), "l'interface couvrirait ce qu'on mesure");
    settle(&mut play);
    // Ni l'interface, ni une fenêtre qui passe devant n'interrompent une mesure.
    assert!(play.obey(GameCommand::Pause).is_err());
    play.leave();
    assert!(play.is_playing());

    until(&mut play, |play| play.ending.is_some());
    assert!(!play.is_playing() && seen(&mut play).stopped.is_none());
    let run = play.take_ending().unwrap().into_result().unwrap().unwrap();
    assert_eq!((run.player, run.headline.unit), (RunPlayer::Oracle, HeadlineUnit::Share));
    assert_eq!(run.headline.value, 1.0, "le jeu réussit tous les passages");
    assert!(run.interrupted.is_none() && !run.id.is_empty() && run.conditions.fps > 0.0);
    assert_eq!((run.conditions.view, run.conditions.gpu.as_str()), (SCREEN, "Une carte"));
    // Le résultat est gardé sous le même nom.
    play.close(None);
    let runs = home.folder.path().join("data/runs");
    drop(home.lab);
    assert!(runs.join(format!("{}.json", run.id)).exists());
}

#[test]
fn escape_stops_a_bench_and_shows_what_it_measured() {
    let home = Home::new();
    let mut play = home.play(40.0);
    play.press_key(ESCAPE);
    settle(&mut play);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    until(&mut play, |play| play.bench.as_ref().is_some_and(|bench| bench.done > 0));
    play.press_key(ESCAPE);
    settle(&mut play);
    assert!(!play.is_playing());
    let run = play.take_ending().unwrap().into_result().unwrap().unwrap();
    assert_eq!(run.interrupted, Some(Interruption::Stopped));
    let stopped = seen(&mut play).stopped.unwrap();
    assert_eq!((stopped.why, stopped.run, stopped.player), (Interruption::Stopped, Some(run.id), BenchPlayer::Oracle));

    // Arrêtée avant le premier passage, il n'y a pas de résultat à montrer.
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    assert!(seen(&mut play).stopped.is_none(), "c'était de l'épreuve d'avant");
    settle(&mut play);
    play.press_key(ESCAPE);
    settle(&mut play);
    let ending = play.take_ending().unwrap();
    assert_eq!(ending, Ending::Nothing(Interruption::Stopped));
    assert!(matches!(ending.into_result(), Ok(None)), "la personne le sait : ce n'est pas une erreur");
    assert_eq!(seen(&mut play).stopped.unwrap().run, None);
}

#[test]
fn a_bench_waits_for_the_models_it_shows() {
    let home = Home::new();
    let mut play = home.play(40.0);
    settle(&mut play);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    // La scène parle encore de l'image d'avant, où tout était là ; ensuite, de celles de l'épreuve.
    advance(&mut play, Readiness::Ready);
    let start = play.last_step;
    while play.last_step < start + 5.0 {
        advance(&mut play, Readiness::Loading(2));
        assert_eq!(play.sim.bench().unwrap().step, BenchStep::Loading);
    }
    until(&mut play, |play| play.ending.is_some());
    let run = play.take_ending().unwrap().into_result().unwrap().unwrap();
    assert_eq!((run.interrupted, run.headline.value), (None, 1.0));
}

#[test]
fn a_bench_is_not_passed_on_a_mannequin() {
    const WHY: &str = "Personnage inconnu : « x ».";
    let home = Home::new();
    let mut play = home.play(40.0);
    settle(&mut play);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    assert!(play.take_retry() && !play.take_retry(), "ce qui manquait a pu être réparé");
    // Ce qui manquait à l'image d'avant ne dit rien de l'épreuve.
    advance(&mut play, Readiness::Impossible(vec!["Autre chose.".into()]));
    assert!(play.ending.is_none());
    advance(&mut play, Readiness::Impossible(vec![WHY.into()]));
    let missing = Interruption::ModelMissing { why: WHY.into() };
    assert_eq!(seen(&mut play).stopped.unwrap().why, missing);
    let ending = play.take_ending().unwrap();
    assert_eq!(ending, Ending::Nothing(missing));
    let Err(GameError::Trial(why)) = ending.into_result() else { panic!("ce n'est pas un résultat") };
    assert!(why.contains(WHY), "{why}");
    assert!(!play.is_playing() && play.sim.bench().is_none(), "on revient à l'interface");
}

#[test]
fn a_person_who_aims_can_pause_their_own_bench() {
    let home = Home::new();
    let mut play = home.play(1.0);
    settle(&mut play);
    launch(&mut play, BenchConfig::Aim(AimConfig::default()), BenchPlayer::Human);
    settle(&mut play);
    play.leave();
    assert!(!play.is_playing());
    play.press_button("MouseLeft");
    settle(&mut play);
    assert!(play.is_playing() && play.sim.bench().is_some());
}

#[test]
fn a_bot_receives_its_settings_and_its_key_changes_them() {
    let home = Home::new();
    let mut play = home.play(1.0);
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
    drop(fire);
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
    let kept = &home.close().bot_params["Veilleur"];
    assert_eq!(*kept, BTreeMap::from([("fire".to_owned(), ParamValue::Toggle(true))]));
}

#[test]
fn a_result_of_a_bot_says_which_one_and_with_what() {
    let home = Home::new();
    let mut play = home.play(40.0);
    assert_eq!(play.offscreen_fps(), None);
    launch(&mut play, crossing(), BenchPlayer::Bot);
    settle(&mut play);
    // Elle l'attend, sans fatiguer la carte graphique.
    assert_eq!(seen(&mut play).bench.unwrap().step, BenchStep::WaitingForBot);
    let rhythm = |play: &mut Play| (play.offscreen_fps(), play.max_fps(120), seen(play).resting);
    assert_eq!(rhythm(&mut play), (Some(IDLE_FPS), Some(IDLE_FPS), true));
    let _bot = watcher(&play);
    until(&mut play, |play| play.bot.is_some());
    assert_eq!(rhythm(&mut play), (None, None, false));
    until(&mut play, |play| play.ending.is_some());
    let run = play.take_ending().unwrap().into_result().unwrap().unwrap();
    let RunPlayer::Bot { name, version, params, values, remote } = run.player else { panic!("{:?}", run.player) };
    assert_eq!((name.as_str(), version.as_str(), remote), ("Veilleur", "7", false));
    assert_eq!((params.len(), &values["margin"]), (2, &ParamValue::Number(0.5)));
    assert_eq!((run.conditions.region, run.conditions.image), (Some([64, 64]), Some([64, 64])));
    assert!(run.conditions.latency.is_some_and(|latency| latency.total > 0.0));
}

#[test]
fn a_bot_that_leaves_ends_its_bench_and_the_result_says_so() {
    let home = Home::new();
    let mut play = home.play(40.0);
    let gone = Interruption::BotLeft { name: "Veilleur".into() };
    // Assez longue pour ne pas finir d'elle-même pendant qu'il s'en va.
    let speeds = CrossingSpeeds::Fixed { passes: 200, speed: 10.0 };
    let endless = BenchConfig::Crossing(CrossingConfig { speeds, ..CrossingConfig::default() });
    for measured in [false, true] {
        launch(&mut play, endless.clone(), BenchPlayer::Bot);
        settle(&mut play);
        let bot = watcher(&play);
        until(&mut play, |play| {
            play.sim.bench().is_some_and(|bench| match bench.step {
                BenchStep::WaitingForBot | BenchStep::Loading => false,
                _ => bench.done > 0 || !measured,
            })
        });
        drop(bot);
        until(&mut play, |play| play.ending.is_some());
        assert_eq!(seen(&mut play).stopped.unwrap().why, gone);
        match play.take_ending().unwrap() {
            Ending::Measured(run) if measured => assert_eq!(run.interrupted, Some(gone.clone())),
            Ending::Nothing(why) if !measured => assert_eq!(why, gone),
            ending => panic!("{ending:?}"),
        }
    }
}

#[test]
fn a_trial_imposes_settings_that_are_not_kept() {
    let home = Home::new();
    let mut play = home.play(1.0);
    let imposed = |id: &str, value| Trial {
        bench: BenchConfig::Aim(AimConfig::default()),
        player: BenchPlayer::Bot,
        params: BTreeMap::from([(id.to_owned(), value)]),
    };
    play.sit(imposed("fire", ParamValue::Toggle(true))).unwrap();
    let fire = watcher(&play);
    until(&mut play, |_| fire.try_recv() == Ok(true));
    until(&mut play, |play| play.sim.bench().is_some_and(|bench| bench.step != BenchStep::WaitingForBot));
    assert_eq!(play.server.status().unwrap().values["fire"], ParamValue::Toggle(true));
    play.close(None);
    drop(fire);

    // Un réglage qu'il n'a pas, ou une valeur qu'il ramènerait dans ses bornes : ce ne serait pas l'épreuve demandée.
    let cases = [
        ("tir", ParamValue::Toggle(true), "« tir » ; il a : fire (true ou false), margin (de 0 à 1)"),
        ("margin", ParamValue::Number(7.0), "« margin » de « Veilleur » ne prend pas 7 : de 0 à 1"),
        ("fire", ParamValue::Number(1.0), "« fire » de « Veilleur » ne prend pas 1 : true ou false"),
    ];
    for (id, value, expected) in cases {
        let mut play = home.play(1.0);
        play.sit(imposed(id, value)).unwrap();
        let _bot = watcher(&play);
        until(&mut play, |play| play.ending.is_some());
        let Err(GameError::Trial(why)) = play.take_ending().unwrap().into_result() else { panic!("{id} est passé") };
        assert!(why.contains(expected), "{why}");
    }
    assert!(home.lab.settings().bot_params.is_empty());
}

#[test]
fn the_interface_knows_where_the_player_stands() {
    let home = Home::new();
    let mut play = home.play(1.0);
    let start = seen(&mut play).place;
    play.press_key(ESCAPE);
    play.press_key("KeyD");
    play.hands.move_mouse(-400.0, 0.0);
    until(&mut play, |play| seen(play).place.x > start.x + 0.3);
    let there = seen(&mut play).place;
    assert!(there.yaw > start.yaw + 1.0, "la gauche est positive : {there:?}");
    play.hands.release("KeyD");
    settle(&mut play);
    play.press_key("KeyT");
    settle(&mut play);
    assert_eq!(seen(&mut play).place, start, "la touche des cibles y ramène");
}

#[test]
fn the_interface_knows_what_the_keys_say() {
    let home = Home::new();
    let mut play = home.play(1.0);
    assert!(seen(&mut play).keyboard.is_empty(), "rien ne se devine");
    let french = BTreeMap::from([("KeyW".to_owned(), "z".to_owned()), ("Semicolon".to_owned(), "m".to_owned())]);
    play.set_keyboard(french.clone());
    assert_eq!(seen(&mut play).keyboard, french);
}

#[test]
fn the_bot_gets_the_middle_of_the_screen_as_fine_as_the_rules_say() {
    let home = Home::new();
    let mut play = home.play(1.0);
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
    let home = Home::new();
    let mut play = home.play(1.0);
    settle(&mut play);
    let range = RangeSettings { distance: 23.0, ..RangeSettings::default() };
    play.obey(GameCommand::SetRange(range.clone())).unwrap();
    assert!((play.step(SCREEN).picture.figures[0].position.z + 23.0).abs() < 1e-3);

    assert!(play.desk.snapshot().bot_addresses.is_empty());
    play.obey(GameCommand::SetNetwork(Network { remote_bots: true, remote_lab: false })).unwrap();
    let port = play.server.address().port();
    let addresses = play.desk.snapshot().bot_addresses.clone();
    assert!(addresses.iter().all(|address| address.ends_with(&format!(":{port}")) && !address.starts_with("127.")));
    let window = WindowPlace { corner: Some([-1200, 40]), size: [1600, 900] };
    play.keep_window(window);
    play.close(None);
    let kept = home.close();
    assert_eq!((kept.range, kept.network.remote_bots, kept.window), (range, true, Some(window)));
}

#[test]
fn closing_the_game_gives_back_what_the_bench_has_measured() {
    let home = Home::new();
    let mut play = home.play(40.0);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    until(&mut play, |play| play.sim.bench().is_some_and(|bench| bench.done > 0));
    let run = Ending::at_closing(Ok(None), play.close(None)).unwrap().unwrap();
    assert_eq!(run.interrupted, Some(Interruption::Stopped));
    assert!(matches!(run.result, BenchResult::Crossing(result) if !result.series[0].passes.is_empty()));

    // Ce qui l'a fait se fermer l'emporte.
    let mut play = home.play(40.0);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    let last = play.close(Some(&GameError::GraphicsLost));
    assert!(matches!(Ending::at_closing(Err(GameError::GraphicsLost), last), Err(GameError::GraphicsLost)));
}

#[test]
fn a_game_that_cannot_go_on_says_so_in_the_result() {
    let home = Home::new();
    let mut play = home.play(40.0);
    launch(&mut play, crossing(), BenchPlayer::Oracle);
    until(&mut play, |play| play.sim.bench().is_some_and(|bench| bench.done > 0));
    play.close(Some(&GameError::GraphicsLost));
    drop(home.lab);
    let [kept] = &std::fs::read_dir(home.folder.path().join("data/runs")).unwrap().collect::<Vec<_>>()[..] else {
        panic!("il fallait un résultat");
    };
    let run: Run = serde_json::from_slice(&std::fs::read(kept.as_ref().unwrap().path()).unwrap()).unwrap();
    let Some(Interruption::GameFailed { why }) = run.interrupted else { panic!("{:?}", run.interrupted) };
    assert!(why.contains("la carte graphique ne répond plus"), "{why}");
}

#[test]
fn nobody_watching_the_graphics_card_rests() {
    let home = Home::new();
    let mut play = home.play(1.0);
    assert_eq!(play.max_fps(120), Some(IDLE_FPS));
    play.press_key(ESCAPE);
    assert_eq!(play.max_fps(120), None);
    play.press_key(ESCAPE);
    let _bot = watcher(&play);
    until(&mut play, |play| play.bot.is_some());
    assert_eq!(play.max_fps(120), None, "le bot, lui, regarde");
}

#[test]
fn the_game_draws_no_more_images_than_someone_looks_at() {
    let home = Home::new();
    let mut play = home.play(1.0);
    let mut bot = connected(&play.desk.bot_address());
    let mut asks = |play: &mut Play, max_rate: f32| {
        bot.sees(Vision { max_rate, ..Vision::square(64) }).unwrap();
        until(play, |play| play.bot.as_ref().is_some_and(|bot| bot.max_rate.unwrap_or(0.0) == max_rate));
        (play.offscreen_fps(), play.max_fps(120))
    };
    assert_eq!(asks(&mut play, 769.2), (Some(770), Some(770)));
    // L'écran garde ce qu'il montre, et le jeu de quoi répondre.
    assert_eq!(asks(&mut play, 100.0), (Some(100), Some(120)));
    assert_eq!(asks(&mut play, 5.0), (Some(IDLE_FPS), Some(120)));
    assert_eq!(asks(&mut play, 0.0), (None, None));

    // Ce que demande le joueur l'emporte, avec ou sans fenêtre.
    let display = Display { max_fps: Some(90), ..play.display().clone() };
    play.obey(GameCommand::SetDisplay(display)).unwrap();
    assert_eq!(asks(&mut play, 769.2), (Some(90), Some(90)));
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
