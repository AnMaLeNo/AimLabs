//! Les personnages et les armes, chargés en tâche de fond à la première demande et gardés ensuite : tous, sauf ce que le
//! joueur a eu en main, trop lourd pour tout garder.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use aimlabs_assets::Error;
use aimlabs_assets::catalog::{Catalog, Placement, Weapon, first_person};
use aimlabs_assets::glb::Glb;
use glam::{Affine3A, Quat, Vec3};
use rayon::prelude::*;

use crate::gestures::Gestures;
use crate::loader::{Loader, Readiness, Slots, Urgency, forget_failures, lock};
use crate::model::Model;
use crate::model::assembly::{self, Assembly, Skin};
use crate::model::clip::Clip;
use crate::model::rig::Bound;
use crate::picture::Pose;
use crate::render::{Layouts, material};
use crate::upload::{Full, Uploader};

/// Côté des textures au plus, en pixels : de près dans la main, et partout ailleurs, où l'œil n'en approche pas autant.
const SHARP: usize = 2048;
const PLAIN: usize = 1024;

pub(crate) struct Library {
    loader: Loader<Shelf>,
    bodies: Slots<Body>,
    arms: Slots<Arms>,
    held: Slots<HeldWeapon>,
    laid: Slots<LaidWeapon>,
}

/// Ce que les fils de chargement se partagent.
struct Shelf {
    catalog: Catalog,
    uploader: Uploader,
    layouts: Arc<Layouts>,
    /// Plusieurs personnages ont la même matière : elle n'est lue qu'une fois par taille, et part avec le dernier d'entre eux.
    materials: Mutex<HashMap<(String, usize), Weak<wgpu::BindGroup>>>,
    /// Le programme s'arrête : le chargement en cours s'abandonne à la prochaine matière.
    closing: AtomicBool,
}

/// Ce qui empêche un modèle d'arriver.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Trouble {
    #[error(transparent)]
    File(#[from] Error),
    #[error(transparent)]
    Full(#[from] Full),
    #[error("Arme inconnue : « {0} ».")]
    UnknownWeapon(String),
    #[error("« {0} » ne se tient pas en main.")]
    NotHeld(String),
}

/// Un personnage.
pub(crate) struct Body {
    pub model: Arc<Model>,
    /// Ses os en pose neutre : elle ne bouge pas, autant ne la calculer qu'une fois.
    neutral: Vec<Affine3A>,
    idle: Bound,
    /// Seconde où la boucle de l'attente commence.
    idle_from: f32,
    skin: Skin,
}

/// Les bras d'un joueur.
pub(crate) struct Arms {
    pub model: Arc<Model>,
    /// Parmi les nœuds du squelette : celui de l'œil, et celui qui tient l'arme.
    pub eye: usize,
    pub grip: usize,
}

/// Une arme en main.
pub(crate) struct HeldWeapon {
    pub model: Arc<Model>,
    /// Son orientation dans la main.
    pub rotation: Quat,
    /// Le nœud au bout du canon.
    pub muzzle: Option<usize>,
    pub gestures: Gestures,
}

/// Une arme posée au sol. Elle n'y bouge pas.
pub(crate) struct LaidWeapon {
    pub model: Arc<Model>,
    pub joints: Vec<Affine3A>,
    pub placement: Placement,
}

impl Body {
    /// Ses os, si cette pose est immobile.
    pub fn still(&self, pose: Pose) -> Option<&[Affine3A]> {
        (pose == Pose::Neutral).then_some(&self.neutral)
    }

    /// Ses os pendant qu'il attend, `now` étant l'horloge des animations.
    pub fn moving(&self, now: f64) -> Vec<Affine3A> {
        let lap = f64::from(self.idle.clip.seconds - self.idle_from);
        let seconds = self.idle_from + if lap > 0.0 { now.rem_euclid(lap) as f32 } else { 0.0 };
        self.model.rig.carry(&self.idle.pose(&self.model.rig, seconds))
    }

    /// Les sommets de sa forme, dans l'ordre de [`aimlabs_assets::AgentShape`], ses os étant là.
    pub fn posed(&self, joints: &[Affine3A]) -> Vec<Vec3> {
        self.skin.posed(joints)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.loader.source().closing.store(true, Ordering::Relaxed);
    }
}

impl Library {
    pub fn new(catalog: Catalog, uploader: Uploader, layouts: Arc<Layouts>) -> Self {
        let (materials, closing) = (Mutex::default(), AtomicBool::new(false));
        let shelf = Shelf { catalog, uploader, layouts, materials, closing };
        // Deux fils restent libres : celui du jeu, et celui qui donne ses images au programme de visée.
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get().saturating_sub(2).max(1));
        Self {
            loader: Loader::new(shelf, threads),
            bodies: Slots::new(),
            arms: Slots::new(),
            held: Slots::new(),
            laid: Slots::new(),
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.loader.source().catalog
    }

    /// Une nouvelle image commence : seul ce qu'elle demandera est encore attendu.
    pub fn begin_image(&mut self) {
        self.loader.begin_image();
    }

    /// Oublie les bras et les armes en main, sauf ceux de ces couples : un personnage, son arme.
    pub fn keep_hands(&mut self, kept: &VecDeque<(String, String)>) {
        self.arms.retain(|id, _| kept.iter().any(|(agent, _)| agent == id));
        self.held.retain(|id, _| kept.iter().any(|(_, weapon)| weapon == id));
    }

    pub fn body(&mut self, id: &str, urgency: Urgency) -> Option<Arc<Body>> {
        self.loader.fetch(&mut self.bodies, id, urgency, Shelf::load_body)
    }

    /// Ce personnage, s'il est déjà là.
    pub fn ready_body(&self, id: &str) -> Option<&Body> {
        self.bodies.get(id)?.get()?.as_deref().ok()
    }

    pub fn arms(&mut self, id: &str) -> Option<Arc<Arms>> {
        self.loader.fetch(&mut self.arms, id, Urgency::InHand, Shelf::load_arms)
    }

    pub fn held_weapon(&mut self, id: &str) -> Option<Arc<HeldWeapon>> {
        self.loader.fetch(&mut self.held, id, Urgency::InHand, Shelf::load_held)
    }

    pub fn laid_weapon(&mut self, id: &str, urgency: Urgency) -> Option<Arc<LaidWeapon>> {
        self.loader.fetch(&mut self.laid, id, urgency, Shelf::load_laid)
    }

    pub fn readiness(&self) -> Readiness {
        let Self { loader, bodies, arms, held, laid } = self;
        let (mut loading, mut troubles) = (0, Vec::new());
        loader.survey(bodies, &mut loading, &mut troubles);
        loader.survey(arms, &mut loading, &mut troubles);
        loader.survey(held, &mut loading, &mut troubles);
        loader.survey(laid, &mut loading, &mut troubles);
        match (troubles.is_empty(), loading) {
            (true, 0) => Readiness::Ready,
            (true, loading) => Readiness::Loading(loading),
            (false, _) => Readiness::Impossible(troubles),
        }
    }

    /// Redemandera ce qui n'a pas pu être chargé.
    pub fn retry(&mut self) {
        forget_failures(&mut self.bodies);
        forget_failures(&mut self.arms);
        forget_failures(&mut self.held);
        forget_failures(&mut self.laid);
    }

    /// Attend tout ce qui a été demandé.
    pub fn wait(&self) {
        fn all<T>(slots: &Slots<T>) {
            slots.values().for_each(|slot| {
                slot.wait();
            });
        }
        all(&self.bodies);
        all(&self.arms);
        all(&self.held);
        all(&self.laid);
    }

    /// Ce qui n'a pas pu être lu depuis le dernier appel : des phrases à montrer telles quelles.
    pub fn take_troubles(&self) -> Vec<String> {
        self.loader.take_troubles()
    }
}

impl Shelf {
    fn weapon(&self, id: &str) -> Result<&Weapon, Trouble> {
        self.catalog.weapons.get(id).ok_or_else(|| Trouble::UnknownWeapon(id.to_owned()))
    }

    fn load_body(&self, id: &str) -> Result<Body, Trouble> {
        let agent = self.catalog.agent(id)?;
        let glb = Glb::open(self.catalog.path(&agent.body.file))?;
        let shape = self.catalog.shape(id)?;
        let assembly = assembly::assemble(&self.catalog, &glb, &agent.body, &shape.parts, &[])?;
        let (model, skin) = self.send(assembly, PLAIN)?;
        let neutral = Bound::new(&model.rig, Clip::new(glb.keys(&agent.neutral)?));
        let idle = Clip::new(glb.keys(&agent.idle.clip)?);
        let binding = model.rig.bind_without_what_is_put_away(&idle, &neutral.binding);
        Ok(Body {
            neutral: model.rig.carry(&neutral.pose(&model.rig, 0.0)),
            idle: Bound { clip: idle, binding },
            idle_from: agent.idle.from,
            model,
            skin,
        })
    }

    fn load_arms(&self, id: &str) -> Result<Arms, Trouble> {
        let model = &self.catalog.agent(id)?.arms;
        let glb = Glb::open(self.catalog.path(&model.file))?;
        let wanted = [first_person::CAMERA_BONE, first_person::WEAPON_BONE];
        let assembly = assembly::assemble(&self.catalog, &glb, model, &[], &wanted)?;
        let model = self.send(assembly, SHARP)?.0;
        let [eye, grip] = wanted.map(|bone| model.rig.node(bone).unwrap_or_default());
        Ok(Arms { model, eye, grip })
    }

    fn load_held(&self, id: &str) -> Result<HeldWeapon, Trouble> {
        let weapon = self.weapon(id)?;
        let held = weapon.held.as_ref().ok_or_else(|| Trouble::NotHeld(id.to_owned()))?;
        let glb = Glb::open(self.catalog.path(&weapon.model.file))?;
        let wanted: Vec<&str> = held.muzzle.as_deref().into_iter().collect();
        let assembly = assembly::assemble(&self.catalog, &glb, &weapon.model, &[], &wanted)?;
        let model = self.send(assembly, SHARP)?.0;

        Ok(HeldWeapon {
            muzzle: held.muzzle.as_ref().and_then(|muzzle| model.rig.node(muzzle)),
            gestures: Gestures::read(&self.catalog, held, &model.rig)?,
            rotation: held.rotation,
            model,
        })
    }

    fn load_laid(&self, id: &str) -> Result<LaidWeapon, Trouble> {
        let weapon = self.weapon(id)?;
        let glb = Glb::open(self.catalog.path(&weapon.model.file))?;
        let assembly = assembly::assemble(&self.catalog, &glb, &weapon.model, &[], &[])?;
        let model = self.send(assembly, PLAIN)?.0;
        let pose = match &weapon.ground.pose {
            Some(pose) => Bound::new(&model.rig, Clip::new(glb.keys(pose)?)).pose(&model.rig, 0.0),
            None => model.rig.rest(),
        };
        let joints = model.rig.carry(&pose);
        Ok(LaidWeapon { joints, placement: weapon.ground.placement, model })
    }

    /// Envoie un modèle et ses matières à la carte graphique.
    fn send(&self, assembly: Assembly, limit: usize) -> Result<(Arc<Model>, Skin), Trouble> {
        let Assembly { rig, mesh, parts, skin } = assembly;
        let names: BTreeSet<&str> = parts.iter().map(|(.., name)| *name).collect();
        let materials = names.into_par_iter().map(|name| Ok((name, self.material(name, limit)?)));
        let materials: HashMap<&str, _> = materials.collect::<Result<_, Trouble>>()?;
        let parts = parts.into_iter().map(|(nature, indices, name)| (nature, indices, materials[name].clone()));
        Ok((Arc::new(Model::new(&self.uploader, rig, &mesh, parts.collect())?), skin))
    }

    fn material(&self, name: &str, limit: usize) -> Result<Arc<wgpu::BindGroup>, Trouble> {
        let key = (name.to_owned(), limit);
        let known = lock(&self.materials).get(&key).and_then(Weak::upgrade);
        if let Some(material) = known {
            return Ok(material);
        }
        if self.closing.load(Ordering::Relaxed) {
            return Err(Error::Io { path: self.catalog.path(name), source: ErrorKind::Interrupted.into() }.into());
        }
        let missing = || Error::BadModel {
            path: self.catalog.path("catalog.json"),
            reason: format!("il lui manque la matière « {name} »"),
        };
        let material = self.catalog.materials.get(name).ok_or_else(missing)?;
        let loaded = Arc::new(material::load(&self.uploader, &self.layouts, &self.catalog, material, limit)?);
        // Un autre fil a pu la charger en même temps.
        let mut materials = lock(&self.materials);
        let material = materials.get(&key).and_then(Weak::upgrade).unwrap_or(loaded);
        materials.insert(key, Arc::downgrade(&material));
        Ok(material)
    }
}
