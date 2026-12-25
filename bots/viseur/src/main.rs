//! Viseur : il amène le réticule sur la cible la plus proche et l'y garde. Il tire si on le lui permet.

mod aim;
#[cfg(test)]
mod tests;

use aim::{Aimer, Tuning};
use aimlabs_bridge::{Bot, DrawnShape, Tone, Vision};
use aimlabs_tracking::{Eye, Part};

/// Un carré plus grand est réduit à ce côté : le détecteur n'y perd presque rien, et va plus vite.
const LARGEST: f64 = 480.0;

fn main() -> anyhow::Result<()> {
    let models = Eye::models();
    let mut eye = Eye::open(&models[0])?;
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
            1440.0,
        )
        .choice("model", "Modèle", "Le réseau qui reconnaît les gens.", &choices, &models[0])
        .sees(vision(1440.0))
        .connect()?;

    let mut aimer = Aimer::default();
    let mut square = 1440.0;
    while let Some(frame) = game.next_frame()? {
        if game.choice("model") != eye.model() {
            eye = Eye::open(game.choice("model"))?;
            continue;
        }
        if game.slider("square") != square {
            square = game.slider("square");
            game.sees(vision(square))?;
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

fn vision(square: f64) -> Vision {
    Vision { image: [square.min(LARGEST) as u32; 2], ..Vision::square(square as u32) }
}
