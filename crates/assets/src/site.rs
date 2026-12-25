//! Les pages de kingdomarchives.com, telles qu'elles sont.
//!
//! La page d'un modèle porte sa description complète, que la visionneuse du site lit : des objets JSON écrits dans un
//! script, sous la forme `const MODEL_JSON = JSON.parse('…')`. Une page de bras (`jett-fp?held=vandal`) décrit en plus
//! l'arme tenue et les gestes qui vont avec.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Reason;

/// La liste des modèles du site.
#[derive(Debug, PartialEq)]
pub(crate) struct Index {
    pub agents: Vec<Listed>,
    /// Les bras à la première personne.
    pub arms: Vec<Listed>,
    pub weapons: Vec<Listed>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Listed {
    /// Son nom dans l'adresse de sa page.
    pub slug: String,
    pub name: String,
}

impl Index {
    pub fn parse(html: &str) -> Result<Self, Reason> {
        let section = |id: &str| {
            section(html, id).ok_or_else(|| format!("la page n'a plus la forme attendue : pas de section « {id} »"))
        };
        Ok(Self {
            agents: section("agents - character select")?,
            arms: section("agents - first person")?,
            weapons: section("weapons")?,
        })
    }
}

/// Les modèles d'une section de la liste, qui va jusqu'au début de la suivante.
fn section(html: &str, id: &str) -> Option<Vec<Listed>> {
    let (_, rest) = html.split_once(&format!(" id=\"{id}\""))?;
    let content = rest.split(" id=\"").next()?;
    let listed = content.split("href=\"/modelviewer/").skip(1).map(|link| {
        let slug = link.split('"').next()?;
        let (_, caption) = link.split_once("<figcaption")?;
        let name = caption.split_once('>')?.1.split('<').next()?;
        Some(Listed { slug: slug.to_owned(), name: name.trim().to_owned() })
    });
    listed.collect::<Option<Vec<_>>>().filter(|listed| !listed.is_empty())
}

/// La page d'un modèle.
#[derive(Debug)]
pub(crate) struct Page {
    pub model: Sheet,
    /// L'arme tenue, sur une page de bras.
    pub held: Option<Sheet>,
    /// Les gestes des bras avec cette arme.
    pub gestures: Vec<ClipSheet>,
    /// Le code des matières que le site dessine à sa façon.
    pub shaders: BTreeMap<String, Shader>,
}

impl Page {
    pub fn parse(html: &str) -> Result<Self, Reason> {
        #[derive(Default, Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Gestures {
            animations: Vec<ClipSheet>,
        }
        Ok(Self {
            model: constant(html, "MODEL_JSON")?.ok_or("la page ne décrit aucun modèle")?,
            held: constant(html, "MODEL_HELD_JSON")?,
            gestures: constant::<Gestures>(html, "WEAPONS_ANIMS_JSON")?.unwrap_or_default().animations,
            shaders: constant(html, "CUSTOM_SHADERS")?.unwrap_or_default(),
        })
    }

    /// La même page, sans l'arme qu'elle met dans les mains.
    pub fn empty_handed(self) -> Self {
        Self { held: None, gestures: Vec::new(), ..self }
    }

    /// L'arme de la page : celle que les bras tiennent, sinon le modèle lui-même.
    pub fn weapon(&self) -> &Sheet {
        self.held.as_ref().unwrap_or(&self.model)
    }
}

/// La description d'un modèle.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Sheet {
    pub model: File,
    pub settings: Settings,
    #[serde(default)]
    pub materials: Vec<MaterialSheet>,
    #[serde(default)]
    pub animations: Vec<ClipSheet>,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    #[serde(default)]
    pub keybinds: Vec<Keybind>,
    /// Les objets qu'on ne voit que dans la main.
    #[serde(default, rename = "FPExclusiveObjects")]
    pub spares: Vec<String>,
    /// Les effets, que la pose de repos ne montre pas.
    #[serde(default, rename = "VFXModels")]
    pub effects: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct File {
    pub path: String,
    pub name: String,
    /// Quand le fichier contient plusieurs modèles, celui qui se montre.
    pub default: Option<String>,
    /// Matière dont un des usages, le `special_material_index`-ième à partir de zéro, est un motif et non une surface.
    pub special_material: Option<String>,
    pub special_material_index: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Settings {
    /// Coups par seconde.
    pub fire_rate: Option<f32>,
    /// Secondes.
    pub reload_length: Option<f32>,
    pub equip_length: Option<f32>,
    #[serde(default)]
    pub automatic_weapon: bool,
    #[serde(rename = "FP")]
    pub first_person: Option<FirstPerson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct FirstPerson {
    pub rotation: Option<Xyz>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MaterialSheet {
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    /// Couleur.
    #[serde(rename = "DF")]
    pub diffuse: Option<String>,
    /// Occlusion, rugosité, métal.
    #[serde(rename = "ORM")]
    pub orm: Option<String>,
    /// Lumière émise.
    #[serde(rename = "EM")]
    pub emission: Option<String>,
    #[serde(rename = "NM")]
    pub normal: Option<String>,
    /// Couleur et transparence du motif, quand la matière en porte un.
    #[serde(rename = "DecalDF")]
    pub decal: Option<String>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub opacity: Option<f32>,
    pub color: Option<Rgb>,
    pub emissive: Option<Emissive>,
    pub emissive_intensity: Option<f32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Emissive {
    pub color: Option<Rgb>,
    pub intensity: Option<f32>,
    pub color_space: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ClipSheet {
    pub name: String,
    /// Ce que la visionneuse affiche : « Fire », « Character Select Idle »…
    #[serde(rename = "Translatable")]
    pub label: String,
    /// Dossier et nom du fichier GLB, sans extension, quand le clip n'est pas dans celui du modèle.
    pub path: Option<String>,
    pub file: Option<String>,
    /// Durée voulue, en secondes.
    pub sequence_length: Option<f32>,
    /// Le clip de l'arme qui va avec ce geste des bras.
    pub weapon_anim_name: Option<String>,
    #[serde(default)]
    pub is_held_default: bool,
    #[serde(default, rename = "HideFPExclusive")]
    pub hides_spares: bool,
}

/// Un objet du modèle fixé à un os.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Constraint {
    #[serde(rename = "Type")]
    pub kind: String,
    pub bone: String,
    pub source_object: String,
    pub target_object: String,
    pub offset: Xyz,
    /// En degrés, autour de X, puis du nouvel Y, puis du nouveau Z.
    pub rotation: Xyz,
    pub scale: Option<Xyz>,
}

/// Ce que fait une touche ou un clic.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Keybind {
    #[serde(rename = "Type")]
    pub kind: String,
    pub animation: Option<String>,
    #[serde(default)]
    pub sequence: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Shader {
    pub fragment: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Xyz {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// L'objet JSON d'une ligne `const NAME = JSON.parse('…');`, si la page en a une.
fn constant<T: DeserializeOwned>(html: &str, name: &str) -> Result<Option<T>, Reason> {
    let Some((_, rest)) = html.split_once(&format!("const {name} = JSON.parse('")) else { return Ok(None) };
    let literal = rest.split("')").next().unwrap_or(rest);
    let value = serde_json::from_str(&unescape(literal));
    Ok(Some(value.map_err(|error| format!("la page n'a plus la forme attendue : {name} est illisible ({error})"))?))
}

/// Le texte que vaut une chaîne JavaScript. Les moitiés de caractère (`\ud83d`) restent telles quelles : le JSON qu'elle
/// contient les assemble lui-même.
fn unescape(literal: &str) -> String {
    let mut text = String::with_capacity(literal.len());
    let mut rest = literal;
    while let Some((plain, escaped)) = rest.split_once('\\') {
        text.push_str(plain);
        if let Some(hexadecimal) = escaped.strip_prefix('u').and_then(|digits| digits.get(..4)) {
            match u32::from_str_radix(hexadecimal, 16).ok().and_then(char::from_u32) {
                Some(character) => text.push(character),
                None => text.extend(["\\u", hexadecimal]),
            }
            rest = &escaped[5..];
            continue;
        }
        let mut characters = escaped.chars();
        match characters.next() {
            Some('n') => text.push('\n'),
            Some('r') => text.push('\r'),
            Some('t') => text.push('\t'),
            Some(other) => text.push(other),
            None => {}
        }
        rest = characters.as_str();
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des extraits des vraies pages, pris le 25 décembre 2026.
    macro_rules! recorded {
        ($page:literal) => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages/", $page, ".html"))
        };
    }

    #[test]
    fn the_index_lists_agents_arms_and_weapons() {
        let index = Index::parse(recorded!("models")).unwrap();
        let slugs = |listed: &[Listed]| listed.iter().map(|listed| listed.slug.clone()).collect::<Vec<_>>();
        assert_eq!(slugs(&index.agents), ["astra", "omen", "veto"]);
        assert_eq!(slugs(&index.arms), ["astra-fp", "omen-fp", "veto-fp", "veto-fp-ult"]);
        assert_eq!(slugs(&index.weapons), ["spike", "vandal"]);
        assert_eq!(index.arms[3].name, "Veto (Ulting)");
    }

    #[test]
    fn a_page_that_changed_says_what_is_missing() {
        let error = Index::parse("<html></html>").unwrap_err();
        assert!(error.to_string().contains("agents - character select"), "{error}");
        assert!(Page::parse("<html></html>").is_err());
        assert!(Page::parse(r"const MODEL_JSON = JSON.parse('{\u0022Model\u0022:3}');").is_err());
    }

    #[test]
    fn a_page_with_two_bodies_says_which_one_shows() {
        let page = Page::parse(recorded!("veto")).unwrap();
        assert_eq!(page.model.model.path, "../uploads/models/agents/veto/");
        assert_eq!(page.model.model.default.as_deref(), Some("CS_Pine_S0_Skelmeshao"));
        assert_eq!(page.model.materials[0].emissive.as_ref().unwrap().intensity, Some(5.0));
        assert!(page.held.is_none() && page.gestures.is_empty());
    }

    #[test]
    fn a_page_of_arms_describes_the_weapon_they_hold() {
        let page = Page::parse(recorded!("astra-fp_held_vandal")).unwrap();
        let vandal = page.weapon();
        assert_eq!(vandal.model.name, "vandal.glb");
        assert_eq!((vandal.settings.fire_rate, vandal.settings.automatic_weapon), (Some(9.75), true));
        assert_eq!(vandal.spares, ["GN_AK_ExtraMagazine_S0_Staticmeshmo"]);
        assert_eq!(vandal.constraints.len(), 4);
        let reload = page.gestures.iter().find(|clip| clip.label == "Reload").unwrap();
        assert_eq!(reload.weapon_anim_name.as_deref(), Some("GN_Core_AK_S0_Reload"));
        assert_eq!(page.empty_handed().weapon().model.name, "astra_fp.glb");
    }

    #[test]
    fn a_page_carries_the_code_of_its_own_materials() {
        let page = Page::parse(recorded!("spike")).unwrap();
        assert!(page.shaders["Bomb_S0_Temp_Core_Emissive"].fragment.contains("vec4(0.4078, 0.9294, 1.0, 1.0)"));
        assert_eq!(page.model.effects.len(), 2);
    }

    #[test]
    fn a_javascript_text_is_read_as_the_browser_does() {
        assert_eq!(unescape(r"\u0022Kay\\\/O\u0022"), r#""Kay\/O""#);
        assert_eq!(unescape(r"un\nautre\ttemps"), "un\nautre\ttemps");
        assert_eq!(unescape(r"\ud83d\ude00"), r"\ud83d\ude00");
        assert_eq!(unescape("coupé \\"), "coupé ");
    }
}
