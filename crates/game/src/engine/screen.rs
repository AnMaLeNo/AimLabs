//! L'image de la partie sur la carte graphique, à la taille réelle de l'écran. La scène y dessine ; le programme de visée
//! et le joueur en reçoivent chacun la sienne.

use wgpu::{
    Device, Extent3d, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
    TextureViewDescriptor,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenTexture {
    pub texture: Texture,
    /// Ses octets sRGB, tels quels.
    pub bytes: TextureView,
    /// La lumière qu'ils représentent : c'est par là que la scène dessine.
    pub light: TextureView,
}

impl ScreenTexture {
    pub const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
    pub const LIGHT_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

    pub fn new(device: &Device, [width, height]: [u32; 2]) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("image de la partie"),
            size: Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: Self::FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            view_formats: &[Self::LIGHT_FORMAT],
        });
        let view = |format| texture.create_view(&TextureViewDescriptor { format: Some(format), ..Default::default() });
        let (bytes, light) = (view(Self::FORMAT), view(Self::LIGHT_FORMAT));
        Self { texture, bytes, light }
    }

    pub fn size(&self) -> [u32; 2] {
        [self.texture.width(), self.texture.height()]
    }
}
