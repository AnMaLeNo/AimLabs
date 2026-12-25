//! Ce que la carte graphique refuse.
//!
//! Bevy arrête de dessiner à la première erreur, pour de bon et sans le dire : l'image se figerait. Une erreur isolée ne
//! coûte pourtant que son image ; elle est dans le journal. Seules celles qui se répètent, ou qui disent que la carte est
//! perdue, arrêtent le jeu.

use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use bevy::render::error_handler::{ErrorType, RenderErrorHandler, RenderErrorPolicy};

use crate::GameError;

/// Images refusées de suite avant de renoncer.
const PATIENCE: u32 = 60;

/// Les images refusées depuis la dernière réussie.
#[derive(Debug, Default)]
pub struct Faults(u32);

/// L'erreur de l'image qu'on vient de dessiner.
#[derive(Resource)]
struct Fault {
    lost: bool,
    description: String,
}

impl Faults {
    pub fn watch(app: &mut App) {
        app.insert_resource(RenderErrorHandler(|error, world, _| {
            let lost = matches!(error.ty, ErrorType::DeviceLost | ErrorType::OutOfMemory);
            world.insert_resource(Fault { lost, description: error.description.clone() });
            if lost { RenderErrorPolicy::StopRendering } else { RenderErrorPolicy::Ignore }
        }));
    }

    /// À appeler après chaque image.
    pub fn check(&mut self, world: &mut World) -> Result<(), GameError> {
        let fault = world.remove_resource::<Fault>();
        self.count(fault)
    }

    fn count(&mut self, fault: Option<Fault>) -> Result<(), GameError> {
        let Some(Fault { lost, description }) = fault else {
            self.0 = 0;
            return Ok(());
        };
        self.0 += 1;
        match self.0 {
            _ if lost => Err(GameError::GraphicsLost),
            PATIENCE.. => Err(GameError::Graphics(description)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused() -> Option<Fault> {
        Some(Fault { lost: false, description: "un rectangle qui dépasse".into() })
    }

    #[test]
    fn only_errors_that_repeat_stop_the_game() {
        let mut faults = Faults::default();
        for _ in 0..5 {
            for _ in 1..PATIENCE {
                assert!(faults.count(refused()).is_ok());
            }
            assert!(faults.count(None).is_ok());
        }
        for _ in 1..PATIENCE {
            assert!(faults.count(refused()).is_ok());
        }
        assert!(matches!(faults.count(refused()), Err(GameError::Graphics(why)) if why.contains("dépasse")));
    }

    #[test]
    fn a_lost_card_stops_it_at_once() {
        let fault = Fault { lost: true, description: String::new() };
        assert!(matches!(Faults::default().count(Some(fault)), Err(GameError::GraphicsLost)));
    }
}
