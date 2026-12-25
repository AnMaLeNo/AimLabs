//! Viseur : il amène le réticule sur la cible la plus proche et l'y garde. Il tire si on le lui permet.

mod aim;
#[cfg(test)]
mod tests;

use aim::{Aimer, Tuning};
use aimlabs_bridge::{Bot, DrawnShape, Tone, Vision};
use aimlabs_tracking::{Eye, Part};

/// Le carré qu'il regarde au départ : toute la hauteur d'un écran de 1440 lignes.
const SQUARE: f64 = 1440.0;
/// Un carré plus grand est réduit à ce côté : le détecteur n'y perd presque rien, et va plus vite.
const LARGEST: f64 = 480.0;

fn main() -> anyhow::Result<()> {
    let models = Eye::models();
    let mut vision = square(SQUARE);
    let mut eye = Eye::open(&models[0], vision.image[0])?;
    let choices: Vec<(&str, &str)> = models.iter().map(|model| (model.as_str(), model.as_str())).collect();

    let mut game = Bot::new("Viseur")
        .version(env!("CARGO_PKG_VERSION"))
        .choice("zone", "Zone", "Où amener le réticule.", &[("body", "Poitrine"), ("head", "Tête")], "body")
        .toggle("fire", "Tirer", "Tire quand le réticule est sur la cible.", false)
        .key("KeyV")
        .slider(
            "speed",
            "Vitesse",
            "Vitesse à laquelle il tourne la vue, au plus. À 0, d'un coup.",
            0.0..=2000.0,
            10.0,
            "°/s",
            0.0,
        )
        .slider(
            "square",
            "Carré",
            "Côté du carré qu'il regarde au milieu de l'écran : il ne vise pas ce qui est en dehors.",
            256.0..=1440.0,
            32.0,
            "px",
            SQUARE,
        )
        .choice("model", "Modèle", "Le réseau qui reconnaît les gens.", &choices, &models[0])
        .sees(vision)
        .connect()?;
    game.sees(eye.paced(vision, &game))?;

    let mut aimer = Aimer::default();
    while let Some(frame) = game.next_frame()? {
        let wanted = square(game.slider("square"));
        if game.choice("model") != eye.model() || vision != wanted {
            vision = wanted;
            eye = Eye::open(game.choice("model"), vision.image[0])?;
            game.sees(eye.paced(vision, &game))?;
            continue;
        }
        let part = if game.choice("zone") == "head" { Part::Head } else { Part::Body };
        let tuning = Tuning { part, fire: game.toggle("fire"), fastest: game.slider("speed") as f32 };
        let seen = eye.look(&frame)?;
        let on_it = seen.center(part) >= 0.5;
        let decision = aimer.look(frame.time(), &frame.viewpoint(), &seen.people, on_it, tuning);
        let mut shapes = seen.outlines();
        if let Some([x, y]) = decision.aim.and_then(|aim| frame.locate(aim)) {
            game.aim_at(&frame, x, y)?;
            if decision.fire {
                game.fire()?;
            }
            shapes.push(DrawnShape::Point { x, y, tone: Tone::Predicted });
        }
        if on_it {
            game.mark(&frame)?;
        }
        game.draw(&frame, shapes)?;
    }
    Ok(())
}

fn square(side: f64) -> Vision {
    Vision { image: [side.min(LARGEST) as u32; 2], ..Vision::square(side as u32) }
}
