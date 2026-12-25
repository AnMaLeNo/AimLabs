//! Ce que font le joueur et le programme de visée : les touches, les commandes, les balles.

use std::f64::consts::PI;

use glam::{DVec2, Vec3};

use super::{ARENA_RESPAWN, Event, Held, Pressed, RESPAWN, Shooter, Shot, Sim};
use crate::bench::{BenchPlayer, Running};
use crate::bot::BotCommand;
use crate::hit::Zone;
use crate::scene::{Down, Hit, LastHit};
use crate::settings::Stage;
use crate::view::angles_of;

impl Sim {
    /// La souris et le clavier agissent : on joue, et aucune épreuve n'est aux mains de quelqu'un d'autre.
    pub(super) fn hand_is_free(&self) -> bool {
        self.playing && self.bench.as_ref().is_none_or(|bench| bench.player() == BenchPlayer::Human)
    }

    /// L'état des touches à la fin du pas. Un bouton de tir déjà enfoncé quand la partie reprend ne tire pas : il faut
    /// un appui.
    pub(super) fn take_keys(&mut self, held: Held, pressed: Pressed) {
        let now = self.world.now;
        self.world.player.keys = held;
        if pressed.jump {
            self.world.player.jump();
        }
        if pressed.reload && self.world.gun.reload(now) {
            self.events.push(Event::Reload { at: now });
        }
        if pressed.fire {
            self.recorder.press(Shooter::Player, &self.world);
            self.shoot(Shooter::Player);
        }
        if (self.button || pressed.fire) && !held.fire {
            self.recorder.release(Shooter::Player, now);
        }
        self.button = held.fire;
        self.world.gun.trigger = held.fire && (self.world.gun.trigger || pressed.fire);
    }

    /// Le programme tire : un appui aussitôt relâché.
    fn click(&mut self) {
        self.recorder.press(Shooter::Bot, &self.world);
        self.shoot(Shooter::Bot);
        self.recorder.release(Shooter::Bot, self.world.now);
    }

    /// Le tir prévu part à son instant, s'il est encore permis : l'assistance a pu être désarmée entre-temps. Pendant une
    /// épreuve que le jeu passe lui-même, c'est le sien.
    pub(super) fn fire_as_planned(&mut self) {
        self.world.gun.planned = None;
        let by_the_game = self.bench.as_ref().is_some_and(|bench| bench.player() == BenchPlayer::Oracle);
        if by_the_game || self.bot_may_fire() {
            self.click();
        }
    }

    /// Pas pendant une épreuve où la vue est à quelqu'un d'autre : on y juge s'il tire au bon moment, pas s'il vise.
    fn bot_may_look(&self) -> bool {
        self.armed() && self.settings.rules.look && !self.bench.as_ref().is_some_and(Running::holds_view)
    }

    fn bot_may_fire(&self) -> bool {
        self.armed() && self.settings.rules.fire && !self.bench.as_ref().is_some_and(Running::unarmed)
    }

    pub(super) fn obey(&mut self, command: BotCommand) {
        self.commands.received += 1;
        let allowed = match command {
            BotCommand::Turn { .. } | BotCommand::AimAt { .. } => self.bot_may_look(),
            BotCommand::Fire | BotCommand::FireAt { .. } | BotCommand::HoldFire => self.bot_may_fire(),
            BotCommand::Mark { .. } => self.armed(),
        };
        if !allowed || self.carry_out(command).is_none() {
            self.commands.refused += 1;
        }
    }

    /// Rien si la commande cite une image que le registre n'a plus, ou dont il ne sait pas comment elle a été livrée.
    fn carry_out(&mut self, command: BotCommand) -> Option<()> {
        match command {
            BotCommand::Turn { right, up } => {
                let turn = DVec2::new(f64::from(-right), f64::from(up)) * PI / 180.0;
                self.world.player.turn(turn);
                self.world.look();
            }
            BotCommand::AimAt { frame, x, y } => {
                let frame = self.frames.get(frame)?;
                let (yaw, pitch) = angles_of(frame.view.rotation() * frame.image?.direction(x, y));
                self.world.player.look(f64::from(yaw), f64::from(pitch));
                self.world.look();
            }
            BotCommand::Fire => self.click(),
            BotCommand::FireAt { frame, after_us } => {
                self.world.gun.planned = Some(self.frames.get(frame)?.at + f64::from(after_us) * 1e-6);
            }
            BotCommand::HoldFire => self.world.gun.planned = None,
            BotCommand::Mark { frame } => {
                let frame = self.frames.get_mut(frame)?;
                // Une image ne se signale qu'une fois.
                if !std::mem::replace(&mut frame.marked, true)
                    && let Some(bench) = &mut self.bench
                {
                    bench.marked(frame, self.world.now);
                }
            }
        }
        Some(())
    }

    /// Une balle, si l'arme est prête. Une demande qui tombe pendant le réarmement est perdue, au lieu d'attendre : la
    /// balle partirait à un instant que personne n'a choisi, quand la cible n'est peut-être plus là. Qui veut tirer dès
    /// que possible redemande à l'image suivante, ou prévoit l'instant.
    pub(super) fn shoot(&mut self, by: Shooter) {
        let now = self.world.now;
        if !self.world.gun.ready(now) {
            return;
        }
        self.world.gun.fired(now);
        let view = self.view();
        let (distance, hit) = self.world.scene.trace(view.eye, view.forward(), self.world.gun.weapon.range);
        let shot = Shot { at: now, by, from: view.eye, to: view.eye + view.forward() * distance, hit };
        self.world.player.kick();
        self.stats.shots += 1;
        self.events.push(Event::Shot(shot));
        self.recorder.shot(&shot);
        if let Hit::Target { index, zone } = hit {
            self.wound(index, zone, shot.to);
        }
        self.world.look();
        if let Some(bench) = &mut self.bench {
            bench.shot(&shot, &mut self.world);
        }
    }

    fn wound(&mut self, index: usize, zone: Zone, point: Vec3) {
        let now = self.world.now;
        self.stats.hits += 1;
        self.stats.headshots += u32::from(zone == Zone::Head);
        let target = &mut self.world.scene.targets[index];
        target.last_hit = Some(LastHit { at: now, zone, point });
        if !target.mortal {
            return;
        }
        target.health = (target.health - zone.damage()).max(0);
        if target.health == 0 {
            target.alive = false;
            let respawn = if self.settings.stage == Stage::Arena { ARENA_RESPAWN } else { RESPAWN };
            target.down = Some(Down { since: now, until: now + respawn });
            self.stats.kills += 1;
            self.events.push(Event::Down { at: now, target: index });
            if let Some(director) = &mut self.director {
                director.target_down(now);
            }
        }
    }
}
