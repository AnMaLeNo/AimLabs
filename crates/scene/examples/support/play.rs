//! La simulation, et l'image qu'elle demande : ce que fera le jeu.

use std::collections::BTreeMap;
use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_core::roster::{Roster, Weapon};
use aimlabs_core::settings::{Settings, Stage};
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{Event, Hit, Pressed, Sim, Step, Target};
use aimlabs_scene::{Figure, Gesture, Hands, Picture, Pose, ShotTrace};
use glam::Vec2;

pub struct Play {
    pub sim: Sim,
    pub now: f64,
    gesture: (Gesture, f64),
}

impl Play {
    /// Une partie avec ces réglages. `agents` : ceux dont la forme est utile ; les autres seront des mannequins.
    pub fn new(catalog: &Catalog, settings: Settings, agents: &[&str]) -> Self {
        let shape = |id: &String| {
            let known = agents.contains(&id.as_str()).then(|| catalog.shape(id).expect("une forme"));
            let shape = known.map_or_else(Shape::mannequin, |s| Shape::new(&s.positions, &s.triangles, &s.zones));
            (id.clone(), Arc::new(shape))
        };
        let weapons = catalog.weapons.iter().filter_map(|(id, weapon)| {
            let held = weapon.held.as_ref()?;
            let weapon = Weapon {
                automatic: held.automatic,
                shots_per_second: held.fire_rate,
                equip_seconds: held.equip_seconds,
                reload_seconds: held.reload_seconds,
                range: held.reach().unwrap_or(Weapon::default().range),
            };
            Some((id.clone(), weapon))
        });
        let weapons: BTreeMap<String, Weapon> = weapons.collect();
        let mut sim = Sim::new(Roster { agents: catalog.agents.keys().map(shape).collect(), weapons }, settings);
        sim.set_playing(true);
        Self { sim, now: 0.0, gesture: (Gesture::Idle, 0.0) }
    }

    /// Avance de `seconds`, la souris bougeant de `mouse`, en tirant si on le demande, et donne l'image à montrer.
    pub fn step(&mut self, seconds: f64, mouse: Vec2, fire: bool) -> Picture {
        self.now += seconds;
        let pressed = Pressed { fire, ..Pressed::default() };
        let report = self.sim.step(Step { now: self.now, mouse, held: Default::default(), pressed, commands: &[] });
        let shots = report.events.iter().filter_map(|event| match event {
            Event::Shot(shot) => {
                self.gesture = (Gesture::Fire, shot.at);
                let scenery = if let Hit::Scenery { normal } = shot.hit { Some(normal) } else { None };
                Some(ShotTrace { to: shot.to, scenery })
            }
            _ => None,
        });
        let shots = shots.collect();
        let settings = self.sim.settings();
        let pose = if settings.stage == Stage::Showcase { Pose::Idle } else { Pose::Neutral };
        let figure = |target: &Target| Figure {
            agent: target.agent.clone(),
            position: target.position,
            yaw: target.yaw,
            shown: target.shown,
            pose,
            tilt: target.tilt,
            sink: target.sink,
            since_hit: target.last_hit.map(|hit| (self.now - hit.at) as f32),
        };
        Picture {
            now: self.now,
            view: self.sim.view(),
            stage: settings.stage,
            walls: self.sim.walls().to_vec(),
            figures: self.sim.targets().iter().map(figure).collect(),
            hands: Some(Hands {
                agent: settings.loadout.agent.clone(),
                weapon: settings.loadout.weapon.clone(),
                gesture: self.gesture.0,
                since: self.gesture.1,
            }),
            shots,
        }
    }
}
