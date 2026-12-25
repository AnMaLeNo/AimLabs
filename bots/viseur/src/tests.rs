//! Les épreuves, jouées en temps simulé : ce que voit le détecteur est calculé, le reste est la vraie simulation.

use aimlabs_bridge::{Angles, BotCommand, ImageGeometry, Viewpoint, Zone};
use aimlabs_core::bench::{AimConfig, AimResult, BenchConfig, BenchOutcome, BenchResult};
use aimlabs_core::roster::Roster;
use aimlabs_tracking::rehearsal::{Conditions, rehearse};
use aimlabs_tracking::{Part, Sighting};

use crate::aim::{Aimer, Decision, Tuning};

/// Toute la hauteur d'un écran de 1440 lignes, réduite trois fois, le détecteur sur la même carte que le jeu : une RTX 3080.
const SHARED_CARD: Conditions = Conditions {
    image: ImageGeometry { width: 480, height: 480, focal: 312.77 },
    period: 0.0018,
    latency: 0.0042,
    noise: 0.2,
};

const BODY: Tuning = Tuning { part: Part::Body, fire: true, fastest: 0.0 };
const HEAD: Tuning = Tuning { part: Part::Head, ..BODY };

fn sit(bench: BenchConfig, conditions: Conditions, tuning: Tuning) -> BenchOutcome {
    let mut aimer = Aimer::default();
    rehearse(bench, &Roster::default(), conditions, |seen| {
        let on_it = match tuning.part {
            Part::Head => seen.center == Some(Zone::Head),
            Part::Body => seen.center.is_some(),
        };
        let decision = aimer.look(seen.time, &seen.view, &seen.people, on_it, tuning);
        let point = decision.aim.and_then(|aim| seen.view.locate(aim));
        let aim = point.map(|[x, y]| BotCommand::AimAt { frame: seen.frame, x, y });
        aim.into_iter().chain(decision.fire.then_some(BotCommand::Fire)).collect()
    })
}

/// Douze cibles qui apparaissent, puis un suivi de quatre secondes à 2 et 5 m/s.
fn aim(conditions: Conditions, tuning: Tuning) -> AimResult {
    let config = AimConfig { acquisitions: 12, tracking_seconds: 4.0, ..AimConfig::default() };
    match sit(BenchConfig::Aim(config), conditions, tuning).result {
        BenchResult::Aim(result) => result,
        other => panic!("{other:?}"),
    }
}

#[test]
fn whoever_appears_is_hit_at_once_and_followed_through_his_turns() {
    for tuning in [BODY, HEAD] {
        let result = aim(SHARED_CARD, tuning);
        assert!(result.acquisitions.iter().all(|target| target.hit_ms < Some(20.0)), "{:?}", result.acquisitions);
        assert!(result.tracking.iter().all(|target| target.on_target > 0.98), "{:?}", result.tracking);
    }
}

#[test]
fn a_late_program_aims_ahead() {
    // Vingt millisecondes de retard : à 5 m/s, la cible a parcouru dix centimètres, plus que la moitié d'une tête.
    let result = aim(Conditions { latency: 0.020, ..SHARED_CARD }, HEAD);
    assert!(result.tracking.iter().all(|target| target.mean_error < 0.12 && target.on_target > 0.85), "{result:?}");
    // Un réseau sur le processeur : quinze images par seconde, soixante-dix millisecondes chacune.
    let result = aim(Conditions { period: 1.0 / 15.0, latency: 0.070, ..SHARED_CARD }, BODY);
    assert!(result.tracking.iter().all(|target| target.on_target > 0.6), "{result:?}");
}

#[test]
fn it_does_not_fire_without_permission() {
    let result = aim(SHARED_CARD, Tuning { fire: false, ..BODY });
    assert!(result.acquisitions.iter().all(|target| target.shots == 0 && target.reach_ms.is_some()), "{result:?}");
}

/// Un jeu réduit à une vue qui obéit avec un retard, et à des gens qui ne bougent pas, à tant de degrés vers la droite.
fn play(tuning: Tuning, images: u32, people: impl Fn(u32) -> Vec<f32>) -> Vec<(Angles, Decision)> {
    play_again(&mut Aimer::default(), 0.002, tuning, images, people)
}

/// La même chose, à une autre cadence, pour un programme qui a déjà joué.
fn play_again(
    aimer: &mut Aimer,
    period: f64,
    tuning: Tuning,
    images: u32,
    people: impl Fn(u32) -> Vec<f32>,
) -> Vec<(Angles, Decision)> {
    let mut view = Viewpoint { image: SHARED_CARD.image, aim: Angles { yaw: 0.0, pitch: 0.0 } };
    let mut seen = Vec::new();
    for image in 0..images {
        let sightings: Vec<Sighting> = people(image).into_iter().filter_map(|right| someone(&view, right)).collect();
        let decision = aimer.look(f64::from(image) * period, &view, &sightings, true, tuning);
        seen.push((view.aim, decision));
        // Deux images de retard.
        if let Some(aim) = seen.len().checked_sub(2).and_then(|index| seen[index].1.aim) {
            view.aim = aim;
        }
    }
    seen
}

fn someone(view: &Viewpoint, right: f32) -> Option<Sighting> {
    let [x, y] = view.locate(Angles { yaw: -right, pitch: 0.0 })?;
    Some(Sighting { body: [x - 15.0, y - 6.0, 30.0, 68.0], head: Some([x, y, 3.0, 4.5]), confidence: 0.9 })
}

#[test]
fn it_never_turns_faster_than_asked() {
    let seen = play(Tuning { fastest: 200.0, ..HEAD }, 80, |_| vec![20.0]);
    for pair in seen.windows(2) {
        let [right, up] = pair[0].0.turn_to(pair[1].0);
        assert!(right.hypot(up) < 0.401, "{right}° en 2 ms");
    }
    let [right, up] = seen[79].0.turn_to(Angles { yaw: -20.0, pitch: 0.0 });
    assert!(right.hypot(up) < 0.05, "il devrait y être : encore {right}°");
}

#[test]
fn it_goes_to_the_nearest_and_does_not_change_its_mind() {
    let people = |image: u32| if image < 20 { vec![-12.0, 9.0] } else { vec![-12.0, 9.0, 9.0 - 2.0] };
    let seen = play(HEAD, 40, people);
    for (aim, _) in &seen[4..] {
        assert!(aim.turn_to(Angles { yaw: -9.0, pitch: 0.0 })[0].abs() < 0.05, "{aim:?}");
    }
}

#[test]
fn a_slow_network_is_enough_for_someone_who_stands_there() {
    for images_per_second in [30.0, 15.0, 5.0] {
        let seen = play_again(&mut Aimer::default(), 1.0 / images_per_second, HEAD, 20, |_| vec![10.0]);
        let aims = seen.iter().filter(|(_, decision)| decision.aim.is_some()).count();
        assert_eq!(aims, 19, "à {images_per_second} images par seconde : toutes sauf la première");
    }
}

#[test]
fn a_game_that_starts_again_is_a_new_game() {
    let mut aimer = Aimer::default();
    for _ in 0..2 {
        let seen = play_again(&mut aimer, 0.002, HEAD, 1000, |_| vec![10.0]);
        assert!(seen[1].1.aim.is_some(), "dès la deuxième image");
    }
}

#[test]
fn whoever_is_seen_only_once_does_not_turn_the_view() {
    // Le temps d'une image, le détecteur prend la main du joueur pour quelqu'un.
    let seen = play(HEAD, 30, |image| if image == 10 { vec![25.0] } else { Vec::new() });
    assert!(seen.iter().all(|(_, decision)| decision.aim.is_none()), "{seen:?}");
}

#[test]
#[ignore = "mesure longue : ce que vaut un changement, sans carte graphique"]
fn measure() {
    for (name, tuning) in [("corps", BODY), ("tête", HEAD)] {
        let outcome = sit(BenchConfig::Aim(AimConfig::default()), SHARED_CARD, tuning);
        println!("visée, {name} : {:.1} %", 100.0 * outcome.headline.value);
        let BenchResult::Aim(result) = outcome.result else { panic!() };
        let mut hits: Vec<f32> = result.acquisitions.iter().map(|target| target.hit_ms.unwrap_or(f32::MAX)).collect();
        hits.sort_by(f32::total_cmp);
        println!("  touchée en {:.1} ms, au pire {:.1}", hits[hits.len() / 2], hits[hits.len() - 1]);
        for track in &result.tracking {
            let share = 100.0 * track.on_target;
            println!("  à {} m/s : dessus {share:.1} % du temps, écart moyen {:.3}°", track.speed, track.mean_error);
        }
    }
}
