use aimlabs_bridge::{BotCommand, ImageGeometry};
use aimlabs_core::bench::{
    AimHeight, BenchConfig, BenchOutcome, BenchResult, CrossingConfig, CrossingSpeeds, SituationsConfig,
};
use aimlabs_core::hit::Zone;
use aimlabs_core::roster::Roster;
use aimlabs_tracking::Part;
use aimlabs_tracking::rehearsal::{Conditions, rehearse};

use crate::trigger::{Decision, Look, Trigger, Tuning};

/// Un carré de cet écran, à travers le pont, avec le détecteur sur la même carte que le jeu : mesuré sur une RTX 3080.
const SHARED_CARD: Conditions = Conditions {
    image: ImageGeometry { width: 384, height: 384, focal: 938.3 },
    period: 0.0017,
    latency: 0.0038,
    noise: 0.4,
};

const BODY: Tuning = Tuning { part: Part::Body, anticipate: true, confidence: 0.5, single: true };

fn sit(bench: BenchConfig, conditions: Conditions, tuning: Tuning) -> BenchOutcome {
    let mut trigger = Trigger::new();
    rehearse(bench, &Roster::default(), conditions, |seen| {
        let on_it = match tuning.part {
            Part::Head => seen.center == Some(Zone::Head),
            Part::Body => seen.center.is_some(),
        };
        let look = Look {
            time: seen.time,
            view: seen.view,
            people: &seen.people,
            center: f32::from(on_it),
            latency: conditions.latency - 0.001,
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

#[test]
#[ignore = "mesure longue : ce que vaut un changement, sans carte graphique"]
fn measure() {
    for (name, part, height) in [("corps", Part::Body, AimHeight::Chest), ("tête", Part::Head, AimHeight::Head)] {
        let config = CrossingConfig {
            heights: vec![height],
            speeds: CrossingSpeeds::Limit { passes: 24, slowest: 0.5, fastest: 400.0 },
            ..CrossingConfig::default()
        };
        let outcome = sit(BenchConfig::Crossing(config), SHARED_CARD, Tuning { part, ..BODY });
        let BenchResult::Crossing(result) = &outcome.result else { panic!() };
        print!("traversée, {name} : {:.0} m/s |", outcome.headline.value);
        for series in &result.series {
            print!(" {:.0} m : {:.0} m/s", series.distance, series.limit.unwrap().value);
        }
        println!();
    }
    let outcome = sit(BenchConfig::Situations(SituationsConfig::default()), SHARED_CARD, BODY);
    let BenchResult::Situations(result) = &outcome.result else { panic!() };
    println!("situations, corps : {:.0} %", 100.0 * outcome.headline.value);
    for trial in result.trials.iter().filter(|trial| !trial.success) {
        println!("  raté : {trial:?}");
    }
}
