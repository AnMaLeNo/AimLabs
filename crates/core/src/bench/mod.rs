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
pub(crate) use runner::{Awaited, Running};

use std::sync::Arc;

use crate::chance::Chance;
use crate::pilot::{Hand, Order, Pilot};
use crate::roster::{Roster, Weapon};
use crate::shape::Shape;
use crate::sim::Refused;
use runner::{Program, SETTLING, Script};

/// L'autre personne d'une situation : la première qui n'est pas la cible.
const BYSTANDERS: [&str; 2] = ["sova", "viper"];

impl BenchConfig {
    /// Le nombre d'essais et la durée, sans rien jouer. Refuse ce que [`BenchConfig::check`] refuse.
    ///
    /// Un essai attend que l'arme soit réarmée, et les réglages ne disent que son nom. Ici on ne connaît que le Classic, le
    /// Vandal et l'Operator, et toute autre compte pour un Classic : qui a le catalogue donne la vraie cadence à
    /// [`BenchConfig::plan_at`].
    pub fn plan(&self) -> Result<BenchPlan, Refused> {
        self.plan_at(Roster::default().weapon(self.weapon()).shots_per_second)
    }

    /// Le même plan, avec une arme qui tire tant de balles par seconde.
    pub fn plan_at(&self, shots_per_second: f32) -> Result<BenchPlan, Refused> {
        self.check()?;
        let rearming = self.rearming(Weapon { shots_per_second, ..Weapon::default() });
        let seconds = SETTLING + self.program(&Shape::stand_in(), None).remaining(rearming);
        Ok(BenchPlan { trials: self.trials(), seconds: seconds as f32 })
    }

    /// On ne juge que la vue.
    fn unarmed(&self) -> bool {
        matches!(self, Self::Crossing(config) if config.success == CrossingSuccess::Seen)
    }

    /// Secondes que met cette arme à se réarmer, si on s'en sert.
    fn rearming(&self, weapon: Weapon) -> f64 {
        if self.unarmed() { 0.0 } else { weapon.rearming() }
    }

    /// Ses essais, prêts à être joués. `gesture` : celui du jeu quand il passe l'épreuve lui-même.
    fn program(&self, shape: &Arc<Shape>, gesture: Option<Order>) -> Box<dyn Program> {
        match self {
            Self::Crossing(config) => Box::new(crossing::Crossing::new(config.clone(), shape.clone())),
            Self::Situations(config) => Box::new(situations::Situations::new(config, shape)),
            Self::Aim(config) => Box::new(aim::Aim::new(config, gesture)),
        }
    }
}

impl Running {
    /// Prépare une épreuve ; elle commence quand [`Running::attend`] dit que celui qui la passe est là.
    pub(crate) fn prepare(bench: BenchConfig, player: BenchPlayer, roster: &Roster) -> Self {
        let shape = roster.shape(bench.target());
        let mut cast = vec![(bench.target().to_owned(), shape.clone())];
        let (hand, seed) = match &bench {
            BenchConfig::Crossing(_) => (Hand::PERSON, 0),
            BenchConfig::Situations(config) => {
                let bystander = if config.target == BYSTANDERS[0] { BYSTANDERS[1] } else { BYSTANDERS[0] };
                cast.push((bystander.to_owned(), roster.shape(bystander)));
                (Hand::PERSON, u64::from(config.seed) + 1)
            }
            BenchConfig::Aim(config) => (Hand::FAST, u64::from(config.seed) + 1),
        };
        let script = Script {
            program: bench.program(&shape, (player == BenchPlayer::Oracle).then_some(Order::Flick)),
            cast,
            pilot: Pilot::new(hand, Chance::new(seed)),
            unarmed: bench.unarmed(),
            rearming: bench.rearming(roster.weapon(bench.weapon())),
        };
        Self::new(bench, player, script)
    }
}
