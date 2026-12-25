//! Tireur : il ne touche jamais la vue. C'est ta main, ou la cible, qui amène l'une sur l'autre ; lui tire au bon moment.

#[cfg(test)]
mod tests;
mod trigger;

use std::time::Instant;

use aimlabs_bridge::{Bot, DrawnShape, Tone, Vision};
use aimlabs_tracking::{Eye, Glance, Part};
use trigger::{Decision, Look, Trigger, Tuning};

/// Le carré qu'il regarde, en pixels de l'écran, et celui où on le réduit pour que le détecteur aille vite.
const REGION: u32 = 768;
const SIDE: u32 = 384;
/// Secondes que mettent une image à venir du jeu et une décision à y retourner.
const ROUND_TRIP: f64 = 0.001;

fn main() -> anyhow::Result<()> {
    let models = Eye::models();
    let mut eye = Eye::open(&models[0])?;
    eye.prepare(SIDE)?;
    let choices: Vec<(&str, &str)> = models.iter().map(|model| (model.as_str(), model.as_str())).collect();

    let mut game = Bot::new("Tireur")
        .version(env!("CARGO_PKG_VERSION"))
        .choice("zone", "Zone", "Ce qu'il faut toucher.", &[("body", "Corps"), ("head", "Tête")], "body")
        .toggle(
            "anticipate",
            "Anticiper",
            "Prévoit l'instant où le réticule sera au milieu de la zone. Sinon, tire quand il la voit dessous.",
            true,
        )
        .slider("confidence", "Confiance", "Ne tire que s'il est sûr à ce point.", 0.05..=0.95, 0.05, "", 0.5)
        .toggle("single", "Une balle à la fois", "Une seule balle tant que le réticule reste sur quelqu'un.", true)
        .choice("model", "Modèle", "Le réseau qui reconnaît les gens.", &choices, &models[0])
        .sees(Vision { image: [SIDE; 2], ..Vision::square(REGION) })
        .connect()?;

    let mut trigger = Trigger::new();
    while let Some(frame) = game.next_frame()? {
        let received = Instant::now();
        if game.choice("model") != eye.model() {
            eye = Eye::open(game.choice("model"))?;
            continue;
        }
        let part = if game.choice("zone") == "head" { Part::Head } else { Part::Body };
        let tuning = Tuning {
            part,
            anticipate: game.toggle("anticipate"),
            confidence: game.slider("confidence") as f32,
            single: game.toggle("single"),
        };
        let seen = eye.look(&frame)?;
        let look = Look {
            time: frame.time(),
            view: frame.viewpoint(),
            people: &seen.people,
            center: seen.center(part),
            latency: received.elapsed().as_secs_f64() + ROUND_TRIP,
        };
        match trigger.look(&look, tuning) {
            Decision::Keep => {}
            Decision::FireAt(at) => game.fire_at(&frame, at - frame.time())?,
            Decision::Hold => game.hold_fire()?,
        }
        if look.center >= tuning.confidence {
            game.mark(&frame)?;
        }
        game.draw(&frame, drawing(&seen))?;
    }
    Ok(())
}

/// Ce qu'il voit, dessiné par-dessus la partie.
fn drawing(seen: &Glance) -> Vec<DrawnShape> {
    let frame = |[x, y, width, height]: [f32; 4], tone, label| DrawnShape::Box { x, y, width, height, tone, label };
    let people = seen.people.iter().flat_map(|person| {
        let head = person.head.map(|[x, y, half_width, half_height]| {
            frame([x - half_width, y - half_height, 2.0 * half_width, 2.0 * half_height], Tone::Head, String::new())
        });
        let body = frame(person.body, Tone::Seen, format!("{:.0} %", 100.0 * person.confidence));
        head.into_iter().chain([body])
    });
    people.collect()
}
