//! Les personnages et les armes, chargés en tâche de fond à la première demande et gardés ensuite. Ce qu'on regarde passe
//! devant.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use aimlabs_assets::Error;
use aimlabs_assets::catalog::{self, Catalog, Motion, Placement, first_person};
use glam::{Affine3A, Quat, Vec3};
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};

use crate::model::Model;
use crate::model::assembly::{self, Assembly, Skin};
use crate::model::clip::Clip;
use crate::model::glb::Glb;
use crate::model::rig::{Binding, Pose as RigPose};
use crate::picture::{Gesture, Pose};
use crate::render::{Layouts, material};
use crate::upload::Uploader;

/// Côté des textures au plus, en pixels : de près dans la main, et partout ailleurs, où l'œil n'en approche pas autant.
const SHARP: usize = 2048;
const PLAIN: usize = 1024;

pub(crate) struct Library {
    shelf: Arc<Shelf>,
    bodies: HashMap<String, Slot<Body>>,
    arms: HashMap<String, Slot<Arms>>,
    held: HashMap<String, Slot<HeldWeapon>>,
    laid: HashMap<String, Slot<LaidWeapon>>,
}

/// Un modèle en route, puis arrivé ; vide s'il n'a pas pu être lu.
type Slot<T> = Arc<OnceLock<Option<Arc<T>>>>;

/// Une matière de cette taille, une fois envoyée à la carte graphique.
type MaterialSlot = Arc<OnceLock<Arc<wgpu::BindGroup>>>;

/// Ce que les fils de chargement se partagent.
struct Shelf {
    catalog: Catalog,
    uploader: Uploader,
    layouts: Arc<Layouts>,
    /// Plusieurs personnages ont la même matière : elle n'est lue qu'une fois par taille.
    materials: Mutex<HashMap<(String, usize), MaterialSlot>>,
    troubles: Mutex<Vec<String>>,
    /// Les modèles demandés dont aucun fil ne s'occupe encore.
    waiting: Mutex<Vec<Request>>,
    threads: ThreadPool,
}

struct Request {
    /// L'adresse de la place qui attend ce modèle : de quoi le reconnaître.
    slot: usize,
    urgency: Urgency,
    load: Box<dyn FnOnce(&Shelf) + Send>,
}

/// À quel point un modèle est attendu, du plus pressé au moins pressé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Urgency {
    InHand,
    InSight,
    Elsewhere,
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

/// Une arme en main, avec les gestes de l'arme et ceux des bras, quels qu'ils soient.
pub(crate) struct HeldWeapon {
    pub model: Arc<Model>,
    /// Son orientation dans la main.
    pub rotation: Quat,
    /// Le nœud au bout du canon.
    pub muzzle: Option<usize>,
    pub idle: WeaponGesture,
    equip: WeaponGesture,
    inspect: WeaponGesture,
    reload: Option<WeaponGesture>,
    fire: Vec<WeaponGesture>,
}

/// Les deux clips d'un geste ; ceux de l'arme sont déjà accordés à son squelette.
pub(crate) struct WeaponGesture {
    pub motion: Motion,
    pub arms: Clip,
    pub weapon: Bound,
}

/// Une arme posée au sol. Elle n'y bouge pas.
pub(crate) struct LaidWeapon {
    pub model: Arc<Model>,
    pub joints: Vec<Affine3A>,
    pub placement: Placement,
}

/// Un clip accordé à un squelette.
pub(crate) struct Bound {
    pub clip: Clip,
    pub binding: Binding,
}

impl Bound {
    pub fn new(model: &Model, clip: Clip) -> Self {
        Self { binding: model.rig.bind(&clip), clip }
    }

    pub fn pose(&self, model: &Model, seconds: f32) -> RigPose {
        model.rig.pose(&self.clip, &self.binding, seconds)
    }
}

impl HeldWeapon {
    /// Tous ses gestes, toujours dans le même ordre ; [`HeldWeapon::index`] dit lequel est où.
    pub fn gestures(&self) -> impl Iterator<Item = &WeaponGesture> {
        [&self.idle, &self.equip, &self.inspect].into_iter().chain(&self.reload).chain(&self.fire)
    }

    /// La place de ce geste. Un geste que l'arme n'a pas vaut l'attente ; `strikes` choisit parmi ses façons de frapper.
    pub fn index(&self, gesture: Gesture, strikes: usize) -> usize {
        match gesture {
            Gesture::Equip => 1,
            Gesture::Inspect => 2,
            Gesture::Reload if self.reload.is_some() => 3,
            Gesture::Fire if !self.fire.is_empty() => {
                3 + usize::from(self.reload.is_some()) + strikes % self.fire.len()
            }
            Gesture::Idle | Gesture::Reload | Gesture::Fire => 0,
        }
    }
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
        self.model.rig.carry(&self.idle.pose(&self.model, seconds))
    }

    /// Les sommets de sa forme, dans l'ordre de [`aimlabs_assets::AgentShape`], ses os étant là.
    pub fn posed(&self, joints: &[Affine3A]) -> Vec<Vec3> {
        self.skin.posed(joints)
    }
}

impl Library {
    pub fn new(catalog: Catalog, uploader: Uploader, layouts: Arc<Layouts>) -> Self {
        // Deux fils restent libres : celui du jeu, et celui qui donne ses images au programme de visée.
        let count = std::thread::available_parallelism().map_or(1, |count| count.get().saturating_sub(2).max(1));
        let threads = ThreadPoolBuilder::new().num_threads(count).thread_name(|index| format!("modèles {index}"));
        let shelf = Shelf {
            catalog,
            uploader,
            layouts,
            materials: Mutex::default(),
            troubles: Mutex::default(),
            waiting: Mutex::default(),
            threads: threads.build().expect("des fils pour charger les modèles"),
        };
        Self {
            shelf: Arc::new(shelf),
            bodies: HashMap::new(),
            arms: HashMap::new(),
            held: HashMap::new(),
            laid: HashMap::new(),
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.shelf.catalog
    }

    pub fn body(&mut self, id: &str, urgency: Urgency) -> Option<Arc<Body>> {
        let known = self.shelf.catalog.agents.contains_key(id);
        fetch(&self.shelf, &mut self.bodies, id, known, urgency, Shelf::load_body)
    }

    /// Ce personnage, s'il est déjà là.
    pub fn ready_body(&self, id: &str) -> Option<&Body> {
        self.bodies.get(id)?.get()?.as_deref()
    }

    pub fn arms(&mut self, id: &str) -> Option<Arc<Arms>> {
        let known = self.shelf.catalog.agents.contains_key(id);
        fetch(&self.shelf, &mut self.arms, id, known, Urgency::InHand, Shelf::load_arms)
    }

    pub fn held_weapon(&mut self, id: &str) -> Option<Arc<HeldWeapon>> {
        let known = self.shelf.catalog.weapons.get(id).is_some_and(|weapon| weapon.held.is_some());
        fetch(&self.shelf, &mut self.held, id, known, Urgency::InHand, Shelf::load_held)
    }

    pub fn laid_weapon(&mut self, id: &str, urgency: Urgency) -> Option<Arc<LaidWeapon>> {
        let known = self.shelf.catalog.weapons.contains_key(id);
        fetch(&self.shelf, &mut self.laid, id, known, urgency, Shelf::load_laid)
    }

    /// Combien de modèles demandés ne sont pas encore là.
    pub fn loading(&self) -> usize {
        fn missing<T>(slots: &HashMap<String, Slot<T>>) -> usize {
            slots.values().filter(|slot| slot.get().is_none()).count()
        }
        missing(&self.bodies) + missing(&self.arms) + missing(&self.held) + missing(&self.laid)
    }

    /// Attend tout ce qui a été demandé.
    pub fn wait(&self) {
        fn all<T>(slots: &HashMap<String, Slot<T>>) {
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
        std::mem::take(&mut *lock(&self.shelf.troubles))
    }
}

/// Ce modèle, s'il est là ; à la première demande, le met sur la liste.
fn fetch<T: Send + Sync + 'static>(
    shelf: &Arc<Shelf>,
    slots: &mut HashMap<String, Slot<T>>,
    id: &str,
    known: bool,
    urgency: Urgency,
    load: fn(&Shelf, &str) -> Result<T, Error>,
) -> Option<Arc<T>> {
    if !known {
        return None;
    }
    if let Some(slot) = slots.get(id) {
        let loaded = slot.get();
        if loaded.is_none() {
            shelf.hurry(Arc::as_ptr(slot).addr(), urgency);
        }
        return loaded?.clone();
    }
    let slot = Slot::default();
    slots.insert(id.to_owned(), slot.clone());
    let (address, id) = (Arc::as_ptr(&slot).addr(), id.to_owned());
    let load = move |shelf: &Shelf| {
        let loaded = load(shelf, &id).map_err(|error| lock(&shelf.troubles).push(error.to_string()));
        let _ = slot.set(loaded.ok().map(Arc::new));
    };
    lock(&shelf.waiting).push(Request { slot: address, urgency, load: Box::new(load) });
    let shelf = shelf.clone();
    shelf.clone().threads.spawn_fifo(move || shelf.load_next());
    None
}

/// Un fil qui se serait arrêté en tenant une liste ne l'aurait pas laissée à moitié écrite.
fn lock<T>(list: &Mutex<T>) -> MutexGuard<'_, T> {
    list.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shelf {
    /// Charge le plus pressé de ceux qui attendent ; entre deux aussi pressés, le premier demandé.
    fn load_next(&self) {
        let next = {
            let mut waiting = lock(&self.waiting);
            let index = (0..waiting.len()).min_by_key(|&index| waiting[index].urgency);
            index.map(|index| waiting.remove(index))
        };
        if let Some(request) = next {
            (request.load)(self);
        }
    }

    /// Un modèle encore sur la liste est maintenant attendu ainsi.
    fn hurry(&self, slot: usize, urgency: Urgency) {
        let mut waiting = lock(&self.waiting);
        if let Some(request) = waiting.iter_mut().find(|request| request.slot == slot) {
            request.urgency = urgency;
        }
    }

    fn load_body(&self, id: &str) -> Result<Body, Error> {
        let agent = self.catalog.agent(id)?;
        let glb = Glb::open(self.catalog.path(&agent.body.file))?;
        let shape = self.catalog.shape(id)?;
        let assembly = assembly::assemble(&self.catalog, &glb, &agent.body, &shape.parts, &[])?;
        let (model, skin) = self.send(assembly, PLAIN)?;
        let neutral = Bound::new(&model, glb.clip(&agent.neutral)?);
        let idle = glb.clip(&agent.idle.clip)?;
        let binding = model.rig.bind_without_what_is_put_away(&idle, &neutral.binding);
        Ok(Body {
            neutral: model.rig.carry(&neutral.pose(&model, 0.0)),
            idle: Bound { clip: idle, binding },
            idle_from: agent.idle.from,
            model,
            skin,
        })
    }

    fn load_arms(&self, id: &str) -> Result<Arms, Error> {
        let model = &self.catalog.agent(id)?.arms;
        let glb = Glb::open(self.catalog.path(&model.file))?;
        let wanted = [first_person::CAMERA_BONE, first_person::WEAPON_BONE];
        let assembly = assembly::assemble(&self.catalog, &glb, model, &[], &wanted)?;
        let model = self.send(assembly, SHARP)?.0;
        let [eye, grip] = wanted.map(|bone| model.rig.node(bone).unwrap_or_default());
        Ok(Arms { model, eye, grip })
    }

    fn load_held(&self, id: &str) -> Result<HeldWeapon, Error> {
        let weapon = &self.catalog.weapons[id];
        let held = weapon.held.clone().expect("une arme qui se tient");
        let glb = Glb::open(self.catalog.path(&weapon.model.file))?;
        let wanted: Vec<&str> = held.muzzle.as_deref().into_iter().collect();
        let assembly = assembly::assemble(&self.catalog, &glb, &weapon.model, &[], &wanted)?;
        let model = self.send(assembly, SHARP)?.0;

        let files: Vec<&str> = held.motions().flat_map(|motion| [&*motion.arms.file, &*motion.weapon.file]).collect();
        let mut opened: HashMap<&str, Glb> = HashMap::new();
        for file in files {
            if !opened.contains_key(file) {
                opened.insert(file, Glb::open(self.catalog.path(file))?);
            }
        }
        let clip = |clip: &catalog::Clip| opened[&*clip.file].clip(&clip.name);
        let gesture = |motion: &Motion| {
            let weapon = Bound::new(&model, clip(&motion.weapon)?);
            Ok(WeaponGesture { arms: clip(&motion.arms)?, weapon, motion: motion.clone() })
        };
        Ok(HeldWeapon {
            muzzle: held.muzzle.as_ref().and_then(|muzzle| model.rig.node(muzzle)),
            idle: gesture(&held.idle)?,
            equip: gesture(&held.equip)?,
            fire: held.fire.iter().map(gesture).collect::<Result<_, _>>()?,
            reload: held.reload.as_ref().map(gesture).transpose()?,
            inspect: gesture(&held.inspect)?,
            rotation: held.rotation,
            model,
        })
    }

    fn load_laid(&self, id: &str) -> Result<LaidWeapon, Error> {
        let weapon = &self.catalog.weapons[id];
        let glb = Glb::open(self.catalog.path(&weapon.model.file))?;
        let assembly = assembly::assemble(&self.catalog, &glb, &weapon.model, &[], &[])?;
        let model = self.send(assembly, PLAIN)?.0;
        let pose = match &weapon.ground.pose {
            Some(pose) => Bound::new(&model, glb.clip(pose)?).pose(&model, 0.0),
            None => model.rig.rest(),
        };
        let joints = model.rig.carry(&pose);
        Ok(LaidWeapon { joints, placement: weapon.ground.placement, model })
    }

    /// Envoie un modèle et ses matières à la carte graphique.
    fn send(&self, assembly: Assembly, limit: usize) -> Result<(Arc<Model>, Skin), Error> {
        let Assembly { rig, mesh, parts, skin } = assembly;
        let names: BTreeSet<&str> = parts.iter().map(|(.., name)| *name).collect();
        let materials = names.into_par_iter().map(|name| Ok((name, self.material(name, limit)?)));
        let materials: HashMap<&str, _> = materials.collect::<Result<_, Error>>()?;
        let parts = parts.into_iter().map(|(nature, indices, name)| (nature, indices, materials[name].clone()));
        Ok((Arc::new(Model::new(&self.uploader, rig, &mesh, parts.collect())), skin))
    }

    fn material(&self, name: &str, limit: usize) -> Result<Arc<wgpu::BindGroup>, Error> {
        let slot = lock(&self.materials).entry((name.to_owned(), limit)).or_default().clone();
        if let Some(material) = slot.get() {
            return Ok(material.clone());
        }
        let material = &self.catalog.materials[name];
        let loaded = Arc::new(material::load(&self.uploader, &self.layouts, &self.catalog, material, limit)?);
        Ok(slot.get_or_init(|| loaded).clone())
    }
}
