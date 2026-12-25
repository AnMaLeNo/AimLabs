//! Le début et la fin d'une épreuve : elle impose ses conditions, et rend celles d'avant.

use super::{Event, Refused, Sim};
use crate::bench::{Awaited, BenchConfig, BenchPlayer, CrossingSuccess, Interruption, Running};
use crate::control::Stats;
use crate::params::french;
use crate::player::Stance;
use crate::settings::Stage;

impl Sim {
    /// Retient l'épreuve qui commence, ou la laisse aller : tant que les modèles qu'elle montre ne sont pas tous dessinés,
    /// elle ne mesurerait que des mannequins.
    pub fn hold_bench(&mut self, held: bool) {
        self.held = held;
        self.call_roll();
    }

    /// Arrête l'épreuve en cours, avec la raison. Ce qu'elle a mesuré jusque-là se garde.
    pub fn stop_bench(&mut self, why: Interruption) {
        self.end_bench(Some(why));
        self.follow_recording();
    }

    pub(super) fn start_bench(&mut self, bench: BenchConfig, player: BenchPlayer) -> Result<(), Refused> {
        bench.check()?;
        if player == BenchPlayer::Human && !matches!(bench, BenchConfig::Aim(_)) {
            let message = "Dans cette épreuve, on tire sans viser : c'est l'affaire d'un bot.";
            return Err(Refused::Invalid(message.into()));
        }
        let rules = self.settings.rules;
        let (aims, fires) = match &bench {
            BenchConfig::Crossing(config) => (false, config.success != CrossingSuccess::Seen),
            BenchConfig::Situations(_) => (false, true),
            BenchConfig::Aim(_) => (true, true),
        };
        if player == BenchPlayer::Bot && ((aims && !rules.look) || (fires && !rules.fire)) {
            let forbidden = if fires && !rules.fire { "tirer" } else { "tourner la vue" };
            let message = format!("Les règles interdisent au bot de {forbidden} : cette épreuve le lui demande.");
            return Err(Refused::Invalid(message));
        }
        let weapon = self.roster.weapon(bench.weapon());
        if fires && weapon.range < bench.farthest() {
            let reach = french(weapon.range.into());
            let message = format!(
                "Cette arme ne touche qu'à {reach} m, et l'épreuve met la cible plus loin : prends une arme à feu."
            );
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
        self.world.gun.take(weapon, self.world.now);
        let mut bench = Running::prepare(bench, player, &self.roster);
        bench.build_set(&mut self.world);
        self.bench = Some(bench);
        self.call_roll();
        Ok(())
    }

    /// `interrupted` : pourquoi elle s'arrête avant la fin.
    pub(super) fn end_bench(&mut self, interrupted: Option<Interruption>) {
        let Some(bench) = self.bench.take() else { return };
        let measured = bench.outcome(self.world.now, interrupted.clone());
        let measured = measured.map(|outcome| Event::BenchFinished(Box::new(outcome)));
        self.events.extend(measured.or(interrupted.map(Event::BenchAborted)));
        if let Some(settings) = self.set_aside.take() {
            self.settings = settings;
        }
        self.world.gun.take(self.roster.weapon(&self.settings.loadout.weapon), self.world.now);
        self.set_up_stage();
        self.follow_recording();
    }

    /// Dit à l'épreuve si celui qui la passe est là, et ce qu'elle montre aussi.
    pub(super) fn call_roll(&mut self) {
        if let Some(bench) = &mut self.bench {
            let present = match bench.player() {
                BenchPlayer::Human => self.playing,
                BenchPlayer::Bot => self.bot.is_some(),
                BenchPlayer::Oracle => true,
            };
            let awaited =
                if !(self.started && present) { Some(Awaited::Player) } else { self.held.then_some(Awaited::Models) };
            bench.attend(awaited, &mut self.world);
        }
    }
}
