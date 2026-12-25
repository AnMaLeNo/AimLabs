//! Tout ce qu'une image demande à la carte graphique, en nombres : les vues, ce qu'on y dessine, où sont les os.

use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::effects::Sprite;
use crate::look::Look;
use crate::model::Model;

/// Rien n'est dessiné plus près de l'œil, en mètres. Les bras, réduits vers l'œil, en approchent.
const NEAR: f32 = 0.004;

#[derive(Default)]
pub(crate) struct Frame {
    pub views: Vec<View>,
    pub instances: Vec<Instance>,
    /// Les os de tous les personnages à la suite ; une instance dit où commencent les siens.
    pub joints: Vec<Placement>,
    pub sprites: Vec<Sprite>,
}

/// Ce qu'on voit d'un œil, et où le dessiner.
pub(crate) struct View {
    pub uniform: ViewUniform,
    pub tile: Tile,
    /// Sa part de la carte des ombres.
    pub shadows: Tile,
    /// Les murs, parmi les instances.
    pub walls: Range<u32>,
    pub figures: Vec<Drawn>,
    /// Les armes posées au sol.
    pub props: Vec<Drawn>,
    /// Les bras et l'arme du joueur : ils ne portent pas d'ombre.
    pub hands: Vec<Drawn>,
    /// Les traces des tirs, parmi celles de l'image.
    pub sprites: Range<u32>,
}

/// Un modèle à dessiner.
pub(crate) struct Drawn {
    pub model: Arc<Model>,
    pub instance: u32,
    /// Il est dans le champ. Sinon, seule son ombre peut y entrer.
    pub seen: bool,
    /// Avec ses pièces de rechange.
    pub spares: bool,
}

/// Un rectangle d'une texture, en pixels depuis le coin supérieur gauche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Un placement, ligne par ligne.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Placement([Vec4; 3]);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Instance {
    pub placement: Placement,
    pub first_joint: u32,
    /// Le numéro du personnage dans la scène.
    pub figure: u32,
    /// Part de rouge, de 0 à 1.
    pub flash: f32,
    pub unused: u32,
}

/// `View` dans `view.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct ViewUniform {
    pub clip_from_world: Mat4,
    pub clip_from_hands: Mat4,
    pub shadow_from_world: Mat4,
    shadow_bounds: Vec4,
    first_ray: Vec3,
    shadow_cell: f32,
    across: Vec3,
    fog: f32,
    down: Vec3,
    exposure: f32,
    ground_depth: Vec4,
    eye: Vec4,
    toward_sun: Vec4,
    sun: Vec4,
    zenith: Vec4,
    horizon: Vec4,
    ambient_above: Vec4,
    ambient_below: Vec4,
    ground_light: Vec4,
    ground_dark: Vec4,
    ground_lines: Vec4,
    walls: Vec4,
}

/// D'où on regarde, et dans quel champ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    pub eye: Vec3,
    pub rotation: Quat,
    /// La tangente des demi-champs, en largeur et en hauteur.
    pub half_field: Vec2,
    /// De combien le milieu de l'image s'écarte de l'axe du regard, à droite et en haut, en tangentes aussi. Nul quand l'image
    /// est tout l'écran ; autrement, elle en montre un autre morceau que le milieu, étiré comme il l'est sur l'écran.
    pub off_axis: Vec2,
}

impl From<Affine3A> for Placement {
    fn from(affine: Affine3A) -> Self {
        let rows = Mat4::from(affine).transpose();
        Self([rows.x_axis, rows.y_axis, rows.z_axis])
    }
}

impl Tile {
    /// Limite la suite du passage à ce rectangle.
    pub fn open(&self, pass: &mut wgpu::RenderPass) {
        let [x, y, width, height] = [self.x, self.y, self.width, self.height].map(|side| side as f32);
        pass.set_viewport(x, y, width, height, 0.0, 1.0);
        pass.set_scissor_rect(self.x, self.y, self.width, self.height);
    }
}

impl Camera {
    fn view_from_world(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.eye).inverse()
    }

    /// Une partie au moins de cette boule peut être dans le champ.
    pub fn sees(&self, ball: &Ball) -> bool {
        let center = self.rotation.inverse() * (ball.center - self.eye);
        // Un bord du champ est un plan penché : la boule le touche d'un peu plus loin que son rayon.
        let within = |edge: Vec2, outward: f32| {
            let reach = ball.radius * (edge * edge + 1.0).map(f32::sqrt);
            (outward * (center.truncate() + center.z * edge)).cmple(reach).all()
        };
        let (first, last) = (self.off_axis - self.half_field, self.off_axis + self.half_field);
        -center.z > -ball.radius && within(first, -1.0) && within(last, 1.0)
    }

    /// Le rayon qui va de l'œil au milieu de l'image, un mètre devant lui, et de là à son bord droit et à son bord haut.
    fn axes(&self) -> [Vec3; 3] {
        let Vec2 { x, y } = self.half_field;
        [self.rotation * self.off_axis.extend(-1.0), self.rotation * Vec3::X * x, self.rotation * Vec3::Y * y]
    }

    /// La profondeur du sol dans l'image, qui y varie comme un plan : ce qu'elle gagne du milieu au bord droit, puis au bord
    /// haut, et ce qu'elle vaut au milieu.
    fn depth_of_ground(&self) -> Vec3 {
        // L'œil posé par terre le voit par la tranche.
        if self.eye.y == 0.0 {
            return Vec3::NEG_Z;
        }
        let [forward, right, up] = self.axes();
        Vec3::new(right.y, up.y, forward.y) * (-NEAR / self.eye.y)
    }

    pub fn clip_from_view(&self) -> Mat4 {
        let Vec2 { x, y } = self.half_field.recip();
        let middle = self.off_axis / self.half_field;
        Mat4::from_cols(x * Vec4::X, y * Vec4::Y, Vec4::new(middle.x, middle.y, 0.0, -1.0), NEAR * Vec4::Z)
    }
}

impl ViewUniform {
    /// `tile` : où la vue se dessine. `stretch` : ce que subissent les bras dans son repère. `shadows` : la part de la carte
    /// des ombres qui lui revient, une fois le soleil placé.
    pub fn new(camera: &Camera, tile: Tile, look: &Look, stretch: Mat4, shadows: Shadows) -> Self {
        let clip_from_view = camera.clip_from_view();
        let view_from_world = camera.view_from_world();
        let [forward, right, up] = camera.axes();
        let (across, down) = (right * 2.0 / tile.width as f32, up * -2.0 / tile.height as f32);
        let toward_sun = look.toward_sun.normalize_or(Vec3::Y);
        // Du dessous vient ce que le sol renvoie du soleil et du ciel, et un peu de ce que renvoient les alentours.
        let ground = (look.ground.light + look.ground.dark) / 2.0;
        let below = ground * (look.sun * toward_sun.y.max(0.0) + look.ambient) + 0.25 * look.ambient;
        Self {
            clip_from_world: clip_from_view * view_from_world,
            clip_from_hands: clip_from_view * stretch * view_from_world,
            shadow_from_world: shadows.from_world,
            shadow_bounds: shadows.bounds,
            first_ray: forward - right + up - across * tile.x as f32 - down * tile.y as f32,
            shadow_cell: shadows.cell,
            across,
            fog: look.fog,
            down,
            exposure: look.exposure,
            ground_depth: camera.depth_of_ground().extend(0.0),
            eye: camera.eye.extend(0.0),
            toward_sun: toward_sun.extend(0.0),
            sun: look.sun.extend(0.0),
            zenith: look.zenith.extend(0.0),
            horizon: look.horizon.extend(0.0),
            ambient_above: look.ambient.extend(0.0),
            ambient_below: below.extend(0.0),
            ground_light: look.ground.light.extend(0.0),
            ground_dark: look.ground.dark.extend(0.0),
            ground_lines: look.ground.lines.extend(0.0),
            walls: look.walls.extend(0.0),
        }
    }
}

/// Le monde vu du soleil : la carte des ombres couvre au plus près tout ce qui en porte une.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shadows {
    from_world: Mat4,
    /// Un coin et le coin opposé de sa part de la carte, de 0 à 1.
    bounds: Vec4,
    /// Côté d'une case, en mètres.
    cell: f32,
}

/// Une boule qui contient quelque chose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ball {
    pub center: Vec3,
    pub radius: f32,
}

impl Ball {
    /// Une boule qui contient celle-ci et son ombre sur le sol.
    pub fn with_shadow(&self, toward_sun: Vec3) -> Self {
        let toward_sun = toward_sun.normalize_or(Vec3::Y);
        let height = toward_sun.y.max(0.05);
        let half_way = -toward_sun * self.center.y.max(0.0) / height / 2.0;
        Self { center: self.center + half_way, radius: half_way.length() + self.radius / height }
    }
}

/// Cases laissées libres au bord de chaque part, pour que le flou d'une ombre ne lise pas celle d'à côté.
const MARGIN: f32 = 4.0;

impl Shadows {
    /// `casters` : ce qui porte une ombre. `tile` : la part de la carte, qui fait `map` cases.
    pub fn fit(toward_sun: Vec3, casters: &[Ball], tile: Tile, map: [u32; 2]) -> Self {
        let sun = Self::sun_axes(toward_sun);
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for ball in casters {
            let center = sun * ball.center;
            low = low.min(center - ball.radius);
            high = high.max(center + ball.radius);
        }
        if casters.is_empty() {
            (low, high) = (Vec3::ZERO, Vec3::ONE);
        }
        let map = Vec2::new(map[0] as f32, map[1] as f32);
        let (corner, size) =
            (Vec2::new(tile.x as f32, tile.y as f32), Vec2::new(tile.width as f32, tile.height as f32));
        // Des cases carrées, aussi petites que possible.
        let covered = (high - low).truncate();
        let cell = (covered / (size - 2.0 * MARGIN)).max_element();
        let middle = (low + high).truncate() / 2.0;
        // Du repère du soleil (X et Y en travers, Z vers lui) à la carte : une case par `cell` mètres, Y vers le bas.
        let scale = Vec2::new(1.0, -1.0) / (cell * map);
        let offset = (corner + size / 2.0) / map - middle * scale;
        let depth = (high.z - low.z).max(1e-3);
        let to_map = Mat4::from_cols(
            Vec4::X * scale.x,
            Vec4::Y * scale.y,
            Vec4::Z * (-1.0 / depth),
            Vec4::new(offset.x, offset.y, high.z / depth, 1.0),
        );
        let inset = MARGIN / 2.0;
        let (first, last) = ((corner + inset) / map, (corner + size - inset) / map);
        Self { from_world: to_map * Mat4::from_quat(sun), bounds: Vec4::new(first.x, first.y, last.x, last.y), cell }
    }

    /// Tourne le monde pour que le soleil soit vers +Z, et l'horizontale vers +X.
    fn sun_axes(toward_sun: Vec3) -> Quat {
        let toward_sun = toward_sun.normalize_or(Vec3::Y);
        // Les terrains s'étendent de gauche à droite : cet axe reste dans la longueur de la carte.
        let across = Vec3::X.reject_from_normalized(toward_sun).normalize_or(Vec3::Z);
        let up = toward_sun.cross(across);
        Quat::from_mat3(&glam::Mat3::from_cols(across, up, toward_sun)).inverse()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use glam::EulerRot;

    use super::*;

    fn camera(yaw: f32, pitch: f32) -> Camera {
        let rotation = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0);
        let half_field = Vec2::new(16.0 / 9.0, 1.0) * 0.767;
        Camera { eye: Vec3::new(1.0, 1.65, 2.0), rotation, half_field, off_axis: Vec2::ZERO }
    }

    /// Des directions réparties dans tous les sens.
    fn directions() -> impl Iterator<Item = Vec3> {
        (0..200).map(|index| {
            let height = 1.0 - (index as f32 + 0.5) / 100.0;
            let (sin, cos) = (index as f32 * 2.4).sin_cos();
            let flat = (1.0 - height * height).sqrt();
            Vec3::new(flat * cos, height, flat * sin)
        })
    }

    #[test]
    fn nothing_on_screen_is_left_out() {
        let (mut on_screen, mut left_out) = (0, 0);
        for turn in 0..40 {
            let camera = camera(turn as f32 / 40.0 * TAU, 0.3 * (turn as f32).sin());
            // L'écran entier, puis des morceaux d'un écran plus grand.
            let camera = Camera { off_axis: Vec2::from_angle(turn as f32) * 0.4 * (turn % 4) as f32, ..camera };
            for place in directions().map(|direction| camera.eye + direction * 6.0) {
                let ball = Ball { center: place, radius: 1.35 };
                let clip = camera.clip_from_view() * camera.view_from_world();
                let shown = directions().any(|direction| {
                    let point = clip * (ball.center + direction * ball.radius).extend(1.0);
                    point.w > NEAR && point.x.abs() <= point.w && point.y.abs() <= point.w
                });
                assert!(camera.sees(&ball) || !shown, "{place} se voit");
                on_screen += usize::from(shown);
                left_out += usize::from(!camera.sees(&ball));
            }
        }
        assert!(on_screen > 1000 && left_out > 4000, "{on_screen} à l'écran, {left_out} écartées");
    }

    /// Tout ce qui porte une ombre tient dans la part de la carte qui lui revient, et ce qui est plus près du soleil passe
    /// devant.
    #[test]
    fn the_shadow_map_holds_everything_that_casts_one() {
        let toward_sun = Vec3::new(0.5, 0.9, 0.8);
        let casters = [Vec3::new(-28.0, 1.0, -12.0), Vec3::new(28.0, 1.0, -12.0), Vec3::new(3.0, 0.1, -6.0)];
        let casters = casters.map(|center| Ball { center, radius: 1.35 });
        let tile = Tile { x: 512, y: 256, width: 1024, height: 256 };
        let shadows = Shadows::fit(toward_sun, &casters, tile, [2048, 1024]);
        for ball in &casters {
            for direction in directions() {
                let place = shadows.from_world.transform_point3(ball.center + direction * ball.radius);
                assert!((0.25..0.75).contains(&place.x) && (0.25..0.5).contains(&place.y), "{place}");
                assert!((-1e-4..1.0001).contains(&place.z), "{place}");
            }
            let depth = |point| shadows.from_world.transform_point3(point).z;
            assert!(depth(ball.center + toward_sun) < depth(ball.center));
        }
    }
}
