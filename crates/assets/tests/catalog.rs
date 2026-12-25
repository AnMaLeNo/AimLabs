//! Le catalogue du dépôt : il tient debout tout seul, et ses personnages ressemblent à des personnages.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use aimlabs_assets::catalog::{Material, Model, first_person};
use aimlabs_assets::{AgentShape, Catalog};
use aimlabs_core::hit::Zone;
use glam::{Mat4, Vec3};
use gltf::Gltf;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

fn catalog() -> Catalog {
    Catalog::open(ASSETS).expect("le catalogue du dépôt")
}

/// Les noms des nœuds sous `name`, lui compris.
fn names_under(gltf: &Gltf, name: &str) -> Vec<String> {
    fn collect(node: gltf::Node, names: &mut Vec<String>) {
        names.push(node.name().unwrap_or_default().to_owned());
        node.children().for_each(|child| collect(child, names));
    }
    let mut names = Vec::new();
    collect(gltf.nodes().find(|node| node.name() == Some(name)).expect("un nœud du fichier"), &mut names);
    names
}

#[test]
fn the_folder_holds_exactly_what_the_catalog_cites() {
    fn collect(root: &Path, dir: &Path, files: &mut BTreeSet<String>) {
        for path in fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()) {
            if path.is_dir() {
                collect(root, &path, files);
            } else {
                files.insert(path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"));
            }
        }
    }
    let catalog = catalog();
    let cited: BTreeSet<String> = support::files(&catalog).into_iter().map(str::to_owned).collect();
    let mut present = BTreeSet::new();
    collect(Path::new(ASSETS), Path::new(ASSETS), &mut present);
    present.retain(|file| file.ends_with(".glb") || file.ends_with(".webp"));
    assert_eq!(cited.difference(&present).collect::<Vec<_>>(), Vec::<&String>::new(), "cités mais absents");
    assert_eq!(present.difference(&cited).collect::<Vec<_>>(), Vec::<&String>::new(), "présents mais cités nulle part");
}

#[test]
fn everything_the_catalog_names_is_in_the_files() {
    let catalog = catalog();
    let clips: BTreeMap<&str, BTreeSet<String>> = support::files(&catalog)
        .into_iter()
        .filter(|file| file.ends_with(".glb"))
        .map(|file| {
            let gltf = Gltf::open(catalog.path(file)).unwrap();
            (file, gltf.animations().filter_map(|clip| clip.name().map(str::to_owned)).collect())
        })
        .collect();
    for (id, agent) in &catalog.agents {
        for clip in [&agent.neutral, &agent.idle.clip] {
            assert!(clips[agent.body.file.as_str()].contains(clip), "{id} : {clip}");
        }
    }
    for (id, weapon) in &catalog.weapons {
        assert!(weapon.ground.pose.iter().all(|pose| clips[weapon.model.file.as_str()].contains(pose)), "{id}");
        let motions = weapon.held.iter().flat_map(support::motions);
        for clip in motions.flat_map(|motion| [&motion.arms, &motion.weapon]) {
            assert!(clips[clip.file.as_str()].contains(&clip.name), "{id} : {clip:?}");
        }
    }
    let materials: BTreeSet<&String> =
        catalog.models().flat_map(|model| &model.parts).map(|part| &part.material).collect();
    assert_eq!(materials, catalog.materials.keys().collect());
}

/// Ce sur quoi le jeu s'appuie pour retrouver un morceau, un os ou une pièce sans se tromper.
#[test]
fn nothing_the_catalog_names_is_ambiguous() {
    let catalog = catalog();
    for Model { file, skeleton, parts, attachments } in catalog.models() {
        let gltf = Gltf::open(catalog.path(file)).unwrap();
        let everything: Vec<&str> = gltf.nodes().filter_map(|node| node.name()).collect();
        let count = |name: &str| everything.iter().filter(|&&other| other == name).count();
        assert_eq!(count(skeleton), 1, "{file} : {skeleton}");
        let bones = names_under(&gltf, skeleton);
        assert_eq!(bones.iter().collect::<BTreeSet<_>>().len(), bones.len(), "{file} : deux os du même nom");
        for attachment in attachments {
            assert_eq!(count(&attachment.node), 1, "{file} : {}", attachment.node);
            assert!(bones.contains(&attachment.bone), "{file} : {}", attachment.bone);
        }
        for part in parts {
            let is_decal = matches!(catalog.materials[&part.material], Material::Decal { .. });
            let nodes = gltf.nodes().filter(|node| node.mesh().is_some_and(|mesh| mesh.index() == part.mesh));
            assert_eq!(nodes.count(), 1, "{file} : maillage {}", part.mesh);
            let primitive = gltf.meshes().nth(part.mesh).unwrap().primitives().nth(part.primitive).unwrap();
            assert!(!is_decal || primitive.get(&gltf::Semantic::TexCoords(1)).is_some(), "{file} : {part:?}");
        }
    }
    for (id, weapon) in &catalog.weapons {
        if let Some(muzzle) = weapon.held.as_ref().and_then(|held| held.muzzle.as_ref()) {
            let gltf = Gltf::open(catalog.path(&weapon.model.file)).unwrap();
            assert_eq!(gltf.nodes().filter(|node| node.name() == Some(muzzle)).count(), 1, "{id} : {muzzle}");
        }
    }
}

/// Le plus petit et le plus grand d'une mesure.
fn span(values: impl Iterator<Item = f32>) -> (f32, f32) {
    values.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)))
}

#[test]
fn every_agent_looks_like_a_person() {
    let catalog = catalog();
    assert!(catalog.agents.len() >= 29);
    for id in catalog.agents.keys() {
        let shape = catalog.shape(id).unwrap();
        let AgentShape { positions, triangles, zones, .. } = &shape;
        assert_eq!(triangles.len(), zones.len(), "{id}");
        let corners = |wanted: Option<Zone>| {
            let chosen =
                triangles.iter().zip(zones).filter(move |(_, zone)| wanted.is_none_or(|wanted| **zone == wanted));
            chosen.flat_map(|(triangle, _)| triangle).map(|&index| positions[index as usize])
        };

        let (feet, top) = span(corners(None).map(|corner| corner.y));
        assert!(feet.abs() < 0.03, "{id} : les pieds à {feet} m");
        assert!((1.5..2.3).contains(&top), "{id} : {top} m de haut");
        let (heel, toe) = span(corners(None).filter(|corner| corner.y < 0.05).map(|corner| corner.z));
        assert!(toe > -heel, "{id} : il tourne le dos (pieds de {heel} à {toe})");

        // Le menton est à peu près à la même hauteur chez tous ; une mèche peut en descendre un peu.
        let (chin, crown) = span(corners(Some(Zone::Head)).map(|corner| corner.y));
        assert!((1.7..1.87).contains(&chin) && crown > 2.0, "{id} : la tête va de {chin} à {crown} m");

        // Un bras de chaque côté, de l'épaule à la main.
        let left = |corner: &Vec3| corner.x > 0.0;
        for side in [
            corners(Some(Zone::Arm)).filter(left).collect::<Vec<_>>(),
            corners(Some(Zone::Arm)).filter(|corner| !left(corner)).collect(),
        ] {
            let (hand, shoulder) = span(side.iter().map(|corner| corner.y));
            assert!((0.8..1.1).contains(&hand), "{id} : une main à {hand} m");
            assert!((1.5..1.85).contains(&shoulder), "{id} : une épaule à {shoulder} m");
        }
        let (right, left) = span(corners(Some(Zone::Arm)).map(|corner| corner.x));
        assert!((left + right).abs() < 0.08, "{id} : de travers, les mains à {right} et {left} m");
    }
}

#[test]
fn vertex_zones_follow_the_order_of_the_file() {
    let catalog = catalog();
    for (id, agent) in &catalog.agents {
        let shape = catalog.shape(id).unwrap();
        let gltf = Gltf::open(catalog.path(&agent.body.file)).unwrap();
        assert_eq!(shape.parts.len(), agent.body.parts.len(), "{id}");
        for (zones, part) in shape.parts.iter().zip(&agent.body.parts) {
            assert_eq!((zones.mesh, zones.primitive), (part.mesh, part.primitive), "{id}");
            let primitive = gltf.meshes().nth(part.mesh).unwrap().primitives().nth(part.primitive).unwrap();
            assert_eq!(primitive.get(&gltf::Semantic::Positions).unwrap().count(), zones.zones.len(), "{id}");
        }
    }
}

/// La position de chaque nœud telle que le fichier la donne, dans le repère du modèle.
fn world(gltf: &Gltf) -> Vec<Mat4> {
    let mut world = vec![Mat4::IDENTITY; gltf.nodes().len()];
    let roots = gltf.scenes().flat_map(|scene| scene.nodes());
    let mut waiting: Vec<_> = roots.map(|node| (node, Mat4::IDENTITY)).collect();
    while let Some((node, above)) = waiting.pop() {
        let placed = above * Mat4::from_cols_array_2d(&node.transform().matrix());
        world[node.index()] = placed;
        waiting.extend(node.children().map(|child| (child, placed)));
    }
    world
}

/// La caméra tient à son os par la même rotation chez tous : au repos, elle regarde droit devant les bras.
#[test]
fn every_pair_of_arms_holds_the_camera_level() {
    let catalog = catalog();
    for (id, agent) in &catalog.agents {
        let gltf = Gltf::open(catalog.path(&agent.arms.file)).unwrap();
        let camera = gltf.nodes().find(|node| node.name() == Some(first_person::CAMERA_BONE)).unwrap();
        let (_, bone, _) = world(&gltf)[camera.index()].to_scale_rotation_translation();
        let view = bone * first_person::CAMERA_ROTATION;
        assert!((view * Vec3::NEG_Z).distance(Vec3::X) < 1e-3, "{id} regarde vers {}", view * Vec3::NEG_Z);
        assert!((view * Vec3::Y).distance(Vec3::Y) < 1e-3, "{id} penche la tête");
    }
}

#[test]
fn a_gun_on_the_ground_lies_flat_and_points_away() {
    let catalog = catalog();
    for (id, weapon) in &catalog.weapons {
        let Some(muzzle) = weapon.held.as_ref().and_then(|held| held.muzzle.as_ref()) else { continue };
        let gltf = Gltf::open(catalog.path(&weapon.model.file)).unwrap();
        let trigger = world(&gltf)[gltf.nodes().position(|node| node.name() == Some("Trigger")).unwrap()];
        let muzzle = world(&gltf)[gltf.nodes().position(|node| node.name() == Some(muzzle)).unwrap()];
        let barrel = (muzzle.w_axis - trigger.w_axis).truncate();
        let lying = weapon.ground.placement.rotation * barrel.normalize();
        assert!(lying.z < -0.9 && lying.y.abs() < 0.1, "{id} : le canon vers {lying}");
    }
}

/// Seul le couteau n'a pas de canon : lui seul a une portée.
#[test]
fn only_the_knife_has_a_reach() {
    let catalog = catalog();
    let held = catalog.weapons.iter().filter_map(|(id, weapon)| Some((id, weapon.held.as_ref()?)));
    let blades: Vec<_> = held.filter_map(|(id, held)| Some((id.as_str(), held.reach()?))).collect();
    assert_eq!(blades, [("melee", 1.4)]);
}
