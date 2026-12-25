//! Ce que le site dit d'un modèle, confronté à son fichier GLB et traduit pour le catalogue.
//!
//! La visionneuse du site a ses habitudes : objets montrés sur une page et cachés sur l'autre, matières à part, durées à
//! corriger. Elles s'arrêtent ici ; le catalogue ne garde que ce qu'elles donnent à l'écran.

mod gestures;
mod material;
mod source;

use std::f32::consts::FRAC_PI_2;
use std::path::Path;

use glam::{EulerRot, Quat, Vec3};

use crate::Reason;
use crate::catalog::{Agent, Attachment, Ground, Loop, Model, Part, Placement, Weapon, first_person};
use crate::glb::Glb;
use crate::site::{ClipSheet, Constraint, MaterialSheet, Page, Sheet, Xyz};

pub(crate) use material::Palette;
pub(crate) use source::{Source, agent_models, weapon_models};

/// Breach n'a pas d'attente à lui dans la vitrine, seulement une entrée en scène. Elle finit par une boucle, qui commence
/// à cette seconde.
const BREACH_ENTRANCE: (&str, f32) = ("CS_Breach_S0_CharSelect", 6.25);

/// L'entrée d'un personnage, d'après la page de son corps et celle de ses bras. Ses fichiers GLB sont déjà dans `dir`.
pub(crate) fn agent(name: &str, dir: &Path, [body, arms]: &[Page; 2], palette: &mut Palette) -> Result<Agent, Reason> {
    let glb = open(dir, &body.model)?;
    let labelled = |label: &str| -> Vec<&ClipSheet> {
        body.model.animations.iter().filter(|clip| clip.label.starts_with(label)).collect()
    };
    // Dans sa pose neutre ordinaire, Astra a la capuche levée et les cheveux au travers ; elle la porte baissée.
    let neutral = [labelled("A Pose Hood Off"), labelled("A Pose")].concat();
    let neutral = neutral.first().ok_or("le site ne lui donne pas de pose neutre")?;
    // Quand il a plusieurs attentes, celle qui boucle le dit : une autre peut n'être que ce qui y mène.
    let waits = labelled("Character Select Idle");
    let (idle, from) = match waits.iter().find(|clip| clip.name.contains("Loop")).or(waits.first()) {
        Some(wait) => (wait.name.as_str(), 0.0),
        None if glb.clip(BREACH_ENTRANCE.0).is_ok() => BREACH_ENTRANCE,
        None => (neutral.name.as_str(), 0.0),
    };
    for clip in [neutral.name.as_str(), idle] {
        glb.clip(clip)?;
    }

    let arms_glb = open(dir, &arms.model)?;
    let arms = model(&arms_glb, arms, &arms.model, palette)?;
    for bone in [first_person::CAMERA_BONE, first_person::WEAPON_BONE] {
        arms_glb.bone(&arms.skeleton, bone)?;
    }
    Ok(Agent {
        name: name.to_owned(),
        body: model(&glb, body, &body.model, palette)?,
        neutral: neutral.name.clone(),
        idle: Loop { clip: idle.to_owned(), from },
        arms,
    })
}

/// L'entrée d'une arme. Ses fichiers GLB sont déjà dans `dir`.
pub(crate) fn weapon(name: &str, dir: &Path, page: &Page, palette: &mut Palette) -> Result<Weapon, Reason> {
    let sheet = page.weapon();
    let glb = open(dir, sheet)?;
    let model = model(&glb, page, sheet, palette)?;
    let held = page.held.as_ref().map(|sheet| gestures::held(dir, page, sheet, &glb)).transpose()?;
    let labelled = |label: &str| sheet.animations.iter().find(|clip| clip.label == label);
    // Le site annonce une pose pour chaque arme ; il en manque une dans les fichiers.
    let pose = labelled("Dropped").or(labelled("Idle")).filter(|clip| glb.clip(&clip.name).is_ok());
    let ground = ground(&glb, &model, pose.map(|clip| clip.name.clone()), held.is_some())?;
    Ok(Weapon { name: name.to_owned(), model, ground, held })
}

fn open(dir: &Path, sheet: &Sheet) -> Result<Glb, Reason> {
    Ok(Glb::open(dir.join(Source::model(&sheet.model)?.file))?)
}

/// Le modèle que décrit `sheet`, une des descriptions de `page`.
fn model(glb: &Glb, page: &Page, sheet: &Sheet, palette: &mut Palette) -> Result<Model, Reason> {
    let is_within =
        |node: usize, objects: &[String]| glb.lineage(node).any(|node| objects.contains(&viewer_name(&glb.node(node))));
    let shown = sheet.model.default.as_slice();
    let nodes = glb.roots().flat_map(|root| glb.descendants(root));
    let nodes = nodes.filter(|&node| shown.is_empty() || is_within(node, shown));
    let nodes: Vec<usize> = nodes.filter(|&node| !is_within(node, &sheet.effects)).collect();

    let mut parts = Vec::new();
    let mut drawn = Vec::new();
    let mut special_uses = 0..;
    for (node, mesh) in nodes.iter().filter_map(|&node| Some((node, glb.node(node).mesh()?))) {
        for primitive in mesh.primitives() {
            let name = primitive.material().name().unwrap_or_default();
            let is_special = sheet.model.special_material.as_deref() == Some(name);
            let is_decal = is_special && special_uses.next() == sheet.model.special_material_index;
            let (name, material) = match description(sheet, name) {
                Some(sheet) if is_decal => (format!("{name} (motif)"), palette.decal(sheet)?),
                Some(sheet) => (name.to_owned(), palette.material(sheet, &page.shaders)?),
                None => {
                    palette.remarks.push(format!("matière « {name} » que la page ne décrit pas, laissée telle quelle"));
                    (name.to_owned(), Some(material::plain(&primitive.material())))
                }
            };
            let Some(material) = material else { continue };
            palette.materials.insert(name.clone(), material);
            let spare = is_within(node, &sheet.spares);
            parts.push(Part { mesh: mesh.index(), primitive: primitive.index(), material: name, spare });
            drawn.push(node);
        }
    }

    let skeleton = match sheet.constraints.first() {
        Some(constraint) => named(glb, &constraint.target_object)?.index(),
        None => {
            let mut joints = nodes.iter().filter_map(|&node| glb.node(node).skin()?.joints().next());
            let root = joints.next().and_then(|joint| glb.lineage(joint.index()).last());
            root.ok_or_else(|| glb.bad("il n'a pas de squelette"))?
        }
    };
    let skeleton = glb.node(skeleton).name().unwrap_or_default().to_owned();
    let mut attachments = Vec::new();
    for constraint in &sheet.constraints {
        let node = named(glb, &constraint.source_object)?;
        if glb.descendants(node.index()).iter().any(|node| drawn.contains(node)) {
            glb.bone(&skeleton, &constraint.bone)?;
            attachments.push(attachment(&node, constraint)?);
        }
    }
    Ok(Model { file: Source::model(&sheet.model)?.file, skeleton, parts, attachments })
}

/// Ce que la page dit de la matière `name`. Il arrive qu'elle confonde `TP_Deadeye_S0_Glass_MI` et
/// `CS_Deadeye_S0_Glass_MI`, la même matière vue de loin ou de près.
fn description<'a>(sheet: &'a Sheet, name: &str) -> Option<&'a MaterialSheet> {
    let exact = sheet.materials.iter().find(|sheet| sheet.name == name);
    exact.or_else(|| {
        let (_, body) = name.split_once('_')?;
        sheet.materials.iter().find(|sheet| sheet.name.split_once('_').is_some_and(|(_, other)| other == body))
    })
}

fn attachment(node: &gltf::Node, constraint: &Constraint) -> Result<Attachment, Reason> {
    if constraint.kind != "ObjectToBone" {
        return Err(format!("le site fixe une pièce d'une façon inconnue ({})", constraint.kind).into());
    }
    let vector = |xyz: Xyz| Vec3::new(xyz.x, xyz.y, xyz.z);
    Ok(Attachment {
        node: node.name().unwrap_or_default().to_owned(),
        bone: constraint.bone.clone(),
        placement: Placement {
            translation: vector(constraint.offset),
            rotation: rotation(constraint.rotation),
            scale: constraint.scale.map_or(node.transform().decomposed().2.into(), vector),
        },
    })
}

/// Le nœud que la visionneuse appelle `name`.
fn named<'a>(glb: &'a Glb, name: &str) -> Result<gltf::Node<'a>, Reason> {
    let node = glb.nodes().find(|node| viewer_name(node) == name);
    Ok(node.ok_or_else(|| glb.bad(format!("il lui manque la pièce « {name} »")))?)
}

/// Le nom que la visionneuse donne à un nœud : elle en retire les signes qui ont un sens pour elle.
fn viewer_name(node: &gltf::Node) -> String {
    node.name().unwrap_or_default().replace(['[', ']', '.', ':', '/'], "").replace(char::is_whitespace, "_")
}

fn rotation(degrees: Xyz) -> Quat {
    let [x, y, z] = [degrees.x, degrees.y, degrees.z].map(f32::to_radians);
    tidy(Quat::from_euler(EulerRot::XYZ, x, y, z))
}

/// La même rotation, sans les poussières de calcul (`-0.49999997`, `-0.0`) qui encombreraient le fichier.
fn tidy(rotation: Quat) -> Quat {
    Quat::from_array(rotation.to_array().map(|value| (value * 1e6).round() / 1e6 + 0.0))
}

fn ground(glb: &Glb, model: &Model, pose: Option<String>, on_its_side: bool) -> Result<Ground, Reason> {
    let rotation = if on_its_side {
        tidy(Quat::from_rotation_y(-FRAC_PI_2) * Quat::from_rotation_x(-FRAC_PI_2))
    } else {
        Quat::IDENTITY
    };
    let posed = glb.pose(model, pose.as_deref())?;
    let mut lowest = f32::INFINITY;
    for part in model.parts.iter().filter(|part| !part.spare) {
        let heights = posed.place(&glb.piece(part)?).into_iter().map(|position| (rotation * position).y);
        lowest = heights.fold(lowest, f32::min);
    }
    let translation = Vec3::new(0.0, -lowest, 0.0);
    Ok(Ground { pose, placement: Placement { translation, rotation, ..Placement::default() } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;

    /// Les armes du dépôt sont posées là où ce code les poserait aujourd'hui.
    #[test]
    fn a_weapon_lies_where_the_catalog_says() {
        let catalog = Catalog::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka")).unwrap();
        for (id, weapon) in &catalog.weapons {
            let glb = Glb::open(catalog.path(&weapon.model.file)).unwrap();
            let found = ground(&glb, &weapon.model, weapon.ground.pose.clone(), weapon.held.is_some()).unwrap();
            let gap = found.placement.translation.distance(weapon.ground.placement.translation);
            assert!(gap < 1e-5 && found.placement.rotation == weapon.ground.placement.rotation, "{id} : {gap} m");
        }
    }
}
