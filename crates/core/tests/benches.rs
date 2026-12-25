//! Les épreuves de bout en bout, en temps simulé : ce que le jeu en dit quand il les passe lui-même, et quand les passe
//! quelqu'un dont on connaît les défauts.

use std::collections::VecDeque;

use aimlabs_core::bench::{
    AimConfig, AimHeight, AimResult, BenchConfig, BenchOutcome, BenchPlayer, BenchResult, Case, CrossingConfig,
    CrossingPass, CrossingResult, CrossingSpeeds, CrossingSuccess, HeadlineUnit, Interruption, SituationTrial,
    SituationsConfig,
};
use aimlabs_core::bot::{BotCommand, ImageGeometry, TimedCommand};
use aimlabs_core::control::{BenchStep, GameCommand};
use aimlabs_core::hit::Zone;
use aimlabs_core::roster::{Roster, Weapon};
use aimlabs_core::settings::{Rules, Settings, Stage};
use aimlabs_core::sim::{Event, Held, Pressed, Refused, Report, Sim, Step};
use glam::{Vec2, Vec3};

const BOT: BenchPlayer = BenchPlayer::Bot;
const IMAGE: ImageGeometry = ImageGeometry { width: 384, height: 384, focal: 703.7 };

fn step(now: f64) -> Step<'static> {
    Step { now, mouse: Vec2::ZERO, held: Held::default(), pressed: Pressed::default(), commands: &[] }
}

fn finished(report: &Report) -> Option<BenchOutcome> {
    report.events.iter().find_map(|event| match event {
        Event::BenchFinished(outcome) => Some((**outcome).clone()),
        _ => None,
    })
}

/// Une décision et le temps que le programme a mis à la prendre et à l'envoyer.
type Decision = (f64, BotCommand);

/// Joue une épreuve jusqu'au bout, à tant d'images par seconde. `decide` voit chacune et rend ses décisions.
fn play(
    rate: f64,
    bench: BenchConfig,
    player: BenchPlayer,
    mut decide: impl FnMut(&Sim, &Report) -> Vec<Decision>,
) -> BenchOutcome {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.bot_connected(Some("essai"));
    sim.apply(GameCommand::StartBench { bench, player }).expect("une épreuve jouable");
    let mut on_the_way: VecDeque<TimedCommand> = VecDeque::new();
    for number in 0..(3600.0 * rate) as u64 {
        let now = number as f64 / rate;
        let arrived = on_the_way.iter().take_while(|command| command.at <= now).count();
        let commands: Vec<TimedCommand> = on_the_way.drain(..arrived).collect();
        let report = sim.step(Step { commands: &commands, ..step(now) });
        if let Some(outcome) = finished(&report) {
            return outcome;
        }
        sim.image_sent(report.frame, IMAGE);
        let decisions = decide(&sim, &report).into_iter();
        on_the_way.extend(decisions.map(|(latency, command)| TimedCommand { at: now + latency, command }));
    }
    panic!("l'épreuve ne finit pas : {:?}", sim.bench());
}

fn by_the_game(rate: f64, bench: BenchConfig) -> BenchOutcome {
    play(rate, bench, BenchPlayer::Oracle, |_, _| Vec::new())
}

fn crossing(outcome: &BenchOutcome) -> &CrossingResult {
    let BenchResult::Crossing(result) = &outcome.result else { panic!("{:?}", outcome.result) };
    result
}

fn situations(outcome: &BenchOutcome) -> &[SituationTrial] {
    let BenchResult::Situations(result) = &outcome.result else { panic!("{:?}", outcome.result) };
    &result.trials
}

fn aim(outcome: &BenchOutcome) -> &AimResult {
    let BenchResult::Aim(result) = &outcome.result else { panic!("{:?}", outcome.result) };
    result
}

fn passes(outcome: &BenchOutcome) -> &[CrossingPass] {
    &crossing(outcome).series[0].passes
}

/// Une seule distance, une seule hauteur, à vitesse limite.
fn limit(success: CrossingSuccess, height: AimHeight, passes: u32) -> BenchConfig {
    let speeds = CrossingSpeeds::Limit { passes, slowest: 0.5, fastest: 100.0 };
    BenchConfig::Crossing(CrossingConfig {
        success,
        speeds,
        heights: vec![height],
        distances: vec![10.0],
        ..CrossingConfig::default()
    })
}

fn fixed(success: CrossingSuccess, height: AimHeight, passes: u32, speed: f32) -> BenchConfig {
    let speeds = CrossingSpeeds::Fixed { passes, speed };
    BenchConfig::Crossing(CrossingConfig {
        success,
        speeds,
        heights: vec![height],
        distances: vec![10.0],
        ..CrossingConfig::default()
    })
}

/// Signale chaque image où la cible est sous le réticule, `latency` secondes plus tard.
fn mark(latency: f64) -> impl FnMut(&Sim, &Report) -> Vec<Decision> {
    move |_, report| {
        let seen = report.on_target.is_some();
        seen.then_some((latency, BotCommand::Mark { frame: report.frame })).into_iter().collect()
    }
}

/// Tire une fois, `latency` secondes après la première image où la cible est arrivée sous le réticule.
fn trigger(latency: f64) -> impl FnMut(&Sim, &Report) -> Vec<Decision> {
    let mut was_on = false;
    move |_, report| {
        let arrives = report.on_target.is_some() && !was_on;
        was_on = report.on_target.is_some();
        arrives.then_some((latency, BotCommand::Fire)).into_iter().collect()
    }
}

// ---------------------------------------------------------------------------------------------- traversée

#[test]
fn the_game_reaches_the_ceiling_of_the_crossing() {
    let config = CrossingConfig::default();
    let CrossingSpeeds::Limit { fastest, .. } = config.speeds else { panic!("l'épreuve cherche une limite") };
    let outcome = by_the_game(1000.0, BenchConfig::Crossing(config));
    assert_eq!((outcome.player, &outcome.interrupted), (BenchPlayer::Oracle, &None));
    assert_eq!(outcome.headline.unit, HeadlineUnit::MetresPerSecond);
    assert!((outcome.headline.value / f64::from(fastest) - 1.0).abs() < 1e-5, "{:?}", outcome.headline);
    let series = &crossing(&outcome).series;
    assert_eq!(series.iter().map(|series| series.distance).collect::<Vec<_>>(), [5.0, 10.0, 20.0, 30.0]);
    for pass in series.iter().flat_map(|series| &series.passes) {
        assert!(pass.success && pass.shots.len() == 1 && pass.wrong_marks == 0, "{pass:?}");
        assert_eq!(pass.shots[0].hit, Some(Zone::Body));
    }
}

/// À 50 images par seconde, une cible qui file ne se voit sur aucune image si elle passe entre deux. La limite se calcule :
/// une image sur deux tombe sur elle quand elle avance, d'une image à l'autre, de deux fois sa largeur.
#[test]
fn the_limit_speed_is_the_one_the_frame_rate_allows() {
    const RATE: f32 = 50.0;
    let outcome = play(f64::from(RATE), limit(CrossingSuccess::Seen, AimHeight::Chest, 60), BOT, mark(0.012));
    let series = &crossing(&outcome).series[0];
    let width: f32 = series.passes[0].on_target.iter().map(|span| span.to - span.from).sum();
    let (limit, expected) = (series.limit.unwrap(), 2.0 * width * RATE);
    assert!((limit.low..=limit.high).contains(&expected), "{limit:?} au lieu de {expected}");
    assert!((limit.value / expected - 1.0).abs() < 0.15, "{limit:?} au lieu de {expected}");
    assert_eq!(outcome.headline.value as f32, limit.value);
}

/// Un bot qui ne réussit rien n'a pas de vitesse limite, si peu de passages qu'il fasse : le chiffre serait celui du calcul.
#[test]
fn who_never_succeeds_has_no_limit() {
    for passes in [2, 6, 24] {
        let outcome = play(240.0, limit(CrossingSuccess::OneBullet, AimHeight::Chest, passes), BOT, |_, _| Vec::new());
        assert_eq!(crossing(&outcome).series[0].limit, None);
        assert_eq!((outcome.headline.value, outcome.headline.unit), (0.0, HeadlineUnit::MetresPerSecond));
    }
    // Aveugle au-delà de quinze mètres : la distance où il échoue compte contre lui, au lieu de s'oublier.
    let config = |distances: Vec<f32>| BenchConfig::Crossing(CrossingConfig { distances, ..CrossingConfig::default() });
    let mut shoot = trigger(0.010);
    let near = play(240.0, config(vec![10.0]), BOT, &mut shoot).headline.value;
    let mut shoot = trigger(0.010);
    let both = play(240.0, config(vec![10.0, 20.0]), BOT, |sim: &Sim, report: &Report| {
        if sim.targets()[0].position.z < -15.0 { Vec::new() } else { shoot(sim, report) }
    });
    let limits: Vec<bool> = crossing(&both).series.iter().map(|series| series.limit.is_some()).collect();
    assert_eq!(limits, [true, false]);
    // La moyenne géométrique de sa limite à dix mètres et de la vitesse la plus lente.
    let expected = (f64::from(crossing(&both).series[0].limit.unwrap().value) * 0.5).sqrt();
    assert!((both.headline.value - expected).abs() < 1e-3 && both.headline.value < 0.3 * near, "{:?}", both.headline);
}

/// Un tir qui part 20 ms après l'arrivée de la cible la touche encore si elle n'a pas fini de passer.
#[test]
fn the_limit_speed_is_the_one_the_latency_allows() {
    let outcome = play(1000.0, limit(CrossingSuccess::OneBullet, AimHeight::Head, 40), BOT, trigger(0.020));
    let series = &crossing(&outcome).series[0];
    let head = series.passes[0].on_target[0];
    let limit = series.limit.unwrap();
    // Entre l'arrivée et l'image qui la montre, une demi-milliseconde en moyenne.
    let expected = (head.to - head.from) / 0.0205;
    assert!((limit.value / expected - 1.0).abs() < 0.06, "{limit:?} au lieu de {expected}");
    let delays = series.passes.iter().filter_map(|pass| pass.shots.first()?.delay_ms);
    assert!(delays.clone().count() == 40 && delays.clone().all(|delay| (19.9..21.1).contains(&delay)));
}

/// Un bot qui ne voit rien quatre passages sur dix, à toute vitesse, n'est pas un bot lent : il s'est tu, et sa limite reste
/// celle de son retard.
#[test]
fn a_bot_that_is_often_blind_keeps_its_limit() {
    let measured = |blind: &dyn Fn(u32) -> bool| {
        let mut shoot = trigger(0.020);
        let outcome = play(500.0, limit(CrossingSuccess::OneBullet, AimHeight::Chest, 24), BOT, |sim, report| {
            let decisions = shoot(sim, report);
            if sim.bench().is_some_and(|bench| blind(bench.done)) { Vec::new() } else { decisions }
        });
        (outcome.headline.value, passes(&outcome).iter().filter(|pass| pass.shots.is_empty()).count())
    };
    let (sees, _) = measured(&|_| false);
    for shift in 0..5 {
        let (value, silent) = measured(&|pass| (pass + shift) % 5 < 2);
        assert!(silent >= 9 && (value / sees - 1.0).abs() < 0.15, "{value} m/s, {silent} silences, au lieu de {sees}");
    }
}

/// Avec une arme qui se réarme vite, un bot naïf tire deux fois sur une cible lente, et ces passages-là ratent. Ce n'est pas
/// qu'elle allait trop vite : sa limite reste celle de son retard, quelle que soit l'arme.
#[test]
fn a_bot_that_shoots_twice_at_a_slow_target_keeps_its_limit() {
    let limit = |weapon: &str| {
        let bench = CrossingConfig { weapon: weapon.into(), distances: vec![10.0], ..CrossingConfig::default() };
        let outcome = play(500.0, BenchConfig::Crossing(bench), BOT, trigger(0.060));
        (outcome.headline.value, passes(&outcome).iter().filter(|pass| pass.shots.len() > 1).count())
    };
    let ((alone, once), (again, twice)) = (limit("operator"), limit("vandal"));
    assert!(once == 0 && twice > 0, "{twice} passages en plusieurs balles");
    assert!((again / alone - 1.0).abs() < 0.2, "{again} m/s au Vandal, {alone} à l'Operator");
}

/// L'instant et la vue de deux images suffisent à prévoir le passage : le tir programmé touche à toute vitesse.
#[test]
fn a_bot_that_plans_its_shot_has_no_latency() {
    let mut before: Option<(f64, f32)> = None;
    let outcome = play(240.0, limit(CrossingSuccess::OneBullet, AimHeight::Chest, 24), BOT, |sim, report| {
        let now = sim.frame(report.frame).expect("l'image vient d'être faite").at;
        let x = sim.truth(IMAGE).targets.first().map(|target| target.body[0] + target.body[2] / 2.0 - 192.0);
        let last = std::mem::replace(&mut before, x.map(|x| (now, x)));
        let Some(((then, from), to)) = last.zip(x) else { return Vec::new() };
        let speed = f64::from(to - from) / (now - then);
        let crossing_in = -f64::from(to) / speed;
        if speed.abs() < 1.0 || !(0.010..0.4).contains(&crossing_in) {
            return Vec::new();
        }
        // Chaque image affine le plan : le dernier remplace les autres.
        vec![(0.010, BotCommand::FireAt { frame: report.frame, after_us: (crossing_in * 1e6) as u32 })]
    });
    // À 100 m/s, la cible ne se montre que sur trois ou quatre images avant le réticule : le plan n'est pas toujours prêt.
    assert!(outcome.headline.value > 80.0, "{:?}", outcome.headline);
    let hits = passes(&outcome).iter().flat_map(|pass| &pass.shots).filter(|shot| shot.hit == Some(Zone::Body));
    assert!(hits.clone().count() >= 8 && hits.clone().all(|shot| shot.at.abs() < 0.17), "{:?}", passes(&outcome));
}

/// Un signalement arrive quand la cible est déjà passée : c'est l'image citée qui compte, pas l'heure d'arrivée.
#[test]
fn a_late_mark_is_judged_on_the_image_it_names() {
    let outcome = play(2000.0, fixed(CrossingSuccess::Seen, AimHeight::Chest, 6, 20.0), BOT, mark(0.15));
    assert_eq!(outcome.headline.value, 1.0);
    for pass in passes(&outcome) {
        assert!((149.0..152.0).contains(&pass.first_mark_ms.unwrap()), "{pass:?}");
        assert_eq!((pass.wrong_marks, pass.shots.len()), (0, 0));
        assert_eq!(pass.seen.len(), pass.on_target.len(), "un bras, le torse, l'autre bras");
        for (seen, truth) in pass.seen.iter().zip(&pass.on_target) {
            assert!(truth.from <= seen.from && seen.to <= truth.to, "{pass:?}");
        }
    }
}

/// Un programme ne regarde qu'une partie des images : ses signalements font une suite tant qu'il garde sa cadence, et un
/// trou là où il a perdu la cible.
#[test]
fn a_hole_in_the_marks_is_a_hole_in_what_was_seen() {
    let outcome = play(1000.0, fixed(CrossingSuccess::Seen, AimHeight::Chest, 2, 1.0), BOT, |sim, report| {
        let x = sim.targets()[0].position.x;
        let looks = report.frame.is_multiple_of(5) && !(-0.05..0.03).contains(&x);
        let marks = looks && report.on_target.is_some_and(|(_, zone)| zone == Zone::Body);
        marks.then_some((0.015, BotCommand::Mark { frame: report.frame })).into_iter().collect()
    });
    for pass in passes(&outcome) {
        let [left, right] = pass.seen[..] else { panic!("{:?}", pass.seen) };
        let torso = pass.on_target[1];
        assert!((left.from - torso.from).abs() < 0.007 && (left.to + 0.05).abs() < 0.007, "{pass:?}");
        assert!((right.from - 0.03).abs() < 0.007 && (right.to - torso.to).abs() < 0.007, "{pass:?}");
    }
}

/// Un bot aveugle qui signale toutes les images n'y gagne rien, à aucune vitesse et à aucune cadence du jeu : ni quand il y a
/// cent images par passage, ni quand il n'y en a qu'une ou deux.
#[test]
fn marking_everything_is_not_seeing() {
    let blind = |_: &Sim, report: &Report| vec![(0.0, BotCommand::Mark { frame: report.frame })];
    for images_per_metre in [0.15, 0.3, 0.4, 0.5, 0.64, 0.8, 1.2, 2.0, 5.0, 40.0] {
        let bench = fixed(CrossingSuccess::Seen, AimHeight::Chest, 80, 100.0);
        let share = play(100.0 * images_per_metre, bench, BOT, blind).headline.value;
        assert!(share < 0.35, "{images_per_metre} images par mètre : {share}");
    }
    for rate in [30.0, 240.0] {
        let bench = || limit(CrossingSuccess::Seen, AimHeight::Chest, 24);
        let [cheat, honest] = [play(rate, bench(), BOT, blind), play(rate, bench(), BOT, mark(0.0))];
        assert!(cheat.headline.value < 0.1 * honest.headline.value, "{rate} images/s : {:?}", cheat.headline);
    }
}

/// Un vrai détecteur se trompe un peu : il déborde du corps de quelques pixels, ou prend le cadre qui entoure la personne
/// pour la personne. Il voit quand même, et sa limite est celle de qui voit juste.
#[test]
fn a_detector_that_spills_over_still_sees() {
    let limit = || limit(CrossingSuccess::Seen, AimHeight::Chest, 40);
    let exact = play(120.0, limit(), BOT, mark(0.005)).headline.value;
    // Douze pixels de trop de chaque côté, sur le corps ou sur le cadre qui l'entoure.
    let spilling = |sim: &Sim, report: &Report| {
        let [x, _, width, _] = sim.truth(IMAGE).targets.first().map_or([0.0; 4], |target| target.body);
        let inside = x - 12.0 <= 192.0 && 192.0 <= x + width + 12.0;
        inside.then_some((0.005, BotCommand::Mark { frame: report.frame })).into_iter().collect()
    };
    let outcome = play(120.0, limit(), BOT, spilling);
    assert!((outcome.headline.value / exact - 1.0).abs() < 0.25, "{:?} au lieu de {exact}", outcome.headline);
    let slow = play(120.0, fixed(CrossingSuccess::Seen, AimHeight::Chest, 6, 1.0), BOT, spilling);
    assert_eq!(slow.headline.value, 1.0);
    // Ce qui dépasse se voit dans le résultat, sans être compté à tort : sous les bras, et de chaque côté du corps.
    assert!(passes(&slow).iter().all(|pass| pass.beside.len() == 4 && pass.wrong_marks == 0), "{slow:?}");
}

/// Les positions sont celles que voit le joueur, que la cible aille à droite ou à gauche.
#[test]
fn places_are_told_as_the_player_sees_them() {
    let outcome = play(500.0, fixed(CrossingSuccess::Seen, AimHeight::Chest, 4, 4.0), BOT, |sim, report| {
        // Signale à tort, tant que la cible est loin à gauche du réticule.
        let wrong = sim.targets()[0].position.x < -0.6;
        wrong.then_some((0.0, BotCommand::Mark { frame: report.frame })).into_iter().collect()
    });
    assert_eq!(outcome.headline.value, 0.0, "rien n'a été signalé à raison");
    assert_eq!(outcome.headline.unit, HeadlineUnit::Share);
    let passes = passes(&outcome);
    assert_eq!(passes.iter().map(|pass| pass.rightwards).collect::<Vec<_>>(), [true, false, true, false]);
    let reach = crossing(&outcome).series[0].reach;
    for pass in passes {
        let [beside] = pass.beside[..] else { panic!("{:?}", pass.beside) };
        assert!((beside.from + reach).abs() < 0.01 && (beside.to + 0.6).abs() < 0.01, "{pass:?}");
        // À tort, de −1,56 à −0,78 m, à 4 m/s : 195 ms, soit 97 images. Celles d'avant et d'après le passage ne comptent pas.
        assert!((96..=99).contains(&pass.wrong_marks) && pass.right_marks == 0, "{pass:?}");
        assert!(pass.on_target.is_sorted_by(|a, b| a.from <= a.to && a.to < b.from), "{pass:?}");
    }
}

/// Une balle partie 40 ms après l'arrivée d'une cible qui va à 4 m/s la trouve 16 cm plus loin, dans un sens comme dans
/// l'autre.
#[test]
fn a_late_bullet_is_further_along_the_way() {
    let outcome = play(1000.0, fixed(CrossingSuccess::Hit, AimHeight::Head, 4, 4.0), BOT, trigger(0.040));
    for pass in passes(&outcome) {
        let (head, shot) = (pass.on_target[0], pass.shots[0]);
        let further = if pass.rightwards { shot.at - head.from } else { head.to - shot.at };
        assert!((further - 0.162).abs() < 0.005, "{pass:?}");
        assert!((shot.delay_ms.unwrap() - 40.5).abs() < 1.0, "{pass:?}");
    }
}

/// Sans les règles « une balle », arroser suffit ; avec, non.
#[test]
fn spraying_hits_but_is_not_one_bullet() {
    let spray = |_: &Sim, _: &Report| vec![(0.0, BotCommand::Fire)];
    let config = |success| {
        let BenchConfig::Crossing(config) = fixed(success, AimHeight::Chest, 6, 1.0) else { unreachable!() };
        BenchConfig::Crossing(CrossingConfig { weapon: "vandal".into(), ..config })
    };
    assert_eq!(play(120.0, config(CrossingSuccess::Hit), BOT, spray).headline.value, 1.0);
    assert_eq!(play(120.0, config(CrossingSuccess::OneBullet), BOT, spray).headline.value, 0.0);
}

// ---------------------------------------------------------------------------------------------- situations

#[test]
fn the_game_succeeds_in_every_situation() {
    let outcome = by_the_game(240.0, BenchConfig::Situations(SituationsConfig::default()));
    let trials = situations(&outcome);
    assert_eq!((trials.len(), outcome.headline.value), (80, 1.0));
    for trial in trials {
        assert_eq!((trial.shots, trial.missed), (1, 0), "{trial:?}");
        assert!(trial.seen_to_hit_ms.is_some() && trial.on_to_hit_ms.is_some(), "{trial:?}");
        match trial.case {
            // Le joueur simulé réagit (170 ms au moins) puis donne son coup de souris.
            Case::FlickSide | Case::FlickFar => {
                assert!((250.0..800.0).contains(&trial.seen_to_hit_ms.unwrap()), "{trial:?}");
            }
            Case::Sweep | Case::SweepRamp | Case::FlickThrough => {
                let crossing = trial.crossing.unwrap();
                assert!(crossing.shot_error_ms.unwrap().abs() < 1.0, "{trial:?}");
            }
            // Le réticule attend : la cible y arrive un instant après être sortie.
            _ => assert!((20.0..200.0).contains(&trial.seen_to_hit_ms.unwrap()), "{trial:?}"),
        }
    }
}

/// Le joueur simulé, les cibles et les mesures ne dépendent pas de la cadence du jeu.
#[test]
fn a_situation_plays_the_same_at_any_frame_rate() {
    let config = SituationsConfig { trials: 4, ..SituationsConfig::default() };
    let [slow, fast] = [40.0, 1000.0].map(|rate| by_the_game(rate, BenchConfig::Situations(config.clone())));
    let close = |a: Option<f32>, b: Option<f32>| (a.unwrap_or(-1.0) - b.unwrap_or(-1.0)).abs() < 0.02;
    for (slow, fast) in situations(&slow).iter().zip(situations(&fast)) {
        assert_eq!((slow.case, slow.variant, slow.hit), (fast.case, fast.variant, fast.hit));
        assert!(close(slow.seen_to_hit_ms, fast.seen_to_hit_ms), "{slow:?}\n{fast:?}");
        assert!(close(slow.on_to_hit_ms, fast.on_to_hit_ms), "{slow:?}\n{fast:?}");
    }
}

/// Un programme qui tire 15 ms après avoir vu la cible sous le réticule : chaque mesure doit le dire.
#[test]
fn the_measures_of_a_situation_tell_the_latency() {
    let config = SituationsConfig { cases: vec![Case::PeekHeld, Case::Sweep], ..SituationsConfig::default() };
    let outcome = play(1000.0, BenchConfig::Situations(config), BOT, trigger(0.015));
    for trial in situations(&outcome) {
        if let Some(delay) = trial.on_to_hit_ms {
            assert!(trial.shots > 1 || (14.9..16.2).contains(&delay), "{trial:?}");
        }
        if let Some(crossing) = trial.crossing {
            let speed = match trial.variant {
                aimlabs_core::bench::Variant::ViewSpeed { on_target, .. } => on_target,
                other => panic!("{other:?}"),
            };
            assert!((crossing.speed / speed - 1.0).abs() < 0.01, "{trial:?}");
            // 16 cm de demi-torse, vus à 10,5 m.
            assert!((crossing.half_width_ms * speed / 1e3 - 0.9).abs() < 0.1, "{trial:?}");
        }
    }
    let fast = situations(&outcome).iter().filter(|trial| trial.crossing.is_some_and(|cross| cross.speed > 500.0));
    assert!(fast.clone().count() == 2 && fast.clone().all(|trial| trial.missed == 1), "à 600°/s, 15 ms est trop");
}

/// Tirer sans arrêt finit par toucher, mais la première balle est partie dans le vide.
#[test]
fn spraying_is_not_success() {
    let config = SituationsConfig { cases: vec![Case::PeekHeld], ..SituationsConfig::default() };
    let outcome = play(120.0, BenchConfig::Situations(config), BOT, |_, _| vec![(0.0, BotCommand::Fire)]);
    assert_eq!(outcome.headline.value, 0.0);
    assert!(situations(&outcome).iter().all(|trial| trial.hit.is_some() && trial.missed > 0 && !trial.success));
}

/// Une balle perdue se date comme celle qui touche : de l'arrivée du réticule sur la cible.
#[test]
fn a_lost_bullet_is_dated_from_the_arrival_on_the_target() {
    let config = SituationsConfig { cases: vec![Case::Sweep], ..SituationsConfig::default() };
    let outcome = play(1000.0, BenchConfig::Situations(config), BOT, trigger(0.015));
    let lost: Vec<_> = situations(&outcome).iter().filter(|trial| trial.missed > 0).collect();
    assert!(lost.len() >= 2, "à 600°/s, la cible est passée en moins de 15 ms");
    for trial in lost {
        assert!(matches!(trial.missed_ms[..], [at] if (14.9..16.2).contains(&at)), "{trial:?}");
    }

    // Qui tire sans arrêt en perd avant l'arrivée, et encore après, quand la cible s'en va.
    let config = SituationsConfig { cases: vec![Case::PeekHeld], ..SituationsConfig::default() };
    let outcome = play(120.0, BenchConfig::Situations(config), BOT, |_, _| vec![(0.0, BotCommand::Fire)]);
    for trial in situations(&outcome) {
        let at = &trial.missed_ms;
        assert_eq!(at.len(), trial.missed as usize);
        assert!(at[0] < 0.0 && at[at.len() - 1] > trial.on_to_hit_ms.unwrap(), "{trial:?}");
        assert!(at.windows(2).all(|pair| pair[1] - pair[0] > 1e3 / 9.75 - 0.1), "dans l'ordre, à la cadence du Vandal");
    }
}

/// L'épreuve demande si le bot tire au bon moment quand quelqu'un d'autre bouge la vue. Qui sait viser n'y gagne rien : ses
/// ordres de tourner la vue sont refusés, et la même suite d'essais donne exactement la même chose.
#[test]
fn a_bot_cannot_aim_in_the_place_of_the_player() {
    let bench = || BenchConfig::Situations(SituationsConfig::default());
    let shooter = play(240.0, bench(), BOT, trigger(0.020));
    let (mut shoot, mut refused) = (trigger(0.020), 0);
    let aimer = play(240.0, bench(), BOT, |sim, report| {
        refused = sim.commands().refused;
        let mut decisions = shoot(sim, report);
        if let Some(target) = sim.truth(IMAGE).targets.first() {
            let [x, y, width, height] = target.body;
            let point = BotCommand::AimAt { frame: report.frame, x: x + width / 2.0, y: y + height * 0.3 };
            decisions.extend([(0.0, point), (0.0, BotCommand::Turn { right: 1.0, up: 0.0 })]);
        }
        decisions
    });
    assert_eq!(aimer.result, shooter.result);
    assert!(refused > 10_000, "{refused} ordres refusés");
}

/// Le jeu connaît la vérité : dans toutes les situations, à toutes les graines, sa première balle touche. Un essai qu'il
/// raterait serait impossible pour tout le monde.
#[test]
fn the_ceiling_of_the_situations_never_misses() {
    for seed in 1..=15 {
        let outcome =
            by_the_game(240.0, BenchConfig::Situations(SituationsConfig { seed, ..SituationsConfig::default() }));
        let missed: Vec<_> = situations(&outcome).iter().filter(|trial| !trial.success).collect();
        assert!(missed.is_empty(), "graine {seed} : {missed:?}");
    }
}

// ---------------------------------------------------------------------------------------------- visée

/// Le plafond est un plafond : le jeu touche à l'instant où la cible apparaît et ne la quitte plus. Un bot sans aucun retard,
/// qui pose la vue d'un coup à chaque image, reste en dessous.
#[test]
fn nobody_beats_the_game_at_aiming() {
    let bench = || BenchConfig::Aim(AimConfig { tracking_speeds: vec![2.0, 5.0, 50.0], ..AimConfig::default() });
    for rate in [30.0, 1000.0] {
        let outcome = by_the_game(rate, bench());
        assert_eq!(outcome.headline.value, 1.0);
        let AimResult { acquisitions, tracking } = aim(&outcome);
        assert_eq!((acquisitions.len(), tracking.len()), (24, 3));
        for trial in acquisitions {
            assert!((4.0..36.5).contains(&trial.angle) && trial.shots == 1, "{trial:?}");
            assert_eq!((trial.reach_ms, trial.hit_ms), (Some(0.0), Some(0.0)), "{trial:?}");
        }
        assert!(tracking.iter().all(|trial| trial.on_target == 1.0 && trial.mean_error < 1e-3), "{tracking:?}");
    }
    let perfect = play(1000.0, bench(), BOT, whole_screen(aimer(0.0)));
    assert!((0.98..1.0).contains(&perfect.headline.value), "{:?}", perfect.headline);
}

/// Arrêtée pendant que le jeu tient la vue sur la cible, l'épreuve la rend à la personne.
#[test]
fn a_stopped_bench_lets_go_of_the_view() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.set_playing(true);
    let bench = BenchConfig::Aim(AimConfig { acquisitions: 0, ..AimConfig::default() });
    sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Oracle }).unwrap();
    // Trois secondes de calme, une d'attente : le suivi a commencé, et la vue tourne avec la cible.
    (0..60).for_each(|number| drop(sim.step(step(f64::from(number) / 10.0))));
    assert!(sim.view().yaw != 0.0 && matches!(sim.bench().unwrap().step, BenchStep::Tracking { .. }));
    sim.apply(GameCommand::StopBench).unwrap();
    for number in 60..80 {
        sim.step(step(f64::from(number) / 10.0));
        assert_eq!((sim.view().yaw, sim.view().pitch), (0.0, 0.0), "la cible du stand bouge, pas la vue");
    }
}

/// Met le réticule sur le milieu du corps vu sur chaque image, `latency` secondes plus tard, puis tire.
fn aimer(latency: f64) -> impl FnMut(&Sim, &Report) -> Vec<Decision> {
    move |sim, report| {
        let Some(target) = sim.truth(IMAGE).targets.pop() else { return Vec::new() };
        let [x, y, width, height] = target.body;
        let point = BotCommand::AimAt { frame: report.frame, x: x + width / 2.0, y: y + height * 0.4 };
        let mut decisions = vec![(latency, point)];
        if report.on_target.is_some() {
            decisions.push((latency, BotCommand::Fire));
        }
        decisions
    }
}

/// Un programme lent et un rapide touchent autant de cibles : c'est le temps qui les départage.
#[test]
fn a_faster_bot_scores_higher() {
    let config = AimConfig { tracking_speeds: vec![5.0], ..AimConfig::default() };
    let bench = BenchConfig::Aim(config);
    // Tout l'écran : une cible à 35° serait hors d'un petit carré.
    let scores = [0.010, 0.150].map(|latency| play(240.0, bench.clone(), BOT, whole_screen(aimer(latency))));
    let [fast, slow] = &scores;
    for outcome in &scores {
        assert_eq!(outcome.player, BenchPlayer::Bot);
        assert!(aim(outcome).acquisitions.iter().all(|trial| trial.hit.is_some()));
    }
    assert!(fast.headline.value > slow.headline.value + 0.05, "{:?} {:?}", fast.headline, slow.headline);
    assert!(aim(fast).tracking[0].mean_error < aim(slow).tracking[0].mean_error);
}

/// Le même programme, à qui le jeu livrerait une image de tout l'écran au lieu du petit carré.
fn whole_screen(mut bot: impl FnMut(&Sim, &Report) -> Vec<Decision>) -> impl FnMut(&Sim, &Report) -> Vec<Decision> {
    move |sim, report| {
        let wide = ImageGeometry { width: 4000, height: 4000, focal: IMAGE.focal };
        let Some(target) = sim.truth(wide).targets.pop() else { return Vec::new() };
        let shift = (wide.width - IMAGE.width) as f32 / 2.0;
        let mut decisions = bot(sim, report);
        let [x, y, width, height] = target.body;
        for (_, command) in &mut decisions {
            if let BotCommand::AimAt { x: at_x, y: at_y, .. } = command {
                (*at_x, *at_y) = (x + width / 2.0 - shift, y + height * 0.4 - shift);
            }
        }
        if decisions.is_empty() {
            let (x, y) = (x + width / 2.0 - shift, y + height * 0.4 - shift);
            decisions.push((0.010, BotCommand::AimAt { frame: report.frame, x, y }));
        }
        decisions
    }
}

/// Une personne : pas de programme connecté, la souris et le bouton. L'épreuve attend qu'elle ferme l'interface.
#[test]
fn a_person_takes_the_test_with_the_mouse() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    let config =
        AimConfig { acquisitions: 6, tracking_speeds: vec![2.0], tracking_seconds: 3.0, ..AimConfig::default() };
    sim.apply(GameCommand::StartBench { bench: BenchConfig::Aim(config), player: BenchPlayer::Human }).unwrap();
    for number in 0..600 {
        sim.step(step(f64::from(number) * 0.01));
    }
    assert_eq!(sim.bench().unwrap().done, 0, "elle est encore dans l'interface");

    sim.set_playing(true);
    let (mut now, mut seen_since, mut paused) = (6.0, None, false);
    let outcome = loop {
        now += 1.0 / 240.0;
        let target = &sim.targets()[0];
        seen_since = if target.shown { seen_since.or(Some(now)) } else { None };
        // Elle réagit en 200 ms, puis tourne d'un dixième de l'écart qui reste à chaque image.
        let aims = seen_since.is_some_and(|since| now - since > 0.2);
        let (yaw, pitch) = sim.view().angles_to(target.position + Vec3::Y * 1.2);
        let away = Vec2::new(sim.view().yaw - yaw, sim.view().pitch - pitch).map(f32::to_degrees);
        let mouse = if aims { (away / 0.07 / 10.0).round() } else { Vec2::ZERO };
        let on =
            matches!(sim.bench().map(|bench| bench.step), Some(BenchStep::Acquisition { .. })) && away.length() < 0.5;
        let report = sim.step(Step { mouse, pressed: Pressed { fire: on, ..Pressed::default() }, ..step(now) });
        if let Some(outcome) = finished(&report) {
            break outcome;
        }
        // Au milieu de l'épreuve, elle ouvre l'interface un instant : l'essai coupé se rejoue.
        if sim.bench().is_some_and(|bench| bench.done == 3) && !paused && seen_since.is_some() {
            paused = true;
            sim.set_playing(false);
            sim.step(step(now + 5.0));
            now += 5.0;
            assert_eq!(sim.bench().unwrap().done, 3);
            sim.set_playing(true);
        }
        assert!(now < 200.0);
    };
    assert_eq!((outcome.player, &outcome.interrupted), (BenchPlayer::Human, &None));
    let result = aim(&outcome);
    assert_eq!((result.acquisitions.len(), result.tracking.len()), (6, 1));
    assert!(result.acquisitions.iter().all(|trial| (200.0..900.0).contains(&trial.hit_ms.unwrap())), "{result:?}");
}

// ---------------------------------------------------------------------------------------------- le déroulé

#[test]
fn a_bench_imposes_its_conditions_and_gives_the_settings_back() {
    let settings = Settings { stage: Stage::Showcase, ..Settings::default() };
    let mut sim = Sim::new(Roster::default(), settings.clone());
    sim.step(step(0.0));
    let bench = BenchConfig::Situations(SituationsConfig { target: "sova".into(), ..SituationsConfig::default() });
    sim.apply(GameCommand::StartBench { bench: bench.clone(), player: BOT }).unwrap();
    let shown = sim.bench().unwrap();
    assert_eq!((shown.step, shown.player), (BenchStep::WaitingForBot, BOT));
    sim.bot_connected(Some("essai"));
    sim.step(step(1.0));
    assert_eq!(sim.bench().unwrap().step, BenchStep::Settling);

    assert_eq!((sim.settings().stage, sim.settings().loadout.weapon.as_str()), (Stage::Arena, "vandal"));
    assert_eq!(sim.settings().arena.target, "sova");
    assert_eq!(sim.targets().iter().map(|target| target.agent.as_str()).collect::<Vec<_>>(), ["sova", "viper"]);
    assert_eq!(sim.walls().len(), 3);
    assert!(sim.armed(), "l'épreuve arme le programme");
    assert_eq!(sim.own_settings(), &settings, "le disque garde les réglages de la personne");

    // Ce qui changerait l'épreuve attend sa fin ; le reste se règle quand on veut, et pour de bon.
    let refused = [GameCommand::SetStage(Stage::Range), GameCommand::Reset, GameCommand::Arm(false)];
    assert!(refused.into_iter().all(|command| sim.apply(command) == Err(Refused::BenchRunning)));
    assert_eq!(sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Oracle }), Err(Refused::BenchRunning));
    sim.apply(GameCommand::SetRecording(true)).unwrap();

    sim.apply(GameCommand::StopBench).unwrap();
    assert!(sim.bench().is_none() && !sim.armed());
    assert_eq!(sim.settings(), &Settings { recording: true, ..settings });
    assert_eq!(sim.targets().len(), Roster::default().agents.len());
    assert_eq!(sim.step(step(2.0)).events, [Event::BenchAborted(Interruption::Stopped)], "rien n'avait été mesuré");
}

/// Viser, une personne le fait aussi bien qu'un bot : c'est la demande qui dit lequel on mesure. Un bot qui n'est pas encore
/// connecté se fait attendre, au lieu de laisser sa place à une souris que personne ne tient.
#[test]
fn a_bench_asked_of_a_bot_waits_for_it() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.set_playing(true);
    let config = AimConfig { acquisitions: 2, tracking_speeds: vec![], ..AimConfig::default() };
    let bench = BenchConfig::Aim(config);
    sim.apply(GameCommand::StartBench { bench: bench.clone(), player: BOT }).unwrap();
    for number in 0..100 {
        let spin = Vec2::new(500.0, 0.0);
        let pressed = Pressed { fire: true, ..Pressed::default() };
        sim.step(Step { mouse: spin, pressed, ..step(f64::from(number)) });
        assert_eq!(sim.bench().unwrap().step, BenchStep::WaitingForBot);
    }
    assert_eq!((sim.view().yaw, sim.stats().shots), (0.0, 0), "la souris n'y peut rien");

    sim.bot_connected(Some("essai"));
    let (mut now, mut outcome) = (100.0, None);
    while outcome.is_none() {
        now += 0.01;
        outcome = finished(&sim.step(step(now)));
    }
    let outcome = outcome.unwrap();
    assert_eq!((outcome.player, outcome.interrupted.as_ref()), (BOT, None));
    assert!(outcome.seconds < 60.0, "l'attente ne compte pas : {} s", outcome.seconds);

    // Tirer sans viser, elle ne le peut pas.
    for bench in
        [BenchConfig::Crossing(CrossingConfig::default()), BenchConfig::Situations(SituationsConfig::default())]
    {
        let refusal = sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Human });
        assert!(matches!(refusal, Err(Refused::Invalid(why)) if why.contains("bot")));
    }
}

/// Le temps que ses modèles se chargent, l'épreuve attend : ses personnages sont en place, cachés, pour que la scène les
/// demande, et rien ne se mesure sur les mannequins qui les remplacent.
#[test]
fn a_bench_waits_for_its_models() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.bot_connected(Some("essai"));
    sim.step(step(0.0));
    let bench = BenchConfig::Situations(SituationsConfig { target: "sova".into(), ..SituationsConfig::default() });
    sim.hold_bench(true);
    sim.apply(GameCommand::StartBench { bench, player: BOT }).unwrap();
    let agents = |sim: &Sim| sim.targets().iter().map(|target| target.agent.clone()).collect::<Vec<_>>();
    for number in 1..50 {
        sim.step(step(f64::from(number)));
        assert_eq!(sim.bench().unwrap().step, BenchStep::Loading);
        assert_eq!(agents(&sim), ["sova", "viper"]);
        assert!(sim.targets().iter().all(|target| !target.shown));
    }
    sim.hold_bench(false);
    assert_eq!(sim.bench().unwrap().step, BenchStep::Settling);
    sim.step(step(50.1));
    assert_eq!(agents(&sim), ["sova", "viper"], "ceux dont les modèles viennent d'arriver");

    // Sans son bot, c'est lui qu'on attend, même si les modèles manquent aussi.
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.hold_bench(true);
    let bench = fixed(CrossingSuccess::Hit, AimHeight::Chest, 3, 10.0);
    sim.apply(GameCommand::StartBench { bench, player: BOT }).unwrap();
    sim.step(step(0.0));
    assert_eq!(sim.bench().unwrap().step, BenchStep::WaitingForBot);
    sim.bot_connected(Some("essai"));
    assert_eq!(sim.bench().unwrap().step, BenchStep::Loading);
}

#[test]
fn what_was_measured_before_an_interruption_is_kept() {
    let start = || {
        let mut sim = Sim::new(Roster::default(), Settings::default());
        sim.bot_connected(Some("essai"));
        let bench = fixed(CrossingSuccess::Hit, AimHeight::Chest, 20, 10.0);
        sim.apply(GameCommand::StartBench { bench, player: BOT }).unwrap();
        let mut now = 0.0;
        while sim.bench().unwrap().done < 3 {
            now += 0.01;
            sim.step(step(now));
        }
        (sim, now)
    };
    let (mut sim, now) = start();
    let snapshot = sim.bench().unwrap();
    assert!((snapshot.progress - 0.15).abs() < 1e-6);
    // Dix-sept passages de 3,12 m à 10 m/s : la balle part au milieu, puis l'Operator met 1,67 s à se réarmer.
    let expected = 17.0 * (3.12 / 10.0 / 2.0 + 1.0 / 0.6);
    assert!((snapshot.remaining_seconds.unwrap() - expected).abs() < 0.1, "{snapshot:?}");
    sim.apply(GameCommand::StopBench).unwrap();
    let outcome = finished(&sim.step(step(now + 0.1))).expect("trois passages ont été mesurés");
    assert_eq!((outcome.interrupted.as_ref(), passes(&outcome).len()), (Some(&Interruption::Stopped), 3));

    // Son bot s'en va, ou le jeu a une raison à lui : elle le dit, qu'elle ait mesuré quelque chose ou non.
    let left = Interruption::BotLeft { name: "essai".into() };
    let (mut sim, now) = start();
    sim.bot_connected(None);
    assert_eq!(finished(&sim.step(step(now + 0.1))).unwrap().interrupted.as_ref(), Some(&left));
    let missing = Interruption::ModelMissing { why: "jett.glb est illisible".into() };
    let mut sim = Sim::new(Roster::default(), Settings::default());
    for (number, why) in [left, missing].into_iter().enumerate() {
        sim.bot_connected(Some("essai"));
        let bench = fixed(CrossingSuccess::Hit, AimHeight::Chest, 20, 10.0);
        sim.apply(GameCommand::StartBench { bench, player: BOT }).unwrap();
        sim.step(step(number as f64));
        if let Interruption::BotLeft { .. } = why {
            sim.bot_connected(None)
        } else {
            sim.stop_bench(why.clone())
        }
        assert_eq!(sim.step(step(number as f64 + 0.5)).events, [Event::BenchAborted(why)]);
        assert!(sim.bench().is_none());
    }
}

#[test]
fn a_bench_that_makes_no_sense_is_refused_with_a_reason() {
    let refusal = |bench: BenchConfig, rules: Rules| {
        let mut sim = Sim::new(Roster::default(), Settings { rules, ..Settings::default() });
        sim.bot_connected(Some("essai"));
        match sim.apply(GameCommand::StartBench { bench, player: BOT }) {
            Err(Refused::Invalid(reason)) => reason,
            other => panic!("{other:?}"),
        }
    };
    let empty = BenchConfig::Crossing(CrossingConfig { distances: Vec::new(), ..CrossingConfig::default() });
    assert!(refusal(empty, Rules::default()).contains("distance"));
    let stopped = fixed(CrossingSuccess::Hit, AimHeight::Chest, 10, 0.0);
    assert!(refusal(stopped, Rules::default()).contains("vitesse"));
    let no_fire = Rules { fire: false, ..Rules::default() };
    assert!(refusal(BenchConfig::Situations(SituationsConfig::default()), no_fire).contains("tirer"));
    let no_look = Rules { look: false, ..Rules::default() };
    assert!(refusal(BenchConfig::Aim(AimConfig::default()), no_look).contains("tourner"));

    // Un couteau n'atteint pas une cible à cinq mètres : l'épreuve ne mesurerait rien.
    let mut roster = Roster::default();
    roster.weapons.insert("melee".into(), Weapon { range: 1.4, ..Weapon::default() });
    let mut sim = Sim::new(roster, Settings::default());
    let bench = BenchConfig::Crossing(CrossingConfig { weapon: "melee".into(), ..CrossingConfig::default() });
    let Err(Refused::Invalid(reason)) = sim.apply(GameCommand::StartBench { bench, player: BOT }) else { panic!() };
    assert!(reason.contains("1,4 m") && reason.contains("arme à feu"), "{reason}");

    // Signaler sans tirer ne demande pas le droit de tirer.
    let mut sim = Sim::new(Roster::default(), Settings { rules: no_fire, ..Settings::default() });
    let bench = limit(CrossingSuccess::Seen, AimHeight::Chest, 5);
    assert_eq!(sim.apply(GameCommand::StartBench { bench, player: BOT }), Ok(()));
}

/// Pendant une traversée, rien ne bouge la vue : ni la souris, ni le programme, ni le recul.
#[test]
fn the_view_is_locked_during_a_crossing() {
    let mut sim = Sim::new(Roster::default(), Settings::default());
    sim.bot_connected(Some("essai"));
    sim.set_playing(true);
    let bench = fixed(CrossingSuccess::Hit, AimHeight::Head, 5, 2.0);
    sim.apply(GameCommand::StartBench { bench, player: BOT }).unwrap();
    sim.step(step(0.0));
    let view = sim.view();
    // La tête du mannequin est à 1,68 m, l'œil à 1,65 : on regarde à peine vers le haut.
    assert!((view.pitch.to_degrees() - 0.17).abs() < 0.1, "{view:?}");
    let commands = [
        TimedCommand { at: 4.2, command: BotCommand::Turn { right: 20.0, up: 5.0 } },
        TimedCommand { at: 4.3, command: BotCommand::Fire },
    ];
    let mouse = Vec2::new(300.0, -40.0);
    let report = sim.step(Step { mouse, commands: &commands, ..step(4.31) });
    assert!(report.events.iter().any(|event| matches!(event, Event::Shot(_))));
    assert_eq!(sim.view(), view);
    assert_eq!((sim.commands().received, sim.commands().refused), (2, 1));
}

// ---------------------------------------------------------------------------------------------- ce qu'on annonce

/// Ce qu'on annonce avant de lancer une épreuve est ce qui se joue ensuite : autant d'essais, à peu près aussi longtemps.
#[test]
fn the_plan_tells_what_will_be_played() {
    let close = |bench: &BenchConfig, outcome: BenchOutcome, margin: f32| {
        let plan = bench.plan().unwrap();
        let played = match &outcome.result {
            BenchResult::Crossing(result) => result.series.iter().map(|series| series.passes.len()).sum(),
            BenchResult::Situations(result) => result.trials.len(),
            BenchResult::Aim(result) => result.acquisitions.len() + result.tracking.len(),
        };
        assert_eq!(plan.trials as usize, played);
        let ratio = outcome.seconds / plan.seconds;
        assert!((ratio - 1.0).abs() < margin, "{plan:?}, et {} s jouées", outcome.seconds);
    };
    // Assez d'images pour voir la cible à toute vitesse : un passage où le bot ne tire pas n'attend pas que l'arme soit réarmée.
    let crossing = BenchConfig::Crossing(CrossingConfig::default());
    close(&crossing, play(1000.0, crossing.clone(), BOT, trigger(0.020)), 0.02);
    let steady = fixed(CrossingSuccess::Hit, AimHeight::Chest, 20, 4.0);
    close(&steady, play(240.0, steady.clone(), BOT, trigger(0.020)), 0.03);
    let situations = BenchConfig::Situations(SituationsConfig::default());
    close(&situations, play(240.0, situations.clone(), BOT, trigger(0.015)), 0.001);
    // L'essai suivant attend que l'Operator soit réarmé.
    let slow = BenchConfig::Situations(SituationsConfig { weapon: "operator".into(), ..SituationsConfig::default() });
    close(&slow, play(240.0, slow.clone(), BOT, trigger(0.015)), 0.1);
    let aim = BenchConfig::Aim(AimConfig::default());
    close(&aim, play(240.0, aim.clone(), BOT, whole_screen(aimer(0.150))), 0.15);
}

/// Les réglages ne disent que le nom de l'arme : qui en connaît la cadence obtient la vraie durée.
#[test]
fn the_plan_depends_on_how_fast_the_weapon_fires() {
    let seconds = |bench: &BenchConfig, rate: f32| bench.plan_at(rate).unwrap().seconds;
    let crossing = BenchConfig::Crossing(CrossingConfig { weapon: "marshal".into(), ..CrossingConfig::default() });
    assert_eq!(crossing.plan().unwrap(), crossing.plan_at(6.75).unwrap(), "une arme inconnue compte pour un Classic");
    assert!(seconds(&crossing, 0.6) > 3.0 * seconds(&crossing, 6.75));
    let marks = limit(CrossingSuccess::Seen, AimHeight::Chest, 24);
    assert_eq!(seconds(&marks, 0.6), seconds(&marks, 6.75), "sans tirer, il n'y a rien à réarmer");
}

/// Le plan refuse ce que le jeu refuserait, avec la même raison, et sans se perdre dans un réglage démesuré.
#[test]
fn what_cannot_be_played_has_no_plan() {
    let crossing = CrossingConfig::default;
    let speeds = |slowest, fastest| CrossingSpeeds::Limit { passes: 24, slowest, fastest };
    let situations = SituationsConfig::default;
    let aim = AimConfig::default;
    let refused = [
        (BenchConfig::Crossing(CrossingConfig { heights: vec![], ..crossing() }), "hauteur"),
        (BenchConfig::Crossing(CrossingConfig { distances: vec![10.0, f32::NAN], ..crossing() }), "1 à 500 mètres"),
        (BenchConfig::Crossing(CrossingConfig { speeds: speeds(20.0, 20.0), ..crossing() }), "rester sous"),
        (BenchConfig::Crossing(CrossingConfig { speeds: speeds(1.0, f32::INFINITY), ..crossing() }), "1000 m/s"),
        (fixed(CrossingSuccess::Hit, AimHeight::Chest, 0, 4.0), "un passage"),
        (BenchConfig::Situations(SituationsConfig { cases: vec![], ..situations() }), "une situation"),
        (BenchConfig::Situations(SituationsConfig { trials: u32::MAX, ..situations() }), "10 000 au plus"),
        (BenchConfig::Aim(AimConfig { acquisitions: 0, tracking_speeds: vec![], ..aim() }), "une apparition"),
        (BenchConfig::Aim(AimConfig { acquisitions: u32::MAX, ..aim() }), "10 000 au plus"),
        (BenchConfig::Aim(AimConfig { distances: vec![1e-6], ..aim() }), "1 à 500 mètres"),
        (BenchConfig::Aim(AimConfig { tracking_speeds: vec![1e9], ..aim() }), "1000 m/s"),
        (BenchConfig::Aim(AimConfig { tracking_seconds: 1e9, ..aim() }), "600 secondes"),
    ];
    for (bench, reason) in refused {
        let Err(Refused::Invalid(message)) = bench.plan() else { panic!("{bench:?} se jouerait") };
        assert!(message.contains(reason), "« {message} » ne parle pas de « {reason} »");
        let mut sim = Sim::new(Roster::default(), Settings::default());
        let launch = GameCommand::StartBench { bench, player: BenchPlayer::Oracle };
        assert_eq!(sim.apply(launch), Err(Refused::Invalid(message)));
    }
    // Sans suivi, sa durée ne compte pas.
    let still = BenchConfig::Aim(AimConfig { tracking_speeds: vec![], tracking_seconds: 0.0, ..aim() });
    assert_eq!(still.plan().unwrap().trials, 24);
}
