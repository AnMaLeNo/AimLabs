//! L'image de la partie sur la carte graphique, à la taille réelle de l'écran. La scène y dessine ; le programme de visée
//! et le joueur en reçoivent chacun la sienne.

use aimlabs_scene::CanvasTexture;
use wgpu::{Texture, TextureView};

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenTexture {
    pub texture: Texture,
    /// Ses octets sRGB, tels quels.
    pub bytes: TextureView,
    /// La lumière qu'ils représentent.
    pub light: TextureView,
}

impl From<&CanvasTexture> for ScreenTexture {
    fn from(canvas: &CanvasTexture) -> Self {
        Self { texture: (*canvas.texture).clone(), bytes: (*canvas.bytes).clone(), light: (*canvas.view).clone() }
    }
}

impl ScreenTexture {
    pub fn size(&self) -> [u32; 2] {
        [self.texture.width(), self.texture.height()]
    }
}
