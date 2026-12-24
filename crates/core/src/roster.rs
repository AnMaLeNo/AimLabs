//! Ce que la simulation sait des personnages et des armes : une forme, une cadence. Leur image ne la regarde pas.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::shape::Shape;

#[derive(Debug, Clone)]
pub struct Roster {
    /// Les personnages, dans l'ordre où la vitrine les aligne.
    pub agents: Vec<(String, Arc<Shape>)>,
    pub weapons: BTreeMap<String, Weapon>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    /// Elle tire tant que le bouton est tenu. Sinon, une balle par appui.
    pub automatic: bool,
    pub shots_per_second: f32,
    /// Durée d'un rechargement, en secondes : elle ne tire pas pendant.
    pub reload: f32,
    /// Temps pour la prendre en main, en secondes : elle ne tire pas avant.
    pub equip: f32,
}

impl Default for Weapon {
    /// Le Classic, l'arme de départ.
    fn default() -> Self {
        Self { automatic: false, shots_per_second: 6.75, reload: 1.75, equip: 0.75 }
    }
}

impl Default for Roster {
    /// Sans aucun fichier : des mannequins, et les armes que les réglages et les épreuves citent par défaut.
    fn default() -> Self {
        let weapon = |slug: &str, automatic, shots_per_second, reload, equip| {
            (slug.to_owned(), Weapon { automatic, shots_per_second, reload, equip })
        };
        Self {
            agents: (1..=5).map(|number| (format!("mannequin-{number}"), Shape::stand_in())).collect(),
            weapons: BTreeMap::from([
                ("classic".to_owned(), Weapon::default()),
                weapon("vandal", true, 9.75, 2.5, 1.0),
                weapon("operator", false, 0.6, 3.7, 1.5),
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

    pub fn weapon(&self, slug: &str) -> Weapon {
        self.weapons.get(slug).copied().unwrap_or_default()
    }
}
