//! Les matières : ce que la visionneuse du site fait de chacune, ramené aux quelques sortes du catalogue.

use std::collections::BTreeMap;

use crate::Reason;
use crate::catalog::{Finish, Glow, Material};
use crate::resolve::Source;
use crate::site::{MaterialSheet, Rgb, Shader};

/// Les matières rencontrées en lisant un modèle, et leurs textures.
#[derive(Debug, Default)]
pub(crate) struct Palette {
    /// Par le nom que leur donne le site.
    pub materials: BTreeMap<String, Material>,
    pub textures: Vec<Source>,
    /// Ce que le site dessine d'une façon que nous ne connaissons pas.
    pub remarks: Vec<String>,
}

impl Palette {
    /// Ce que la matière donne à l'écran, ou `None` si elle ne se voit pas. `shaders` est le code de celles que le site
    /// dessine à sa façon.
    pub fn material(
        &mut self,
        sheet: &MaterialSheet,
        shaders: &BTreeMap<String, Shader>,
    ) -> Result<Option<Material>, Reason> {
        let tint = sheet.color.map_or([1.0; 3], channels);
        Ok(Some(match sheet.kind.as_str() {
            "Disabled" => return Ok(None),
            "AgentGlass" | "TejoArmGlass" => Material::Glass {
                color: self.texture(&sheet.diffuse)?,
                tint,
                opacity: sheet.opacity.unwrap_or(1.0),
                finish: self.finish(sheet)?,
            },
            "Eye" => match self.texture(&sheet.diffuse)? {
                Some(color) => Material::Eye { color },
                None => return Ok(None),
            },
            "Tritium" => {
                // Orange, sauf mention contraire.
                let color = sheet.color.map_or([1.5, 0.193_900_55, 0.0], channels);
                Material::Light { color: scaled(color, sheet.emissive_intensity.unwrap_or(2.0)) }
            }
            // Ce que les effets remplacent quand ils se voient : une pièce noire.
            "DisabledOnVFX" => {
                Material::Solid { color: None, tint: [0.0; 3], normal: None, finish: self.finish(sheet)?, glow: None }
            }
            "CustomShader" if let Some(color) = shaders.get(&sheet.name).and_then(flat_color) => {
                Material::Light { color }
            }
            kind => {
                if !["PBR", "SimpleTexture", "GoldenGun"].contains(&kind) {
                    self.remarks.push(format!("matière « {} » d'une sorte inconnue ({kind}), dite opaque", sheet.name));
                }
                Material::Solid {
                    color: self.texture(&sheet.diffuse)?,
                    tint,
                    normal: self.texture(&sheet.normal)?,
                    finish: self.finish(sheet)?,
                    glow: self.glow(sheet)?,
                }
            }
        }))
    }

    /// Le motif qu'une matière pose sur elle-même.
    pub fn decal(&mut self, sheet: &MaterialSheet) -> Result<Option<Material>, Reason> {
        let Some(color) = self.texture(&sheet.decal)? else { return Ok(None) };
        Ok(Some(Material::Decal { color, normal: self.texture(&sheet.normal)?, finish: self.finish(sheet)? }))
    }

    fn finish(&mut self, sheet: &MaterialSheet) -> Result<Finish, Reason> {
        // Sans indication, la visionneuse prend une surface mate et sans métal.
        let (metallic, roughness) = (sheet.metallic.unwrap_or(0.0), sheet.roughness.unwrap_or(1.0));
        Ok(Finish { orm: self.texture(&sheet.orm)?, metallic, roughness })
    }

    /// La page cite presque toujours une texture de lumière ; elle ne se voit que si une couleur va avec.
    fn glow(&mut self, sheet: &MaterialSheet) -> Result<Option<Glow>, Reason> {
        let Some(emissive) = &sheet.emissive else { return Ok(None) };
        let (Some(color), Some(texture)) = (emissive.color, self.texture(&sheet.emission)?) else { return Ok(None) };
        let color = scaled(channels(color), emissive.intensity.unwrap_or(1.0));
        Ok(Some(Glow { texture, srgb: emissive.color_space.as_deref() == Some("sRGB"), color }))
    }

    /// Le fichier où la texture sera rangée.
    fn texture(&mut self, path: &Option<String>) -> Result<Option<String>, Reason> {
        let Some(path) = path else { return Ok(None) };
        let source = Source::texture(path)?;
        let file = source.file.clone();
        self.textures.push(source);
        Ok(Some(file))
    }
}

/// L'aspect que le fichier GLB donne lui-même à une surface, faute de mieux.
pub(super) fn plain(material: &gltf::Material) -> Material {
    let look = material.pbr_metallic_roughness();
    let [red, green, blue, _] = look.base_color_factor();
    let finish = Finish { orm: None, metallic: look.metallic_factor(), roughness: look.roughness_factor() };
    Material::Solid { color: None, tint: [red, green, blue], normal: None, finish, glow: None }
}

fn channels(color: Rgb) -> [f32; 3] {
    [color.r, color.g, color.b]
}

fn scaled(color: [f32; 3], by: f32) -> [f32; 3] {
    color.map(|channel| channel * by)
}

/// La couleur d'un programme de rendu qui peint tout de la même : `gl_FragColor = vec4(0.4078, 0.9294, 1.0, 1.0);`. Elle
/// est écrite telle que l'écran l'affiche, d'où le passage en linéaire.
fn flat_color(shader: &Shader) -> Option<[f32; 3]> {
    let (_, rest) = shader.fragment.split_once("gl_FragColor = vec4(")?;
    let values = rest.split(')').next()?.split(',').map(|value| value.trim().parse::<f32>().ok());
    let [red, green, blue, _] = values.collect::<Option<Vec<_>>>()?.try_into().ok()?;
    let linear = |value: f32| if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    Some([red, green, blue].map(linear))
}
