//! Les résultats, au terminal.

use aimlabs_core::bench::{
    AimHeight, BenchConfig, BenchResult, Case, CrossingConfig, CrossingSeries, CrossingSpeeds, Headline, HeadlineUnit,
};
use aimlabs_core::run::{PlayerSummary, Run, RunPlayer, RunSummary};
use anyhow::Context;
use clap::Args;

use crate::home::Home;
use crate::lab;

#[derive(Args)]
pub struct RunsArgs {
    /// Le résultat à montrer [par défaut : la liste]
    #[arg(value_name = "RÉSULTAT")]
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
                let partial = interrupted.as_ref().map_or(String::new(), |why| format!("  (interrompue : {why})"));
                println!("{id}  {:<11} {:<14} {}{partial}", bench_name(bench), player_name(player), figure(headline));
            }
        }
    }
    Ok(())
}

/// Ce qu'on veut lire à la fin d'une épreuve : le chiffre, puis de quoi le comprendre.
pub fn print(run: &Run) {
    let partial = run.interrupted.as_ref().map_or(String::new(), |why| format!(", interrompue : {why}"));
    println!("{} : {}{partial}", bench_name(&run.bench), figure(&run.headline));
    println!("  {}, {:.0} s, résultat {}", player_name(&PlayerSummary::from(&run.player)), run.seconds, run.id);
    if let RunPlayer::Bot { values, .. } = &run.player
        && !values.is_empty()
    {
        let values: Vec<String> = values.iter().map(|(id, value)| format!("{id}={value}")).collect();
        println!("  réglages {}", values.join(" "));
    }
    let conditions = &run.conditions;
    let [width, height] = conditions.view;
    println!("  {width}×{height} à {:.0} images/s, {}", conditions.fps, conditions.gpu);
    if let Some(latency) = conditions.latency {
        let [total, capture, transport, think, most] =
            [latency.total, latency.capture, latency.transport, latency.think, latency.total_p90]
                .map(|ms| decimal(ms, 2));
        println!(
            "  latence {total} ms (capture {capture}, transport {transport}, réflexion {think}), neuf fois sur dix sous {most}"
        );
    }
    if conditions.rules.truth {
        println!("  le jeu disait au bot où sont les cibles : ne se compare pas aux autres résultats");
    }
    match &run.result {
        BenchResult::Crossing(result) => {
            let fastest = match &run.bench {
                BenchConfig::Crossing(CrossingConfig { speeds: CrossingSpeeds::Limit { fastest, .. }, .. }) => *fastest,
                _ => f32::INFINITY,
            };
            result.series.iter().for_each(|series| print_series(series, fastest));
        }
        BenchResult::Situations(result) => {
            let mut cases: Vec<_> = result.trials.iter().map(|trial| trial.case).collect();
            cases.dedup();
            for case in cases {
                let trials: Vec<_> = result.trials.iter().filter(|trial| trial.case == case).collect();
                let succeeded = trials.iter().filter(|trial| trial.success).count();
                let delay = median(trials.iter().filter_map(|trial| trial.on_to_hit_ms));
                let delay = delay
                    .map_or(String::new(), |ms| format!(", {} ms après que le réticule est dessus", decimal(ms, 1)));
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
                    decimal(tracking.speed, 0),
                    decimal(tracking.distance, 0),
                    100.0 * tracking.on_target
                );
            }
        }
    }
}

/// `fastest` : la plus grande vitesse essayée. Une limite qui l'atteint peut être au-delà.
fn print_series(series: &CrossingSeries, fastest: f32) {
    let CrossingSeries { height, distance, limit, passes, .. } = series;
    let succeeded = passes.iter().filter(|pass| pass.success).count();
    let limit = match limit {
        Some(limit) if limit.value >= fastest => format!("limite {} m/s ou plus, ", decimal(fastest, 1)),
        Some(limit) => {
            let [value, low, high] = [limit.value, limit.low, limit.high].map(|speed| decimal(speed, 1));
            format!("limite {value} m/s (entre {low} et {high}), ")
        }
        None => String::new(),
    };
    let plural = if succeeded > 1 { "s" } else { "" };
    let distance = decimal(*distance, 0);
    println!("  {distance} m, {} : {limit}{succeeded} réussi{plural} sur {}", height_name(*height), passes.len());
}

fn figure(headline: &Headline) -> String {
    match headline.unit {
        HeadlineUnit::MetresPerSecond => format!("{} m/s", decimal(headline.value as f32, 1)),
        HeadlineUnit::Share => format!("{:.0} %", 100.0 * headline.value),
    }
}

/// Un nombre écrit à la française. Ce qui n'est pas entier garde au moins une décimale.
fn decimal(value: f32, digits: usize) -> String {
    let digits = if value.fract() == 0.0 { digits } else { digits.max(1) };
    format!("{value:.digits$}").replace('.', ",")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_the_french_way() {
        assert_eq!(decimal(108.84, 1), "108,8");
        assert_eq!(decimal(5.0, 0), "5");
        assert_eq!(decimal(7.5, 0), "7,5");
    }
}
