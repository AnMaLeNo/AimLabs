//! La vérité sur une image : où y tombent les cibles, et ce qu'on en voit.

use glam::{Vec2, Vec3};

use crate::bot::{ImageGeometry, Truth, TruthTarget};
use crate::scene::{Scene, Target};
use crate::view::View;

impl Scene {
    /// Toutes les cibles dont une partie au moins tombe dans l'image, même derrière un mur.
    pub fn truth(&self, view: View, image: ImageGeometry) -> Truth {
        let standing = self.targets.iter().enumerate().filter(|(_, target)| target.touchable());
        let targets = standing.filter_map(|(index, target)| {
            let body = target.on_image(target.shape.outline(), view, image)?;
            let [x, y, width, height] = body;
            let inside = x < image.width as f32 && y < image.height as f32 && x + width > 0.0 && y + height > 0.0;
            inside.then(|| TruthTarget {
                body,
                head: target.on_image(target.shape.head_outline(), view, image).unwrap_or_default(),
                distance: target.position.with_y(view.eye.y).distance(view.eye),
                visible: self.visible_share(index, view.eye),
            })
        });
        Truth { on_target: self.under(view).map(|(_, zone)| zone), targets: targets.collect() }
    }
}

impl Target {
    /// Le rectangle (x, y, largeur, hauteur) qui contient ces points de sa forme. Rien s'ils sont derrière la caméra.
    fn on_image(&self, points: &[Vec3], view: View, image: ImageGeometry) -> Option<[f32; 4]> {
        let (to_camera, to_world) = (view.rotation().inverse(), self.to_world());
        let seen = points
            .iter()
            .map(|point| to_camera * (to_world(*point) - view.eye))
            .filter(|point| point.z < 0.0)
            .map(|point| image.project(point));
        let (low, high) =
            seen.fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(low, high), point| (low.min(point), high.max(point)));
        (low.x <= high.x).then_some([low.x, low.y, high.x - low.x, high.y - low.y])
    }
}
