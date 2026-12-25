//! Débutant : un programme de visée sans réseau de neurones, à lire pour écrire le sien.
//!
//! Il tient sur deux remarques.
//!
//! * **L'horizon est à la hauteur des yeux du joueur.** Les cibles marchent sur le même sol que lui : ce qui dépasse de
//!   l'horizon, ce sont leurs épaules et leur tête.
//! * **Le décor est lisse.** D'un pixel à son voisin, le ciel et les murs ne changent presque pas. Une tête, si.
//!
//! D'où ses limites : il ne voit rien quand l'horizon sort de l'image, ni quand la cible saute ou se baisse, et il prend
//! pour une tête tout ce qui dépasse, une arme levée comprise. À toi de faire mieux.

use aimlabs_bridge::{Angles, Bot, DrawnShape, Frame, Result, Tone, Vision};

fn main() -> Result<()> {
    // Qui il est, ce qu'on peut lui régler depuis l'interface, et ce qu'il regarde : 384 pixels autour du réticule.
    let mut game = Bot::new("Débutant")
        .version(env!("CARGO_PKG_VERSION"))
        .toggle("aim", "Viser", "Amène le réticule sur la tête la plus proche.", true)
        .key("KeyB")
        .toggle("fire", "Tirer", "Tire quand une tête est sous le réticule.", false)
        .key("KeyV")
        .slider(
            "contrast",
            "Contraste",
            "Écart entre deux pixels voisins qui n'est plus du décor.",
            4.0..=60.0,
            1.0,
            "",
            20.0,
        )
        .sees(Vision::square(384))
        .connect()?;

    // Une image, une décision. `next_frame` donne toujours la plus récente.
    while let Some(frame) = game.next_frame()? {
        let heads = find_heads(&frame, game.slider("contrast") as u8);
        let reticle = frame.center();
        if let Some(head) = heads.iter().min_by(|a, b| a.distance(reticle).total_cmp(&b.distance(reticle))) {
            if game.toggle("aim") {
                // On désigne un point de CETTE image : le jeu retrouve où il est, même si la vue a tourné depuis.
                game.aim_at(&frame, head.x, head.y)?;
            }
            if head.distance(reticle) < head.radius {
                game.mark(&frame)?; // « la cible est sous le réticule » : une épreuve peut ne juger que cela
                if game.toggle("fire") {
                    game.fire()?;
                }
            }
        }
        // Montrer ce qu'on voit est la façon la plus rapide de comprendre pourquoi on rate.
        game.draw(&frame, heads.iter().map(Head::outline))?;
    }
    Ok(())
}

/// Une tête, en pixels de l'image.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Head {
    x: f32,
    y: f32,
    radius: f32,
}

impl Head {
    fn distance(&self, [x, y]: [f32; 2]) -> f32 {
        (self.x - x).hypot(self.y - y)
    }

    fn outline(&self) -> DrawnShape {
        let (x, y, side) = (self.x - self.radius, self.y - self.radius, 2.0 * self.radius);
        DrawnShape::Box { x, y, width: side, height: side, tone: Tone::Head, label: "tête".into() }
    }
}

/// Toutes les têtes qui dépassent de l'horizon. `contrast` : à partir de quel écart un pixel n'est plus lisse.
fn find_heads(frame: &Frame, contrast: u8) -> Vec<Head> {
    // La ligne de l'horizon : là où l'image montre ce qui est droit devant, à plat.
    let Some([_, horizon]) = frame.locate(Angles { yaw: frame.yaw(), pitch: 0.0 }) else {
        return Vec::new();
    };
    let horizon = horizon.round().clamp(0.0, frame.height() as f32) as usize;

    // Au-dessus, les pixels qui tranchent avec leur voisin de gauche.
    let mut rough = Vec::new();
    let mut column = vec![0; frame.width() as usize];
    for (y, row) in frame.rows().take(horizon).enumerate() {
        for (x, pair) in row.windows(6).step_by(3).enumerate() {
            if (0..3).any(|color| pair[color].abs_diff(pair[color + 3]) > contrast) {
                rough.push((x + 1, y));
                column[x + 1] += 1;
            }
        }
    }

    // Des colonnes voisines qui en ont chacune au moins deux : quelqu'un, ou l'arête d'un mur.
    let mut heads = Vec::new();
    let mut end = 0;
    for silhouette in column.chunk_by(|a, b| (*a < 2) == (*b < 2)) {
        let start = end;
        end += silhouette.len();
        if silhouette[0] < 2 {
            continue;
        }
        let pixels: Vec<_> = rough.iter().filter(|(x, _)| (start..end).contains(x)).collect();

        // Le sommet : la première ligne qui a trois de ces pixels. L'arête d'un mur n'en a qu'un ou deux.
        let Some(three) = pixels.windows(3).find(|three| three[0].1 == three[2].1) else { continue };
        let top = three[0].1;

        // De l'horizon (1,65 m) au sommet d'une tête (2,14 m), il y a trois rayons de tête : le menton est au deuxième.
        let radius = (horizon - top) as f32 / 3.0;
        if (silhouette.len() as f32) < radius {
            continue; // trop étroit pour être quelqu'un
        }
        let above: Vec<_> = pixels.iter().filter(|(_, y)| *y >= top && ((*y - top) as f32) < 2.0 * radius).collect();
        let x = above.iter().map(|(x, _)| *x as f32).sum::<f32>() / above.len() as f32;
        heads.push(Head { x, y: top as f32 + radius, radius });
    }
    heads
}

#[cfg(test)]
mod tests;
