//! Une épreuve en train d'être passée : ce qu'il faut en retenir pour que son résultat dise dans quelles conditions il a
//! été obtenu.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use aimlabs_bridge::BotStatus;
use aimlabs_core::bench::{BenchConfig, BenchOutcome, BenchPlayer, Interruption};
use aimlabs_core::control::StoppedBench;
use aimlabs_core::run::{Latency, Run, RunConditions, RunPlayer};

use crate::GameError;

#[derive(Debug, Clone)]
pub struct Sitting {
    pub bench: BenchConfig,
    pub player: BenchPlayer,
    /// Elle a été lancée pendant que l'interface était ouverte : on y reviendra.
    pub from_interface: bool,
    pub models: Models,
    /// Secondes depuis 1970.
    started_at: u64,
    /// Le bot qui la passe, tel qu'on l'a vu en dernier : il peut partir avant la fin.
    bot: Option<BotStatus>,
    latencies: Vec<Latency>,
    frames: u64,
    seconds: f64,
}

/// Où en sont les modèles qu'elle montre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Models {
    /// Aucune image ne les a encore demandés : la scène parlerait de l'image d'avant.
    Unasked,
    Awaited,
    Ready,
}

/// Comment finit une épreuve.
#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    /// Elle a mesuré quelque chose, jusqu'au bout ou non.
    Measured(Box<Run>),
    /// Elle s'est arrêtée avant.
    Nothing(Interruption),
    /// Le bot n'a pas les réglages qu'on voulait lui imposer.
    Refused(String),
}

impl Ending {
    /// Ce qu'en apprend celui qui l'a demandée au lancement.
    pub fn into_result(self) -> Result<Option<Run>, GameError> {
        match self {
            Self::Measured(run) => Ok(Some(*run)),
            Self::Nothing(Interruption::Stopped) => Ok(None),
            Self::Nothing(why @ Interruption::ModelMissing { .. }) => Err(GameError::Trial(why.to_string())),
            Self::Nothing(why) => Err(GameError::Unmeasured(why)),
            Self::Refused(why) => Err(GameError::Trial(why)),
        }
    }

    /// Ce que rend le jeu en se fermant : ce qui l'a fait se fermer, ou sinon `last`, l'épreuve que sa fermeture a arrêtée.
    pub fn at_closing(ending: Result<Option<Run>, GameError>, last: Option<Self>) -> Result<Option<Run>, GameError> {
        match (ending, last) {
            (Ok(None), Some(last)) => last.into_result(),
            (ending, _) => ending,
        }
    }
}

impl Sitting {
    pub fn begin(bench: BenchConfig, player: BenchPlayer, from_interface: bool) -> Self {
        Self {
            bench,
            player,
            from_interface,
            models: Models::Unasked,
            started_at: since_1970(),
            bot: None,
            latencies: Vec::new(),
            frames: 0,
            seconds: 0.0,
        }
    }

    /// Une image de plus, `seconds` après la précédente, pendant que l'épreuve se joue.
    pub fn frame(&mut self, seconds: f64) {
        self.frames += 1;
        self.seconds += seconds;
    }

    /// Relevé de temps en temps. Les latences du pont portent sur ses dernières secondes : on les garde toutes.
    pub fn note(&mut self, bot: Option<BotStatus>) {
        if let Some(bot) = bot {
            self.latencies.extend(bot.latency);
            self.bot = Some(bot);
        }
    }

    /// Ce que l'interface en dira si elle s'est arrêtée avant la fin. `run` : le résultat partiel qui en est gardé.
    pub fn stopped(&self, why: Interruption, run: Option<String>) -> StoppedBench {
        StoppedBench { at: since_1970(), bench: self.bench.clone(), player: self.player, why, run }
    }

    /// Le résultat, sans nom : c'est le labo qui le donne.
    pub fn conclude(&self, outcome: BenchOutcome, conditions: RunConditions) -> Run {
        let fps = if self.seconds > 0.0 { (self.frames as f64 / self.seconds) as f32 } else { conditions.fps };
        let mut conditions = RunConditions { fps, ..conditions };
        let player = match (outcome.player, &self.bot) {
            (BenchPlayer::Human, _) => RunPlayer::Human,
            (BenchPlayer::Oracle, _) => RunPlayer::Oracle,
            (BenchPlayer::Bot, None) => RunPlayer::Bot {
                name: String::new(),
                version: String::new(),
                params: Vec::new(),
                values: BTreeMap::new(),
                remote: false,
            },
            (BenchPlayer::Bot, Some(bot)) => {
                conditions.region = bot.view.map(|view| view.region);
                conditions.image = bot.view.map(|view| [view.image.width, view.image.height]);
                conditions.latency = median(&self.latencies);
                RunPlayer::Bot {
                    name: bot.name.clone(),
                    version: bot.version.clone(),
                    params: bot.params.clone(),
                    values: bot.values.clone(),
                    remote: bot.remote,
                }
            }
        };
        Run {
            id: String::new(),
            started_at: self.started_at,
            seconds: outcome.seconds,
            player,
            conditions,
            bench: outcome.bench,
            result: outcome.result,
            headline: outcome.headline,
            interrupted: outcome.interrupted,
        }
    }
}

fn since_1970() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// La médiane de chaque étape : une seconde où la machine faisait autre chose ne change pas le portrait.
fn median(latencies: &[Latency]) -> Option<Latency> {
    let middle = |of: fn(&Latency) -> f32| {
        let mut values: Vec<f32> = latencies.iter().map(of).collect();
        let middle = values.len() / 2;
        *values.select_nth_unstable_by(middle, f32::total_cmp).1
    };
    (!latencies.is_empty()).then(|| Latency {
        capture: middle(|latency| latency.capture),
        think: middle(|latency| latency.think),
        transport: middle(|latency| latency.transport),
        total: middle(|latency| latency.total),
        total_p90: middle(|latency| latency.total_p90),
    })
}

#[cfg(test)]
mod tests {
    use aimlabs_bridge::{ImageGeometry, View};
    use aimlabs_core::bench::{BenchResult, CrossingConfig, CrossingResult, Headline, HeadlineUnit};
    use aimlabs_core::params::{ParamKind, ParamSpec, ParamValue};
    use aimlabs_core::settings::Rules;

    use super::*;

    fn sitting(player: BenchPlayer) -> Sitting {
        Sitting::begin(BenchConfig::Crossing(CrossingConfig::default()), player, false)
    }

    fn outcome(player: BenchPlayer) -> BenchOutcome {
        BenchOutcome {
            bench: BenchConfig::Crossing(CrossingConfig::default()),
            player,
            seconds: 42.0,
            result: BenchResult::Crossing(CrossingResult::default()),
            headline: Headline { value: 12.5, unit: HeadlineUnit::MetresPerSecond },
            interrupted: None,
        }
    }

    fn conditions() -> RunConditions {
        RunConditions {
            game_version: "0.1.0".into(),
            rules: Rules::default(),
            view: [2560, 1440],
            gpu: "Une carte".into(),
            fps: 60.0,
            region: None,
            image: None,
            latency: None,
        }
    }

    fn bot(total: f32) -> BotStatus {
        BotStatus {
            name: "Tireur".into(),
            version: "2".into(),
            host: "ici".into(),
            remote: true,
            params: vec![ParamSpec {
                id: "fire".into(),
                label: "Tirer".into(),
                help: String::new(),
                kind: ParamKind::Toggle,
                default: ParamValue::Toggle(false),
                key: None,
            }],
            values: BTreeMap::from([("fire".to_owned(), ParamValue::Toggle(true))]),
            view: Some(View {
                origin: [1088, 528],
                region: [384, 384],
                image: ImageGeometry { width: 96, height: 96, focal: 235.0 },
            }),
            max_rate: None,
            frames_per_second: 400.0,
            latency: Some(Latency { total, ..Latency::default() }),
            commands: 0,
        }
    }

    #[test]
    fn a_result_says_who_passed_it_and_how_fast_the_game_ran() {
        let mut sitting = sitting(BenchPlayer::Bot);
        for total in [4.0, 90.0, 5.0] {
            sitting.note(Some(bot(total)));
        }
        // Il est parti avant la fin : on sait encore qui c'était.
        sitting.note(None);
        for _ in 0..500 {
            sitting.frame(0.002);
        }
        let run = sitting.conclude(outcome(BenchPlayer::Bot), conditions());
        let RunPlayer::Bot { name, version, params, values, remote } = run.player else { panic!("{:?}", run.player) };
        assert_eq!((name.as_str(), version.as_str(), remote), ("Tireur", "2", true));
        assert_eq!((params[0].label.as_str(), &values["fire"]), ("Tirer", &ParamValue::Toggle(true)));
        assert_eq!((run.conditions.region, run.conditions.image), (Some([384, 384]), Some([96, 96])));
        assert!((run.conditions.fps - 500.0).abs() < 0.1);
        assert_eq!(run.conditions.latency.unwrap().total, 5.0);
        assert_eq!((run.seconds, run.headline.value), (42.0, 12.5));
        assert!(run.started_at > 1_700_000_000);
    }

    #[test]
    fn the_latency_of_a_bot_that_watches_is_not_that_of_a_person() {
        for (player, expected) in [(BenchPlayer::Human, RunPlayer::Human), (BenchPlayer::Oracle, RunPlayer::Oracle)] {
            let mut sitting = sitting(player);
            sitting.note(Some(bot(4.0)));
            let run = sitting.conclude(outcome(player), conditions());
            assert_eq!((run.player, run.conditions), (expected, conditions()));
        }
    }
}
