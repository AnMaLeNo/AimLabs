//! Les résultats, au terminal.

use aimlabs_core::bench::{
    AimHeight, BenchConfig, BenchResult, Case, CrossingSeries, CrossingSpeeds, Headline, HeadlineUnit,
};
use aimlabs_core::run::{PlayerSummary, Run, RunSummary};
use anyhow::Context;
use clap::Args;

use crate::home::Home;
use crate::lab;

#[derive(Args)]
pub struct RunsArgs {
    /// Le résultat à montrer [par défaut : la liste]
    id: Option<String>,
    /// En JSON, tel qu'il est gardé
    #[arg(long)]
    json: bool,
}

pub fn run(home: &Home, args: &RunsArgs) -> anyhow::Result<()> {
    let lab = lab::open(home, &aimlabs_assets::Catalog::open(home.assets())?, 0)?;
    match &args.id {
        Some(id) => {
            let run = lab.run(id).with_context(|| format!("aucun résultat ne s'appelle {id}"))?;
            if args.json { println!("{}", serde_json::to_string_pretty(&run)?) } else { print(&run) }
        }
        None if args.json => println!("{}", serde_json::to_string_pretty(&lab.runs())?),
        None => {
            let runs = lab.runs();
            if runs.is_empty() {
                println!("Aucun résultat pour l'instant.");
            }
            for run in runs {
                let RunSummary { id, player, bench, headline, interrupted, .. } = &run;
                let partial = if *interrupted { "  (interrompue)" } else { "" };
                println!("{id}  {:<11} {:<14} {}{partial}", bench_name(bench), player_name(player), figure(headline));
            }
        }
    }
    Ok(())
}

/// Ce qu'on veut lire à la fin d'une épreuve : le chiffre, puis de quoi le comprendre.
pub fn print(run: &Run) {
    let partial = if run.interrupted { ", interrompue" } else { "" };
    println!("{} : {}{partial}", bench_name(&run.bench), figure(&run.headline));
    println!("  {}, {:.0} s, résultat {}", player_name(&PlayerSummary::from(&run.player)), run.seconds, run.id);
    let conditions = &run.conditions;
    let [width, height] = conditions.view;
    println!("  {width}×{height} à {:.0} images/s, {}", conditions.fps, conditions.gpu);
    if let Some(latency) = conditions.latency {
        println!(
            "  latence {:.2} ms (capture {:.2}, transport {:.2}, réflexion {:.2}), neuf fois sur dix sous {:.2}",
            latency.total, latency.capture, latency.transport, latency.think, latency.total_p90
        );
    }
    if conditions.rules.truth {
        println!("  le jeu disait au programme où sont les cibles : ne se compare pas aux autres résultats");
    }
    match &run.result {
        BenchResult::Crossing(result) => result.series.iter().for_each(print_series),
        BenchResult::Situations(result) => {
            let mut cases: Vec<_> = result.trials.iter().map(|trial| trial.case).collect();
            cases.dedup();
            for case in cases {
                let trials: Vec<_> = result.trials.iter().filter(|trial| trial.case == case).collect();
                let succeeded = trials.iter().filter(|trial| trial.success).count();
                let delay = median(trials.iter().filter_map(|trial| trial.on_to_hit_ms));
                let delay = delay.map_or(String::new(), |ms| format!(", {ms:.1} ms après que le réticule est dessus"));
                println!("  {} : {succeeded} sur {}{delay}", case_name(case), trials.len());
            }
        }
        BenchResult::Aim(result) => {
            let hit = result.acquisitions.iter().filter(|acquisition| acquisition.hit.is_some()).count();
            let reach = median(result.acquisitions.iter().filter_map(|acquisition| acquisition.reach_ms));
            let reach = reach.map_or(String::new(), |ms| format!(", rejointes en {ms:.0} ms"));
            println!("  apparitions touchées : {hit} sur {}{reach}", result.acquisitions.len());
            for tracking in &result.tracking {
                println!(
                    "  suivi à {} m/s et {} m : sur la cible {:.0} % du temps",
                    tracking.speed,
                    tracking.distance,
                    100.0 * tracking.on_target
                );
            }
        }
    }
}

fn print_series(series: &CrossingSeries) {
    let CrossingSeries { height, distance, limit, passes, .. } = series;
    let succeeded = passes.iter().filter(|pass| pass.success).count();
    let limit = limit.map_or(String::new(), |limit| {
        format!("limite {:.1} m/s (entre {:.1} et {:.1}), ", limit.value, limit.low, limit.high)
    });
    println!("  {distance} m, {} : {limit}{succeeded} réussis sur {}", height_name(*height), passes.len());
}

fn figure(headline: &Headline) -> String {
    match headline.unit {
        HeadlineUnit::MetresPerSecond => format!("{:.1} m/s", headline.value),
        HeadlineUnit::Share => format!("{:.0} %", 100.0 * headline.value),
    }
}

fn bench_name(bench: &BenchConfig) -> &'static str {
    match bench {
        BenchConfig::Crossing(config) => match config.speeds {
            CrossingSpeeds::Limit { .. } => "Traversée",
            CrossingSpeeds::Fixed { .. } => "Traversée à vitesse fixe",
        },
        BenchConfig::Situations(_) => "Situations",
        BenchConfig::Aim(_) => "Visée",
    }
}

fn player_name(player: &PlayerSummary) -> &str {
    match player {
        PlayerSummary::Human => "à la souris",
        PlayerSummary::Bot { name, .. } => name,
        PlayerSummary::Oracle => "le plafond",
    }
}

fn height_name(height: AimHeight) -> &'static str {
    match height {
        AimHeight::Head => "tête",
        AimHeight::Chest => "poitrine",
        AimHeight::Pelvis => "bassin",
        AimHeight::Knees => "genoux",
        AimHeight::Feet => "pieds",
    }
}

/// Les noms de l'interface (`CASE_TEXTS`, dans `web/src/domain/bench.ts`).
fn case_name(case: Case) -> &'static str {
    match case {
        Case::FlickSide => "Apparition de côté",
        Case::PeekHeld => "Sortie de mur attendue",
        Case::CrossHeld => "Passage gardé",
        Case::PeekOtherFar => "Sortie de mur, quelqu'un au loin",
        Case::PeekOtherNear => "Sortie de mur, quelqu'un à côté",
        Case::Sweep => "Balayage régulier",
        Case::SweepRamp => "Balayage qui change d'allure",
        Case::FlickThrough => "Coup de souris qui traverse",
        Case::PeekFar => "Sortie de mur à 30 m",
        Case::FlickFar => "Apparition de côté à 30 m",
    }
}

fn median(values: impl Iterator<Item = f32>) -> Option<f32> {
    let mut values: Vec<_> = values.collect();
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}
