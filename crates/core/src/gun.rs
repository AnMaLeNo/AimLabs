//! L'arme en main : quand elle peut tirer, et les tirs qui attendent leur instant.

use crate::roster::Weapon;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Gun {
    pub weapon: Weapon,
    pub ready_at: f64,
    /// Le joueur tient la détente, depuis un appui fait en jouant.
    pub trigger: bool,
    /// Le tir qu'un programme a demandé pour plus tard.
    pub planned: Option<f64>,
    reloaded_at: f64,
}

impl Gun {
    /// Prend une autre arme : elle ne tire qu'une fois en main.
    pub fn take(&mut self, weapon: Weapon, now: f64) {
        *self = Self { weapon, ready_at: now + f64::from(weapon.equip_seconds), ..Self::default() };
    }

    /// Faux si elle se recharge déjà, ou jamais.
    pub fn reload(&mut self, now: f64) -> bool {
        let Some(seconds) = self.weapon.reload_seconds.filter(|_| now >= self.reloaded_at) else { return false };
        self.reloaded_at = now + f64::from(seconds);
        self.ready_at = self.ready_at.max(self.reloaded_at);
        true
    }

    pub fn ready(&self, now: f64) -> bool {
        now >= self.ready_at
    }

    pub fn fired(&mut self, now: f64) {
        self.ready_at = now + self.weapon.rearming();
    }

    /// L'instant de la prochaine balle d'une rafale en cours.
    pub fn next_of_burst(&self) -> Option<f64> {
        (self.trigger && self.weapon.automatic).then_some(self.ready_at)
    }
}
