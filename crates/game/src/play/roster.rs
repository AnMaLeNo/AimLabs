//! Ce que la simulation doit savoir des personnages et des armes, tiré du catalogue.

use std::sync::{Arc, Mutex};
use std::thread;

use aimlabs_assets::{Catalog, Error};
use aimlabs_core::roster::{Roster, Weapon};
use aimlabs_core::shape::Shape;

/// Les armes et la forme exacte de chaque personnage. Lire celle-ci prend du temps : les fils se les partagent.
pub fn roster(catalog: &Catalog) -> Result<Roster, Error> {
    let todo = Mutex::new(catalog.agents.keys());
    let next = || todo.lock().ok()?.next();
    let work = || {
        let mut shapes = Vec::new();
        while let Some(agent) = next() {
            let shape = catalog.shape(agent)?;
            let shape = Shape::new(&shape.positions, &shape.triangles, &shape.zones);
            shapes.push((agent.clone(), Arc::new(shape)));
        }
        Ok(shapes)
    };
    let count = thread::available_parallelism().map_or(1, usize::from);
    let mut agents = thread::scope(|scope| {
        let workers: Vec<_> = (0..count).map(|_| scope.spawn(work)).collect();
        let done = workers.into_iter().map(|worker| worker.join().expect("lire un personnage ne panique pas"));
        done.collect::<Result<Vec<_>, Error>>()
    })?
    .concat();
    agents.sort_by(|(a, _), (b, _)| a.cmp(b));
    let weapons = catalog.weapons.iter().filter_map(|(slug, weapon)| {
        let held = weapon.held.as_ref()?;
        let weapon = Weapon {
            automatic: held.automatic,
            shots_per_second: held.fire_rate,
            equip_seconds: held.equip_seconds,
            reload_seconds: held.reload_seconds,
            range: held.reach().unwrap_or(Weapon::default().range),
        };
        Some((slug.clone(), weapon))
    });
    Ok(Roster { weapons: weapons.collect(), agents })
}
