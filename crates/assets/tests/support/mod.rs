//! Ce que le catalogue cite, pour vérifier que rien ne manque et que rien ne traîne.

use std::collections::BTreeSet;

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::{Held, Material, Motion};

/// Tous les gestes d'une arme.
pub fn motions(held: &Held) -> impl Iterator<Item = &Motion> {
    [&held.idle, &held.equip, &held.inspect].into_iter().chain(&held.fire).chain(&held.reload)
}

/// Tous les fichiers cités : les modèles, les animations, les textures.
pub fn files(catalog: &Catalog) -> BTreeSet<&str> {
    let motions = catalog.weapons.values().filter_map(|weapon| weapon.held.as_ref()).flat_map(motions);
    let clips = motions.flat_map(|motion| [motion.arms.file.as_str(), motion.weapon.file.as_str()]);
    let textures = catalog.materials.values().flat_map(textures);
    catalog.models().map(|model| model.file.as_str()).chain(clips).chain(textures).collect()
}

fn textures(material: &Material) -> Vec<&str> {
    let files = match material {
        Material::Solid { color, normal, finish, glow, .. } => {
            vec![color.as_ref(), normal.as_ref(), finish.orm.as_ref(), glow.as_ref().map(|glow| &glow.texture)]
        }
        Material::Glass { color, finish, .. } => vec![color.as_ref(), finish.orm.as_ref()],
        Material::Decal { color, normal, finish } => vec![Some(color), normal.as_ref(), finish.orm.as_ref()],
        Material::Eye { color } => vec![Some(color)],
        Material::Light { .. } => Vec::new(),
    };
    files.into_iter().flatten().map(String::as_str).collect()
}
