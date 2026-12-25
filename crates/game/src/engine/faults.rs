//! Ce que la carte graphique refuse.
//!
//! Bevy arrête de dessiner à la première erreur, pour de bon et sans le dire : l'image se figerait. Une erreur isolée ne
//! coûte pourtant que son image ; elle est dans le journal. Seules arrêtent le jeu celles qui se répètent, et celles qui
//! disent que la carte est pleine ou perdue : ce n'est pas la même chose, et on n'y remédie pas de la même façon.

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
#[derive(Debug, Resource)]
enum Fault {
    Refused(String),
    Full,
    Lost,
}

impl Faults {
    pub fn watch(app: &mut App) {
        app.insert_resource(RenderErrorHandler(|error, world, _| {
            let (fault, policy) = match error.ty {
                ErrorType::DeviceLost => (Fault::Lost, RenderErrorPolicy::StopRendering),
                ErrorType::OutOfMemory => (Fault::Full, RenderErrorPolicy::StopRendering),
                _ => (Fault::Refused(error.description.clone()), RenderErrorPolicy::Ignore),
            };
            world.insert_resource(fault);
            policy
        }));
    }

    /// À appeler après chaque image.
    pub fn check(&mut self, world: &mut World) -> Result<(), GameError> {
        let fault = world.remove_resource::<Fault>();
        self.count(fault)
    }

    fn count(&mut self, fault: Option<Fault>) -> Result<(), GameError> {
        self.0 = if fault.is_some() { self.0 + 1 } else { 0 };
        match fault {
            Some(Fault::Lost) => Err(GameError::GraphicsLost),
            Some(Fault::Full) => Err(GameError::GraphicsFull),
            Some(Fault::Refused(why)) if self.0 >= PATIENCE => Err(GameError::Refused(why)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused() -> Option<Fault> {
        Some(Fault::Refused("un rectangle qui dépasse".into()))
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
        assert!(matches!(faults.count(refused()), Err(GameError::Refused(why)) if why.contains("dépasse")));
    }

    #[test]
    fn a_full_card_is_not_a_lost_one_and_both_stop_it_at_once() {
        assert!(matches!(Faults::default().count(Some(Fault::Lost)), Err(GameError::GraphicsLost)));
        assert!(matches!(Faults::default().count(Some(Fault::Full)), Err(GameError::GraphicsFull)));
    }
}
