//! Ce que le programme demande à voir, ramené à ce que l'écran et les règles permettent.

use aimlabs_core::bot::ImageGeometry;
use aimlabs_core::settings::VisionLimit;

use crate::wire::Vision;

/// Ce qu'il faut découper dans l'écran, et l'image qui doit en sortir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Coin supérieur gauche du rectangle, en pixels de l'écran. Le rectangle est exactement au milieu : le réticule est
    /// au centre de l'image, sans demi-pixel de décalage.
    pub origin: [u32; 2],
    pub region: [u32; 2],
    /// L'image à livrer : ce rectangle, réduit à cette taille.
    pub image: ImageGeometry,
}

impl View {
    /// `focal` est celle de l'écran, en pixels. `None` : il n'y a rien à voir (fenêtre réduite dans la barre des tâches).
    pub fn new(vision: &Vision, limit: VisionLimit, screen: [u32; 2], focal: f32) -> Option<Self> {
        if screen.contains(&0) {
            return None;
        }
        let region = [0, 1].map(|axis| centered(vision.region[axis], screen[axis]));
        // Une seule échelle pour les deux axes, la plus petite : une image déformée n'aurait pas une focale mais deux.
        let mut scale = f64::from(limit.lines(screen[1])) / f64::from(screen[1]);
        for axis in [0, 1] {
            if vision.image[axis] != 0 {
                scale = scale.min(f64::from(vision.image[axis]) / f64::from(region[axis]));
            }
        }
        let [width, height] = region.map(|side| ((f64::from(side) * scale).round() as u32).max(1));
        let focal = focal * width as f32 / region[0] as f32;
        Some(Self {
            origin: [0, 1].map(|axis| (screen[axis] - region[axis]) / 2),
            region,
            image: ImageGeometry { width, height, focal },
        })
    }
}

/// Le côté du rectangle : celui demandé (zéro : tout), dans l'écran, et de même parité que lui pour être bien au milieu,
/// quitte à perdre un pixel.
fn centered(asked: u32, screen: u32) -> u32 {
    let side = if asked == 0 { screen } else { asked.min(screen) };
    match (screen - side) % 2 {
        0 => side,
        _ if side > 1 => side - 1,
        _ => side + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [u32; 2] = [1920, 1080];

    fn view(vision: Vision, limit: VisionLimit) -> View {
        View::new(&vision, limit, SCREEN, 940.0).unwrap()
    }

    #[test]
    fn a_square_is_cut_in_the_middle_with_its_pixels_untouched() {
        let view = view(Vision::square(384), VisionLimit::Native);
        assert_eq!((view.origin, view.region), ([768, 348], [384, 384]));
        assert_eq!(view.image, ImageGeometry { width: 384, height: 384, focal: 940.0 });
    }

    #[test]
    fn the_reticle_stays_at_the_exact_center() {
        for (asked, screen) in [(255, [1920, 1080]), (384, [1921, 1081]), (1, [2, 2]), (5000, [1280, 721])] {
            let view = View::new(&Vision::square(asked), VisionLimit::Native, screen, 900.0).unwrap();
            for axis in [0, 1] {
                assert_eq!(2 * view.origin[axis] + view.region[axis], screen[axis], "{asked} dans {screen:?}");
            }
        }
    }

    #[test]
    fn a_smaller_image_keeps_its_proportions_and_scales_its_focal() {
        let whole = view(Vision::whole(640, 640), VisionLimit::Native);
        assert_eq!(whole.region, SCREEN);
        assert_eq!((whole.image.width, whole.image.height), (640, 360));
        assert!((whole.image.focal - 940.0 / 3.0).abs() < 1e-3);
    }

    #[test]
    fn an_image_is_never_enlarged() {
        let vision = Vision { image: [512, 512], ..Vision::square(256) };
        assert_eq!(view(vision, VisionLimit::Native).image.width, 256);
    }

    #[test]
    fn the_rules_limit_how_fine_the_image_is() {
        let square = view(Vision::square(384), VisionLimit::Low);
        assert_eq!(square.region, [384, 384]);
        assert_eq!((square.image.width, square.image.height), (128, 128));
        assert_eq!(view(Vision::whole(0, 0), VisionLimit::Tiny).image.height, 180);
        // Une image déjà plus grossière que la limite n'est pas réduite une seconde fois.
        assert_eq!(view(Vision::whole(320, 180), VisionLimit::Low).image.width, 320);
    }

    #[test]
    fn a_minimized_window_shows_nothing() {
        assert_eq!(View::new(&Vision::square(384), VisionLimit::Native, [0, 0], 940.0), None);
    }
}
