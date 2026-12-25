//! Le catalogue : les personnages, les armes, et tout ce qu'il faut savoir pour les dessiner et les animer.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::Error;

const FILE_NAME: &str = "catalog.json";

/// Le contenu de `catalog.json`, écrit par [`fetch`](crate::fetch) à partir des pages du site.
///
/// Les fichiers cités (modèles, textures) sont relatifs à son dossier : voir [`Catalog::path`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    #[serde(skip)]
    dir: PathBuf,
    /// Par identifiant (`jett`).
    pub agents: BTreeMap<String, Agent>,
    /// Par identifiant (`golden-gun`).
    pub weapons: BTreeMap<String, Weapon>,
    /// Les matières, que les modèles se partagent, par nom.
    pub materials: BTreeMap<String, Material>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub name: String,
    /// Debout, les pieds en y = 0, face à +Z.
    pub body: Model,
    /// Clip de `body` qui tient la pose neutre, bras écartés : celle dont [`Catalog::shape`] donne la forme.
    pub neutral: String,
    /// Ce qu'il fait dans la vitrine.
    pub idle: Loop,
    /// Ses bras à la première personne (voir [`first_person`]).
    pub arms: Model,
}

/// Un clip du modèle, joué en boucle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loop {
    pub clip: String,
    /// Seconde à laquelle il reprend. Ce qui précède est une entrée en scène.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Weapon {
    pub name: String,
    /// Canon vers −X, dessus vers +Y.
    pub model: Model,
    pub ground: Ground,
    /// Ce qu'il faut pour la tenir. Absent : elle ne fait que se poser au sol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Held>,
}

/// Un fichier GLB, et ce qu'on en dessine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub file: String,
    /// Nœud sous lequel se trouvent les os. Leurs noms y sont uniques ; ils ne le sont pas dans tout le fichier, où une
    /// lunette ou un silencieux ont leur propre squelette.
    pub skeleton: String,
    /// Les morceaux à dessiner. Le reste du fichier ne se montre jamais.
    pub parts: Vec<Part>,
    /// Les nœuds à accrocher à un os avant de dessiner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

/// Une primitive d'un maillage du fichier GLB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub mesh: usize,
    pub primitive: usize,
    /// Clé de [`Catalog::materials`].
    pub material: String,
    /// Pièce de rechange (second chargeur, cartouches) : ne se voit que dans la main, pendant les gestes qui la montrent
    /// ([`Motion::spares`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub spare: bool,
}

/// Un nœud à détacher de sa place pour le mettre sous un os du squelette principal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub node: String,
    pub bone: String,
    /// Sa position dans le repère de l'os, qui remplace celle qu'il avait dans le fichier.
    #[serde(flatten)]
    pub placement: Placement,
}

/// La position d'un objet dans le repère de son parent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Placement {
    #[serde(skip_serializing_if = "is_origin")]
    pub translation: Vec3,
    #[serde(skip_serializing_if = "is_identity")]
    pub rotation: Quat,
    #[serde(skip_serializing_if = "is_one")]
    pub scale: Vec3,
}

/// Une arme posée au sol : la pose de son squelette, puis sa position au-dessus d'un sol en y = 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ground {
    /// Clip de son propre fichier, dont la première image donne la pose. Absent : celle du fichier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<String>,
    /// Une arme qui se tient est couchée sur le côté, le canon vers −Z.
    #[serde(flatten)]
    pub placement: Placement,
}

/// Une arme en main.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// Son orientation sur l'os [`first_person::WEAPON_BONE`].
    pub rotation: Quat,
    /// Nœud au bout du canon, ou du silencieux. Absent : ce n'est pas une arme à feu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muzzle: Option<String>,
    /// Coups par seconde.
    pub fire_rate: f32,
    /// Tire tant que le bouton reste enfoncé.
    pub automatic: bool,
    /// Secondes avant de pouvoir s'en servir quand on la sort.
    pub equip_seconds: f32,
    /// Secondes avant de pouvoir tirer de nouveau. Absent : elle ne se recharge pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reload_seconds: Option<f32>,
    /// Joué en boucle quand il ne se passe rien.
    pub idle: Motion,
    pub equip: Motion,
    /// Un coup : le seul geste d'une arme à feu, ou ceux que le couteau enchaîne tour à tour.
    pub fire: Vec<Motion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reload: Option<Motion>,
    pub inspect: Motion,
}

/// Un geste : les bras et l'arme s'animent ensemble.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    /// Sa durée. Un clip plus court garde sa dernière image jusqu'au bout.
    pub seconds: f32,
    pub arms: Clip,
    pub weapon: Clip,
    /// Les pièces de rechange se voient ([`Part::spare`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub spares: bool,
}

/// Une animation d'un fichier GLB. Ses pistes visent des os par leur nom : celles d'un os que le squelette animé n'a pas
/// sont sans objet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub file: String,
    pub name: String,
    /// Vitesse à laquelle le jouer pour qu'il dure ce qu'il doit.
    pub speed: f32,
}

/// De quoi une surface est faite. Les textures se répètent au-delà de leur bord.
///
/// Les teintes et les lumières sont en RVB linéaire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Material {
    /// Une surface opaque.
    #[serde(rename_all = "camelCase")]
    Solid {
        /// Couleur, multipliée par `tint`. Son canal alpha ne compte pas.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default = "white", skip_serializing_if = "is_white")]
        tint: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        normal: Option<String>,
        #[serde(flatten)]
        finish: Finish,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        glow: Option<Glow>,
    },
    /// Une vitre : on voit à travers.
    #[serde(rename_all = "camelCase")]
    Glass {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default = "white", skip_serializing_if = "is_white")]
        tint: [f32; 3],
        /// De 0 à 1.
        opacity: f32,
        #[serde(flatten)]
        finish: Finish,
    },
    /// Un motif (tatouage, broderie) posé exactement sur une autre surface, qu'on voit là où il est transparent.
    #[serde(rename_all = "camelCase")]
    Decal {
        /// Couleur et transparence, à lire avec le **second** jeu de coordonnées ; les autres textures se lisent avec le
        /// premier.
        color: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        normal: Option<String>,
        #[serde(flatten)]
        finish: Finish,
    },
    /// Le voile posé sur les yeux : l'ombre des paupières et un reflet.
    Eye {
        /// Couleur et transparence.
        color: String,
    },
    /// Une surface qui éclaire d'elle-même (points de visée, cœur du spike).
    Light {
        /// Peut dépasser 1.
        color: [f32; 3],
    },
}

/// L'aspect d'une surface : ses valeurs multiplient celles de la texture `orm`, s'il y en a une.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finish {
    /// Occlusion (rouge), rugosité (vert), métal (bleu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orm: Option<String>,
    pub metallic: f32,
    pub roughness: f32,
}

/// La lumière qu'émet une surface ordinaire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Glow {
    pub texture: String,
    /// La texture est une couleur (sRGB) ; sinon, une simple mesure (linéaire).
    pub srgb: bool,
    /// Multiplie la texture. Peut dépasser 1.
    pub color: [f32; 3],
}

/// La vue à la première personne, la même pour tous les bras.
pub mod first_person {
    use glam::Quat;

    /// Os qui porte la caméra : à chaque image, elle suit sa position et son orientation.
    pub const CAMERA_BONE: &str = "Camera";
    /// Orientation, sur cet os, d'une caméra qui regarde vers −Z, le haut vers +Y.
    pub const CAMERA_ROTATION: Quat = Quat::from_xyzw(0.5, -0.5, -0.5, 0.5);
    /// Champ de vision vertical pour lequel les gestes ont été faits, en degrés.
    pub const FIELD_OF_VIEW: f32 = 43.383_07;
    /// Os qui porte l'arme.
    pub const WEAPON_BONE: &str = "R_WeaponMaster";
}

impl Catalog {
    /// Lit le catalogue du dossier `dir`.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, Error> {
        let dir = dir.into();
        let path = dir.join(FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(Error::NoCatalog(dir)),
            Err(source) => return Err(Error::Io { path, source }),
        };
        let mut catalog: Self = serde_json::from_str(&text).map_err(|source| Error::BadCatalog { path, source })?;
        catalog.dir = dir;
        Ok(catalog)
    }

    /// Un catalogue vide, pour un dossier qui n'en a pas encore.
    pub(crate) fn empty(dir: &Path) -> Self {
        Self { dir: dir.to_owned(), ..Self::default() }
    }

    pub(crate) fn save(&self) -> Result<(), Error> {
        let path = self.dir.join(FILE_NAME);
        let json = serde_json::to_string(self).map_err(|source| Error::BadCatalog { path: path.clone(), source })?;
        let mut text = String::new();
        lay_out(&json, 0, &mut text);
        text.push('\n');
        crate::fetch::write_atomically(&path, text.as_bytes())
    }

    /// L'emplacement sur le disque d'un fichier cité par le catalogue.
    pub fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    pub fn agent(&self, id: &str) -> Result<&Agent, Error> {
        self.agents.get(id).ok_or_else(|| Error::UnknownAgent(id.to_owned()))
    }

    /// Tous les modèles : les corps, les bras, les armes.
    pub fn models(&self) -> impl Iterator<Item = &Model> {
        let agents = self.agents.values().flat_map(|agent| [&agent.body, &agent.arms]);
        agents.chain(self.weapons.values().map(|weapon| &weapon.model))
    }

    /// Tous les fichiers cités.
    pub fn files(&self) -> BTreeSet<&str> {
        let motions = self.weapons.values().filter_map(|weapon| weapon.held.as_ref()).flat_map(Held::motions);
        let clips = motions.flat_map(|motion| [motion.arms.file.as_str(), motion.weapon.file.as_str()]);
        let textures = self.materials.values().flat_map(Material::textures);
        self.models().map(|model| model.file.as_str()).chain(clips).chain(textures).collect()
    }
}

impl Held {
    /// Tous ses gestes.
    pub fn motions(&self) -> impl Iterator<Item = &Motion> {
        [&self.idle, &self.equip, &self.inspect].into_iter().chain(&self.fire).chain(&self.reload)
    }
}

impl Material {
    /// Les textures qu'elle cite.
    pub fn textures(&self) -> Vec<&str> {
        let files = match self {
            Self::Solid { color, normal, finish, glow, .. } => {
                vec![color.as_ref(), normal.as_ref(), finish.orm.as_ref(), glow.as_ref().map(|glow| &glow.texture)]
            }
            Self::Glass { color, finish, .. } => vec![color.as_ref(), finish.orm.as_ref()],
            Self::Decal { color, normal, finish } => vec![Some(color), normal.as_ref(), finish.orm.as_ref()],
            Self::Eye { color } => vec![Some(color)],
            Self::Light { .. } => Vec::new(),
        };
        files.into_iter().flatten().map(String::as_str).collect()
    }

    /// Un calque : posé sur une surface déjà dessinée, il n'ajoute rien à la forme.
    pub fn is_overlay(&self) -> bool {
        matches!(self, Self::Decal { .. } | Self::Eye { .. })
    }
}

/// L'aspect que le fichier GLB donne lui-même à une surface.
impl From<&gltf::Material<'_>> for Material {
    fn from(material: &gltf::Material) -> Self {
        let look = material.pbr_metallic_roughness();
        let [red, green, blue, _] = look.base_color_factor();
        let finish = Finish { orm: None, metallic: look.metallic_factor(), roughness: look.roughness_factor() };
        Self::Solid { color: None, tint: [red, green, blue], normal: None, finish, glow: None }
    }
}

impl Placement {
    pub fn affine(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

impl Default for Placement {
    fn default() -> Self {
        Self { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE }
    }
}

/// Met en page un JSON compact : ce qui tient sur une ligne y reste, le reste se déplie. Le fichier se lit, et une
/// arme de plus n'y ajoute que quelques lignes.
fn lay_out(json: &str, indent: usize, text: &mut String) {
    let is_nested = json.starts_with(['{', '[']);
    if !is_nested || indent + json.len() <= 140 {
        text.push_str(json);
        return;
    }
    let (open, close) = (&json[..1], &json[json.len() - 1..]);
    text.push_str(open);
    for (index, item) in items(&json[1..json.len() - 1]).into_iter().enumerate() {
        text.push_str(if index == 0 { "\n" } else { ",\n" });
        text.extend(std::iter::repeat_n(' ', indent + 2));
        let value = if open == "{" { item.find("\":").map_or(0, |quote| quote + 2) } else { 0 };
        text.push_str(&item[..value]);
        if value > 0 {
            text.push(' ');
        }
        lay_out(&item[value..], indent + 2, text);
    }
    text.push('\n');
    text.extend(std::iter::repeat_n(' ', indent));
    text.push_str(close);
}

/// Les éléments d'une liste ou d'un objet JSON, sans ce qui les entoure.
fn items(content: &str) -> Vec<&str> {
    let (mut depth, mut in_text, mut escaped) = (0, false, false);
    let separators = move |character: char| {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => in_text = !in_text,
            '{' | '[' if !in_text => depth += 1,
            '}' | ']' if !in_text => depth -= 1,
            _ => {}
        }
        character == ',' && depth == 0 && !in_text
    };
    content.split(separators).collect()
}

fn is_false(value: &bool) -> bool {
    !value
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_origin(translation: &Vec3) -> bool {
    *translation == Vec3::ZERO
}

fn is_identity(rotation: &Quat) -> bool {
    *rotation == Quat::IDENTITY
}

fn is_one(scale: &Vec3) -> bool {
    *scale == Vec3::ONE
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

fn is_white(color: &[f32; 3]) -> bool {
    *color == white()
}
