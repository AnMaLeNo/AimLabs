//! Une image reçue du jeu, et les angles qu'elle permet de mesurer.

use aimlabs_core::bot::{ImageGeometry, Truth};
use aimlabs_core::view::{VERTICAL_FOV_DEGREES, View, angles_of};
use glam::Vec3;

use crate::buffers::Buffer;
use crate::wire::FrameHeader;

/// Une image du jeu.
///
/// Un point de l'image se donne en pixels depuis son coin supérieur gauche : le centre du premier pixel est en
/// (0,5 ; 0,5), et le réticule en [`Frame::center`].
pub struct Frame {
    pub(crate) header: FrameHeader,
    pub(crate) truth: Option<Truth>,
    pub(crate) pixels: Buffer,
}

impl Frame {
    /// Une image fabriquée, sans jeu : de quoi essayer une détection dans un test, ou sur une capture.
    ///
    /// # Panics
    /// S'il n'y a pas trois octets par pixel.
    pub fn new(image: ImageGeometry, view: Angles, pixels: Vec<u8>) -> Self {
        assert_eq!(pixels.len(), 3 * image.width as usize * image.height as usize, "il faut trois octets par pixel");
        let header = FrameHeader {
            width: image.width as u16,
            height: image.height as u16,
            focal: image.focal,
            armed: true,
            ready: true,
            yaw: view.yaw,
            pitch: view.pitch,
            ..FrameHeader::default()
        };
        Self { header, truth: None, pixels: pixels.into() }
    }

    /// Son numéro : il croît, avec des trous là où des images ont été sautées.
    pub fn id(&self) -> u64 {
        self.header.id
    }

    /// L'instant de ce qu'elle montre, en secondes, à l'horloge du jeu : elle repart de zéro quand on le relance.
    pub fn time(&self) -> f64 {
        self.header.time_us as f64 * 1e-6
    }

    /// L'assistance est armée : sinon, le jeu ignore les commandes.
    pub fn armed(&self) -> bool {
        self.header.armed
    }

    /// L'arme est prête : pendant qu'elle se réarme ou se recharge, le jeu oublie ce qu'on lui demande de tirer.
    pub fn ready(&self) -> bool {
        self.header.ready
    }

    pub fn width(&self) -> u32 {
        self.header.width.into()
    }

    pub fn height(&self) -> u32 {
        self.header.height.into()
    }

    /// Les pixels, ligne par ligne depuis le haut : trois octets chacun, rouge, vert, bleu.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Les lignes de l'image depuis le haut, trois octets par pixel.
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = &[u8]> + ExactSizeIterator {
        self.pixels.chunks_exact(3 * usize::from(self.header.width).max(1))
    }

    /// Le rouge, le vert et le bleu du pixel de la colonne `x` et de la ligne `y`.
    ///
    /// # Panics
    /// Si ce pixel n'est pas dans l'image.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        assert!(x < self.width() && y < self.height(), "le pixel ({x}, {y}) n'est pas dans l'image");
        let start = 3 * (y as usize * self.width() as usize + x as usize);
        [self.pixels[start], self.pixels[start + 1], self.pixels[start + 2]]
    }

    /// Le point de l'image où est le réticule.
    pub fn center(&self) -> [f32; 2] {
        self.viewpoint().center()
    }

    /// Focale de l'image, en pixels : un point à `x` pixels du centre est à `atan(x / focale)` de l'axe.
    pub fn focal(&self) -> f32 {
        self.header.focal
    }

    pub fn geometry(&self) -> ImageGeometry {
        ImageGeometry { width: self.width(), height: self.height(), focal: self.focal() }
    }

    /// Lacet de la vue, en degrés, positif vers la gauche.
    pub fn yaw(&self) -> f32 {
        self.header.yaw
    }

    /// Tangage de la vue, en degrés, positif vers le haut.
    pub fn pitch(&self) -> f32 {
        self.header.pitch
    }

    /// Là où pointe le réticule.
    pub fn aim(&self) -> Angles {
        Angles { yaw: self.yaw(), pitch: self.pitch() }
    }

    /// D'où elle est vue : de quoi passer d'un de ses points à une direction dans le monde, sans garder ses pixels.
    pub fn viewpoint(&self) -> Viewpoint {
        Viewpoint { image: self.geometry(), aim: self.aim() }
    }

    /// Voir [`Viewpoint::direction`].
    pub fn direction(&self, x: f32, y: f32) -> Angles {
        self.viewpoint().direction(x, y)
    }

    /// Voir [`Viewpoint::locate`].
    pub fn locate(&self, direction: Angles) -> Option<[f32; 2]> {
        self.viewpoint().locate(direction)
    }

    /// Où sont les cibles, si les règles permettent de le savoir.
    pub fn truth(&self) -> Option<&Truth> {
        self.truth.as_ref()
    }

    /// Le jeu dit qu'une cible est sous le réticule. Toujours faux quand les règles ne donnent pas la vérité.
    pub fn on_target(&self) -> bool {
        self.truth.as_ref().is_some_and(|truth| truth.on_target.is_some())
    }
}

/// D'où une image est vue : sa géométrie, et là où pointait le réticule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewpoint {
    pub image: ImageGeometry,
    pub aim: Angles,
}

impl Viewpoint {
    /// Le point de l'image où est le réticule.
    pub fn center(&self) -> [f32; 2] {
        [self.image.width as f32 / 2.0, self.image.height as f32 / 2.0]
    }

    /// Ce que couvre un pixel au milieu de l'image, en degrés.
    pub fn degrees_per_pixel(&self) -> f32 {
        1.0f32.atan2(self.image.focal).to_degrees()
    }

    /// La direction, dans le monde, de ce que l'image montre en ce point. Elle ne dépend pas de la rotation de la vue :
    /// d'une image à l'autre, elle ne change que si la cible bouge (ou si le joueur se déplace).
    pub fn direction(&self, x: f32, y: f32) -> Angles {
        let (yaw, pitch) = angles_of(self.aim.view().rotation() * self.image.direction(x, y));
        Angles { yaw: yaw.to_degrees(), pitch: pitch.to_degrees() }
    }

    /// Le point de l'image qui montre cette direction du monde, l'inverse de [`Viewpoint::direction`]. Il peut être hors de
    /// l'image ; `None` si la direction est derrière le joueur.
    pub fn locate(&self, direction: Angles) -> Option<[f32; 2]> {
        let seen = self.aim.view().rotation().inverse() * direction.view().forward();
        (seen.z < 0.0).then(|| self.image.project(seen).into())
    }
}

/// Une direction dans le monde, en degrés : `yaw` croît vers la gauche, `pitch` vers le haut. Deux directions se comparent
/// par [`turn_to`](Self::turn_to), jamais par leurs lacets : 181° et −179° sont la même.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Angles {
    pub yaw: f32,
    pub pitch: f32,
}

impl Angles {
    /// De combien tourner pour passer de cette direction à l'autre, en degrés vers la droite et vers le haut : ce
    /// qu'attend [`Game::turn`](crate::Game::turn). Divisé par le temps entre deux images, c'est une vitesse.
    pub fn turn_to(self, other: Self) -> [f32; 2] {
        let right = (self.yaw - other.yaw + 180.0).rem_euclid(360.0) - 180.0;
        [right, other.pitch - self.pitch]
    }

    /// Une vue qui regarde par là, l'œil à l'origine.
    pub fn view(self) -> View {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        View { eye: Vec3::ZERO, yaw, pitch, vertical_fov: VERTICAL_FOV_DEGREES.to_radians() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(yaw: f32, pitch: f32) -> Frame {
        let image = ImageGeometry { width: 384, height: 256, focal: 940.0 };
        Frame::new(image, Angles { yaw, pitch }, vec![0; 384 * 256 * 3])
    }

    fn assert_close(left: [f32; 2], right: [f32; 2], within: f32) {
        assert!(left.iter().zip(right).all(|(a, b)| (a - b).abs() < within), "{left:?} au lieu de {right:?}");
    }

    #[test]
    fn the_center_points_where_the_view_points() {
        let frame = frame(30.0, -12.0);
        let [x, y] = frame.center();
        assert_close(frame.aim().turn_to(frame.direction(x, y)), [0.0, 0.0], 1e-4);
    }

    #[test]
    fn a_level_view_follows_the_focal() {
        let frame = frame(0.0, 0.0);
        let [x, y] = frame.center();
        let expected = (100.0f32 / 940.0).atan().to_degrees();
        assert_close(frame.aim().turn_to(frame.direction(x + 100.0, y)), [expected, 0.0], 1e-4);
        assert_close(frame.aim().turn_to(frame.direction(x, y - 100.0)), [0.0, expected], 1e-4);
    }

    #[test]
    fn a_direction_and_its_point_are_inverse() {
        for (yaw, pitch) in [(0.0, 0.0), (170.0, 35.0), (-90.0, -60.0), (720.5, 80.0)] {
            let frame = frame(yaw, pitch);
            for point in [[0.0, 0.0], [384.0, 0.0], [17.5, 201.0], [192.0, 128.0]] {
                let direction = frame.direction(point[0], point[1]);
                assert_close(frame.locate(direction).unwrap(), point, 0.02);
            }
        }
    }

    #[test]
    fn what_stands_still_keeps_its_direction_while_the_view_turns() {
        let target = Angles { yaw: 12.0, pitch: 3.0 };
        for (yaw, pitch) in [(12.0, 3.0), (8.0, -2.0), (20.0, 9.0)] {
            let frame = frame(yaw, pitch);
            let [x, y] = frame.locate(target).unwrap();
            assert_close(target.turn_to(frame.direction(x, y)), [0.0, 0.0], 1e-3);
        }
    }

    #[test]
    fn turning_takes_the_short_way() {
        let before = Angles { yaw: 179.0, pitch: 0.0 };
        assert_close(before.turn_to(Angles { yaw: -179.0, pitch: 5.0 }), [-2.0, 5.0], 1e-3);
    }

    #[test]
    fn what_is_behind_is_not_in_the_image() {
        assert_eq!(frame(0.0, 0.0).locate(Angles { yaw: 180.0, pitch: 0.0 }), None);
    }
}
