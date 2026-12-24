//! Les épreuves reproductibles : traversée, situations de partie, visée.
//!
//! Une épreuve ne fait que décrire des essais (`crossing`, `situations`, `aim`) ; `runner` les joue.

mod aim;
mod config;
mod crossing;
mod limit;
mod results;
mod runner;
mod situations;
mod trial;

pub use config::*;
pub use results::*;
pub(crate) use runner::Running;

use crate::chance::Chance;
use crate::pilot::{Hand, Order, Pilot};
use crate::roster::Roster;
use runner::Script;

/// L'autre personne d'une situation : la première qui n'est pas la cible.
const BYSTANDERS: [&str; 2] = ["sova", "viper"];

impl Running {
    /// Prépare une épreuve ; elle commence quand [`Running::attend`] dit que celui qui la passe est là.
    pub(crate) fn prepare(bench: BenchConfig, player: BenchPlayer, roster: &Roster, now: f64) -> Self {
        let target = |slug: &str| (slug.to_owned(), roster.shape(slug));
        let script = match &bench {
            BenchConfig::Crossing(config) => Script {
                program: Box::new(crossing::Crossing::new(
                    config.clone(),
                    roster.shape(&config.target),
                    roster.weapon(&config.weapon),
                )),
                cast: vec![target(&config.target)],
                pilot: Pilot::new(Hand::PERSON, Chance::new(0)),
                unarmed: config.success == CrossingSuccess::Seen,
            },
            BenchConfig::Situations(config) => {
                let bystander = if config.target == BYSTANDERS[0] { BYSTANDERS[1] } else { BYSTANDERS[0] };
                Script {
                    program: Box::new(situations::Situations::new(config, &roster.shape(&config.target))),
                    cast: vec![target(&config.target), target(bystander)],
                    pilot: Pilot::new(Hand::PERSON, Chance::new(u64::from(config.seed) + 1)),
                    unarmed: false,
                }
            }
            BenchConfig::Aim(config) => Script {
                program: Box::new(aim::Aim::new(config, (player == BenchPlayer::Oracle).then_some(Order::Flick))),
                cast: vec![target(&config.target)],
                pilot: Pilot::new(Hand::FAST, Chance::new(u64::from(config.seed) + 1)),
                unarmed: false,
            },
        };
        Self::new(bench, player, script, now)
    }
}
