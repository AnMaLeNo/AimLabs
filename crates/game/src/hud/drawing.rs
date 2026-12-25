//! Ce que le programme de visée a dessiné sur une image, reposé sur la partie : la vue a pu tourner depuis.

use aimlabs_core::bot::{DrawnShape, ImageGeometry, Tone};
use aimlabs_core::sim::{Frame, View};
use aimlabs_core::view::focal;
use glam::Vec2;

/// Une forme à sa place sur l'écran, en pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    Box { corner: Vec2, size: Vec2, tone: Tone, label: String },
    Point { at: Vec2, tone: Tone },
    Line { from: Vec2, to: Vec2, tone: Tone },
}

/// `frame` : l'image que le programme regardait. `view` : celle qu'on montre. Rien si la forme est passée derrière, ou si
/// cette image ne lui a jamais été livrée.
pub fn place(shape: &DrawnShape, frame: &Frame, view: View, screen: [u32; 2]) -> Option<Placed> {
    let shown = ImageGeometry { width: screen[0], height: screen[1], focal: focal(screen[1]) };
    let image = frame.image?;
    let turned = view.rotation().inverse() * frame.view.rotation();
    let place = |x: f32, y: f32| {
        let ahead = turned * image.direction(x, y);
        (ahead.z < 0.0).then(|| shown.project(ahead))
    };
    Some(match shape {
        DrawnShape::Box { x, y, width, height, tone, label } => {
            // Vu de biais, un rectangle n'en est plus tout à fait un : on garde celui que donnent les milieux de ses côtés.
            let (middle, center) = (x + width / 2.0, y + height / 2.0);
            let (left, right) = (place(*x, center)?.x, place(x + width, center)?.x);
            let (top, bottom) = (place(middle, *y)?.y, place(middle, y + height)?.y);
            let corner = Vec2::new(left, top);
            Placed::Box { corner, size: Vec2::new(right, bottom) - corner, tone: *tone, label: label.clone() }
        }
        DrawnShape::Point { x, y, tone } => Placed::Point { at: place(*x, *y)?, tone: *tone },
        DrawnShape::Line { from, to, tone } => {
            Placed::Line { from: place(from[0], from[1])?, to: place(to[0], to[1])?, tone: *tone }
        }
    })
}

#[cfg(test)]
mod tests {
    use aimlabs_core::roster::Roster;
    use aimlabs_core::settings::Settings;
    use aimlabs_core::sim::{Sim, Step};
    use glam::Vec3;

    use super::*;

    const SCREEN: [u32; 2] = [1920, 1080];

    /// Une vue tournée de tant de degrés vers la gauche et vers le haut.
    fn turned(yaw: f32, pitch: f32) -> View {
        let start = Sim::new(Roster::default(), Settings::default()).view();
        View { yaw: yaw.to_radians(), pitch: pitch.to_radians(), ..start }
    }

    fn seen_from(view: View, image: ImageGeometry) -> Frame {
        Frame { id: 1, at: 0.0, view, on_target: None, image: Some(image), marked: false }
    }

    /// Un carré de 384 pixels au milieu de l'écran, réduit de moitié.
    fn half() -> ImageGeometry {
        ImageGeometry { width: 192, height: 192, focal: focal(SCREEN[1]) / 2.0 }
    }

    fn assert_close(left: Vec2, right: Vec2) {
        assert!(left.distance(right) < 0.05, "{left} au lieu de {right}");
    }

    #[test]
    fn without_any_turn_a_point_stays_where_the_program_saw_it() {
        let view = turned(20.0, -5.0);
        let shape = DrawnShape::Point { x: 96.0 + 30.0, y: 96.0 - 10.0, tone: Tone::Head };
        let Some(Placed::Point { at, tone: Tone::Head }) = place(&shape, &seen_from(view, half()), view, SCREEN) else {
            panic!("le point a disparu")
        };
        assert_close(at, Vec2::new(960.0 + 60.0, 540.0 - 20.0));
    }

    #[test]
    fn a_point_follows_what_it_points_at_when_the_view_turns() {
        let before = turned(0.0, 0.0);
        let now = turned(4.0, 1.5);
        // Un point du monde, et où il tombe avant et après.
        let world = before.eye + Vec3::new(0.4, 0.2, -10.0);
        let image = half();
        let seen = image.project(before.rotation().inverse() * (world - before.eye));
        let screen = ImageGeometry { width: 1920, height: 1080, focal: focal(1080) };
        let expected = screen.project(now.rotation().inverse() * (world - now.eye));
        let shape = DrawnShape::Line { from: [seen.x, seen.y], to: [96.0, 96.0], tone: Tone::Predicted };
        let Some(Placed::Line { from, .. }) = place(&shape, &seen_from(before, image), now, SCREEN) else {
            panic!("le trait a disparu")
        };
        assert_close(from, expected);
        // La vue a tourné à gauche : ce qu'elle montrait est passé à droite.
        assert!(from.x > 960.0);
    }

    #[test]
    fn a_box_keeps_its_size_when_the_view_barely_turns() {
        let shape =
            DrawnShape::Box { x: 86.0, y: 76.0, width: 20.0, height: 40.0, tone: Tone::Chosen, label: "ici".into() };
        let frame = seen_from(turned(0.0, 0.0), half());
        let Some(Placed::Box { corner, size, label, .. }) = place(&shape, &frame, turned(0.0, 0.0), SCREEN) else {
            panic!("le cadre a disparu")
        };
        assert_close(corner, Vec2::new(940.0, 500.0));
        assert_close(size, Vec2::new(40.0, 80.0));
        assert_eq!(label, "ici");
        let Some(Placed::Box { size, .. }) = place(&shape, &frame, turned(3.0, 0.0), SCREEN) else {
            panic!("le cadre a disparu")
        };
        assert!(size.distance(Vec2::new(40.0, 80.0)) < 1.0, "{size}");
    }

    #[test]
    fn what_went_behind_is_not_drawn() {
        let shape = DrawnShape::Point { x: 96.0, y: 96.0, tone: Tone::Seen };
        assert_eq!(place(&shape, &seen_from(turned(0.0, 0.0), half()), turned(170.0, 0.0), SCREEN), None);
        // Une image que le programme n'a pas reçue ne veut rien dire.
        let mut sim = Sim::new(Roster::default(), Settings::default());
        let report = sim.step(Step {
            now: 1.0,
            mouse: Vec2::ZERO,
            held: Default::default(),
            pressed: Default::default(),
            commands: &[],
        });
        assert_eq!(place(&shape, sim.frame(report.frame).unwrap(), sim.view(), SCREEN), None);
    }
}
