//! Ce que la simulation sait des personnages et des armes : une forme, une cadence. Leur image ne la regarde pas.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::scene::RANGE;
use crate::shape::Shape;

/// Les personnages et les armes d'une partie. Un nom qui n'y est pas donne un mannequin, ou le Classic.
#[derive(Debug, Clone)]
pub struct Roster {
    /// Les personnages, dans l'ordre où la vitrine les aligne.
    pub agents: Vec<(String, Arc<Shape>)>,
    pub weapons: BTreeMap<String, Weapon>,
}

/// Ce qu'une arme permet : quand elle tire, et quand elle ne tire pas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    /// Elle tire tant que le bouton est tenu. Sinon, une balle par appui.
    pub automatic: bool,
    pub shots_per_second: f32,
    /// Temps pour la prendre en main : elle ne tire pas avant.
    pub equip_seconds: f32,
    /// Durée d'un rechargement : elle ne tire pas pendant. Rien : elle ne se recharge pas.
    pub reload_seconds: Option<f32>,
    /// Jusqu'où elle touche, en mètres.
    pub range: f32,
}

impl Weapon {
    /// Secondes entre deux balles. Une cadence absurde est ramenée à ce qui se joue.
    pub(crate) fn rearming(&self) -> f64 {
        1.0 / f64::from(self.shots_per_second.clamp(0.01, 1000.0))
    }
}

impl Default for Weapon {
    /// Le Classic, l'arme de départ.
    fn default() -> Self {
        Self { automatic: false, shots_per_second: 6.75, equip_seconds: 0.75, reload_seconds: Some(1.75), range: RANGE }
    }
}

impl Default for Roster {
    /// Sans aucun fichier : des mannequins, et les armes que les réglages et les épreuves citent par défaut.
    fn default() -> Self {
        let weapon = |slug: &str, automatic, shots_per_second, equip_seconds, reload| {
            let weapon =
                Weapon { automatic, shots_per_second, equip_seconds, reload_seconds: Some(reload), range: RANGE };
            (slug.to_owned(), weapon)
        };
        Self {
            agents: (1..=5).map(|number| (format!("mannequin-{number}"), Shape::stand_in())).collect(),
            weapons: BTreeMap::from([
                ("classic".to_owned(), Weapon::default()),
                weapon("vandal", true, 9.75, 1.0, 2.5),
                weapon("operator", false, 0.6, 1.5, 3.7),
            ]),
        }
    }
}

impl Roster {
    /// La forme de ce personnage, ou le mannequin si on ne l'a pas.
    pub fn shape(&self, slug: &str) -> Arc<Shape> {
        let known = self.agents.iter().find(|(name, _)| name == slug);
        known.map_or_else(Shape::stand_in, |(_, shape)| shape.clone())
    }

    /// Cette arme, ou le Classic si on ne l'a pas.
    pub fn weapon(&self, slug: &str) -> Weapon {
        self.weapons.get(slug).copied().unwrap_or_default()
    }
}
