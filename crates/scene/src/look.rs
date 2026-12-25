//! L'aspect du monde : la lumière, le ciel, le brouillard, les teintes du décor. Les valeurs par défaut sont celles du jeu ;
//! le studio en tire d'autres au sort.

use glam::Vec3;

/// Les couleurs et les lumières sont en RVB linéaire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Vers le soleil. Sa longueur ne compte pas.
    pub toward_sun: Vec3,
    /// Ce que renvoie une surface blanche tournée vers le soleil.
    pub sun: Vec3,
    /// Le ciel, au-dessus de la tête et à l'horizon.
    pub zenith: Vec3,
    pub horizon: Vec3,
    /// Part de la lumière du ciel que reçoivent les surfaces ; le ciel lui-même n'en dépend pas.
    pub ambient: f32,
    /// Part du paysage que le brouillard remplace par l'horizon, par mètre.
    pub fog: f32,
    /// Multiplie toutes les lumières avant de les ramener à ce qu'un écran sait montrer.
    pub exposure: f32,
    pub ground: Ground,
    pub walls: Vec3,
}

/// Le sol quadrillé : les cases claires, les sombres, et les lignes entre elles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub light: Vec3,
    pub dark: Vec3,
    pub lines: Vec3,
}

impl Default for Look {
    /// Le soleil est derrière le joueur au départ, haut sur sa droite : il éclaire de face les personnages tournés vers
    /// lui, et leur ombre part derrière eux.
    fn default() -> Self {
        Self {
            toward_sun: Vec3::new(0.55, 0.95, 0.85),
            sun: Vec3::new(2.6, 2.45, 2.2),
            zenith: Vec3::new(0.11, 0.25, 0.60),
            horizon: Vec3::new(0.50, 0.66, 0.86),
            ambient: 1.0,
            fog: 0.0012,
            exposure: 0.6,
            ground: Ground {
                light: Vec3::new(0.082, 0.088, 0.096),
                dark: Vec3::new(0.060, 0.065, 0.072),
                lines: Vec3::new(0.19, 0.21, 0.24),
            },
            walls: Vec3::new(0.26, 0.28, 0.31),
        }
    }
}
