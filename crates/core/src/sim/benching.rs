//! Le début et la fin d'une épreuve : elle impose ses conditions, et rend celles d'avant.

use super::{Event, Refused, Sim};
use crate::bench::{BenchConfig, BenchPlayer, CrossingSuccess, Running};
use crate::control::Stats;
use crate::player::Stance;
use crate::settings::Stage;

impl Sim {
    pub(super) fn start_bench(&mut self, bench: BenchConfig, oracle: bool) -> Result<(), Refused> {
        bench.check().map_err(Refused::Invalid)?;
        // Tirer sans viser est l'affaire d'un programme : on l'attend. Viser, une personne le fait aussi bien.
        let player = match bench {
            _ if oracle => BenchPlayer::Oracle,
            BenchConfig::Aim(_) if self.bot.is_none() => BenchPlayer::Human,
            _ => BenchPlayer::Bot,
        };
        let rules = self.settings.rules;
        let (aims, fires) = match &bench {
            BenchConfig::Crossing(config) => (false, config.success != CrossingSuccess::Seen),
            BenchConfig::Situations(_) => (false, true),
            BenchConfig::Aim(_) => (true, true),
        };
        if player == BenchPlayer::Bot && ((aims && !rules.look) || (fires && !rules.fire)) {
            let forbidden = if fires && !rules.fire { "tirer" } else { "tourner la vue" };
            let message = format!("Les règles interdisent au programme de {forbidden} : cette épreuve le lui demande.");
            return Err(Refused::Invalid(message));
        }

        self.set_aside = Some(self.settings.clone());
        self.settings.loadout.weapon = bench.weapon().to_owned();
        if matches!(bench, BenchConfig::Situations(_)) {
            self.settings.stage = Stage::Arena;
            self.settings.arena.target = bench.target().to_owned();
        } else {
            self.settings.stage = Stage::Range;
            self.settings.range.target = bench.target().to_owned();
        }
        self.director = None;
        self.stats = Stats::default();
        self.world.player.start(Stance::Standing, 0.0, 0.0);
        self.world.gun.take(self.roster.weapon(bench.weapon()), self.world.now);
        self.bench = Some(Running::prepare(bench, player, &self.roster));
        self.call_roll();
        Ok(())
    }

    pub(super) fn end_bench(&mut self, interrupted: bool) {
        let Some(bench) = self.bench.take() else { return };
        let outcome = bench.outcome(self.world.now, interrupted);
        self.events.extend(outcome.map(|outcome| Event::BenchFinished(Box::new(outcome))));
        if let Some(settings) = self.set_aside.take() {
            self.settings = settings;
        }
        self.world.gun.take(self.roster.weapon(&self.settings.loadout.weapon), self.world.now);
        self.set_up_stage();
        self.follow_recording();
    }

    /// Dit à l'épreuve si celui qui la passe est là.
    pub(super) fn call_roll(&mut self) {
        if let Some(bench) = &mut self.bench {
            let present = match bench.player() {
                BenchPlayer::Human => self.playing,
                BenchPlayer::Bot => self.bot.is_some(),
                BenchPlayer::Oracle => true,
            };
            bench.attend(self.started && present, &mut self.world);
        }
    }
}
