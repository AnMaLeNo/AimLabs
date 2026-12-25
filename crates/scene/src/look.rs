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
    /// Ce que renvoie une surface blanche tournée vers le haut, à l'ombre.
    pub ambient: Vec3,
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
            sun: Vec3::new(2.3, 2.17, 1.98),
            zenith: Vec3::new(0.10, 0.25, 0.62),
            horizon: Vec3::new(0.56, 0.72, 0.90),
            ambient: Vec3::new(0.58, 0.66, 0.80),
            fog: 0.0016,
            exposure: 0.6,
            ground: Ground {
                light: Vec3::new(0.105, 0.112, 0.121),
                dark: Vec3::new(0.077, 0.083, 0.091),
                lines: Vec3::new(0.24, 0.26, 0.29),
            },
            walls: Vec3::new(0.24, 0.26, 0.29),
        }
    }
}
