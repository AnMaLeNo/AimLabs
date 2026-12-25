//! Le téléchargement : les pages du site, puis les modèles et les textures qu'elles citent, puis le catalogue.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use image::ImageFormat;
use image::imageops::FilterType;
use ureq::tls::TlsConfig;

use crate::catalog::{Agent, Catalog, Material, Weapon};
use crate::resolve::{self, Palette, Source};
use crate::site::{Index, Listed, Page};
use crate::{Error, Reason};

const ROOT: &str = "https://kingdomarchives.com/";
/// Requêtes en cours en même temps, au plus : assez pour aller vite, trop peu pour gêner le site.
const AT_ONCE: usize = 4;
const TRIES: u32 = 3;
/// Côté d'une texture, au plus.
const LARGEST_TEXTURE: u32 = 2048;
const TEXTURE_QUALITY: f32 = 92.0;

/// D'où viennent les pages et les fichiers.
pub trait Site: Sync {
    /// Le contenu de l'adresse `path`, relative à la racine du site, ou `None` si elle n'existe pas.
    fn get(&self, path: &str) -> Result<Option<Vec<u8>>, Reason>;
}

/// Où en est le téléchargement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    pub done: usize,
    pub total: usize,
}

/// Les étapes, dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Pages,
    Models,
    Textures,
}

/// Ce qu'a fait un téléchargement.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// Les personnages et les armes mis à jour dans le catalogue.
    pub updated: Vec<String>,
    /// Combien de fichiers ont été écrits, sans compter ceux qui étaient déjà là.
    pub files: usize,
    /// Les personnages et les armes qui n'ont pas pu être mis à jour, et pourquoi. Le catalogue garde ce qu'il en savait.
    pub failures: Vec<(String, String)>,
    /// Ce que le site dessine d'une façon que nous ne connaissons pas.
    pub remarks: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("La liste des modèles de kingdomarchives.com n'a pas pu être lue : {0}.")]
    Index(Reason),
    #[error("Le site n'a ni personnage ni arme nommé « {0} ».")]
    Unknown(String),
    #[error(transparent)]
    Disk(#[from] Error),
}

/// Télécharge dans `dir` les modèles et les textures qui n'y sont pas encore, et met à jour son catalogue.
///
/// `only` choisit quelques personnages ou armes (`jett`, `vandal`) ; vide, c'est tout le site. Ce qui n'a pas été demandé
/// reste au catalogue. `progress` est appelé depuis plusieurs fils.
pub fn fetch(
    site: &impl Site,
    dir: &Path,
    only: &[String],
    progress: impl Fn(Progress) + Sync,
) -> Result<Report, FetchError> {
    let mut catalog = match Catalog::open(dir) {
        Err(Error::NoCatalog(_)) => Catalog::empty(dir),
        // Tout sera refait : un catalogue abîmé n'est pas une raison de s'arrêter.
        Err(Error::BadCatalog { .. }) if only.is_empty() => Catalog::empty(dir),
        catalog => catalog?,
    };
    let index = read_page(site, "models").and_then(|html| Index::parse(&html)).map_err(FetchError::Index)?;
    let wanted = choose(&index, only)?;
    let mut report = Report::default();

    let advance = |done, total| progress(Progress { step: Step::Pages, done, total });
    let pages = in_parallel(&wanted, advance, |model| {
        let pages = model.read(site)?;
        let models = pages.models()?;
        Ok((pages, models))
    });
    let pages = report.keep(wanted.into_iter().zip(pages));

    let models = pages.iter().flat_map(|(_, (_, models))| models.clone()).collect();
    let advance = |done, total| progress(Progress { step: Step::Models, done, total });
    let downloaded = download(site, dir, models, Ok, advance);
    report.files += downloaded.written;
    let resolved = pages.into_iter().map(|(model, (pages, models))| {
        let resolved = downloaded.check(&models).and_then(|()| {
            let mut palette = Palette::default();
            let entry = pages.resolve(&model.name, dir, &mut palette)?;
            Ok((entry, palette))
        });
        (model, resolved)
    });
    let resolved = report.keep(resolved);

    let textures = resolved.iter().flat_map(|(_, (_, palette))| palette.textures.clone()).collect();
    let advance = |done, total| progress(Progress { step: Step::Textures, done, total });
    let downloaded = download(site, dir, textures, to_webp, advance);
    report.files += downloaded.written;
    let complete = resolved.into_iter().map(|(model, (entry, palette))| {
        let complete = downloaded.check(&palette.textures).map(|()| (entry, palette));
        (model, complete)
    });
    for (model, (entry, palette)) in report.keep(complete) {
        report.remarks.extend(palette.remarks.iter().map(|remark| format!("{} : {remark}", model.id)));
        catalog.put(&model.id, entry, palette.materials);
        report.updated.push(model.id);
    }
    catalog.save()?;
    Ok(report)
}

impl Report {
    /// Met de côté les modèles qui viennent d'échouer, et rend les autres.
    fn keep<T>(&mut self, results: impl IntoIterator<Item = (Wanted, Result<T, Reason>)>) -> Vec<(Wanted, T)> {
        let mut kept = Vec::new();
        for (model, result) in results {
            match result {
                Ok(value) => kept.push((model, value)),
                Err(reason) => self.failures.push((model.id, reason.to_string())),
            }
        }
        kept
    }
}

/// Un personnage ou une arme à mettre à jour.
#[derive(Debug, PartialEq)]
struct Wanted {
    id: String,
    name: String,
    kind: Kind,
}

#[derive(Debug, PartialEq)]
enum Kind {
    Agent,
    /// Une arme que tiennent les bras `holder` ; à défaut, elle a sa propre page.
    Weapon {
        holder: String,
    },
    /// Des bras sans personnage, comme ceux de Veto pendant son ultime : on les montre comme une arme posée.
    LooseArms,
}

/// Ce que le site propose, ou seulement `only`.
fn choose(index: &Index, only: &[String]) -> Result<Vec<Wanted>, FetchError> {
    let is_agent = |arms: &&Listed| index.agents.iter().any(|agent| arms_of(&agent.slug) == arms.slug);
    let holder = index.arms.iter().find(is_agent).map(|arms| arms.slug.clone()).unwrap_or_default();
    let wanted = |listed: &Listed, kind| Wanted { id: listed.slug.clone(), name: listed.name.clone(), kind };
    let agents = index.agents.iter().map(|agent| wanted(agent, Kind::Agent));
    let weapons = index.weapons.iter().map(|weapon| wanted(weapon, Kind::Weapon { holder: holder.clone() }));
    let loose = index.arms.iter().filter(|arms| !is_agent(arms)).map(|arms| wanted(arms, Kind::LooseArms));
    let all: Vec<Wanted> = agents.chain(weapons).chain(loose).collect();
    match only.iter().find(|id| all.iter().all(|model| model.id != **id)) {
        Some(unknown) => Err(FetchError::Unknown(unknown.clone())),
        None => Ok(all.into_iter().filter(|model| only.is_empty() || only.contains(&model.id)).collect()),
    }
}

fn arms_of(agent: &str) -> String {
    format!("{agent}-fp")
}

impl Wanted {
    fn read(&self, site: &impl Site) -> Result<Pages, Reason> {
        let page = |slug: &str| Page::parse(&read_page(site, &format!("modelviewer/{slug}"))?);
        let weapon = match &self.kind {
            Kind::Agent => return Ok(Pages::Agent(Box::new([page(&self.id)?, page(&arms_of(&self.id))?]))),
            Kind::Weapon { holder } => match read(site, &format!("modelviewer/{holder}?held={}", self.id))? {
                Some(html) => Page::parse(&String::from_utf8_lossy(&html))?,
                None => page(&self.id)?,
            },
            Kind::LooseArms => page(&self.id)?.empty_handed(),
        };
        Ok(Pages::Weapon(Box::new(weapon)))
    }
}

/// Les pages qui décrivent un modèle.
enum Pages {
    /// Son corps, puis ses bras.
    Agent(Box<[Page; 2]>),
    Weapon(Box<Page>),
}

impl Pages {
    fn models(&self) -> Result<Vec<Source>, Reason> {
        match self {
            Self::Agent(pages) => resolve::agent_models(pages),
            Self::Weapon(page) => resolve::weapon_models(page),
        }
    }

    fn resolve(&self, name: &str, dir: &Path, palette: &mut Palette) -> Result<Entry, Reason> {
        match self {
            Self::Agent(pages) => Ok(Entry::Agent(Box::new(resolve::agent(name, dir, pages, palette)?))),
            Self::Weapon(page) => Ok(Entry::Weapon(Box::new(resolve::weapon(name, dir, page, palette)?))),
        }
    }
}

/// Une entrée du catalogue, d'une sorte ou de l'autre.
enum Entry {
    Agent(Box<Agent>),
    Weapon(Box<Weapon>),
}

/// Ce qu'a donné une série de téléchargements.
struct Downloaded {
    written: usize,
    /// Les fichiers qu'on n'a pas, et pourquoi.
    missing: BTreeMap<String, String>,
}

impl Downloaded {
    /// Vérifie que tous les fichiers de `sources` sont là.
    fn check(&self, sources: &[Source]) -> Result<(), Reason> {
        match sources.iter().find_map(|source| self.missing.get_key_value(&source.file)) {
            Some((file, reason)) => Err(format!("{file} : {reason}").into()),
            None => Ok(()),
        }
    }
}

/// Écrit dans `dir` ceux des fichiers qui n'y sont pas encore, passés par `convert`.
fn download(
    site: &impl Site,
    dir: &Path,
    sources: BTreeSet<Source>,
    convert: impl Fn(Vec<u8>) -> Result<Vec<u8>, Reason> + Sync,
    advance: impl Fn(usize, usize) + Sync,
) -> Downloaded {
    let absent: Vec<Source> = sources.into_iter().filter(|source| !dir.join(&source.file).exists()).collect();
    let results = in_parallel(&absent, advance, |source| -> Result<(), Reason> {
        let bytes = read(site, &source.url)?.ok_or("le site cite ce fichier mais ne l'a pas")?;
        Ok(write_atomically(&dir.join(&source.file), &convert(bytes)?)?)
    });
    let failed = absent.iter().zip(&results).filter_map(|(source, result)| Some((source, result.as_ref().err()?)));
    let missing: BTreeMap<_, _> = failed.map(|(source, reason)| (source.file.clone(), reason.to_string())).collect();
    Downloaded { written: absent.len() - missing.len(), missing }
}

/// Lit une adresse, en insistant un peu si le site ne répond pas.
fn read(site: &impl Site, path: &str) -> Result<Option<Vec<u8>>, Reason> {
    for attempt in 1..TRIES {
        match site.get(path) {
            Err(_) => thread::sleep(Duration::from_secs(1 << attempt)),
            answer => return answer,
        }
    }
    site.get(path)
}

fn read_page(site: &impl Site, path: &str) -> Result<String, Reason> {
    let html = read(site, path)?.ok_or_else(|| format!("la page {ROOT}{path} n'existe pas"))?;
    Ok(String::from_utf8_lossy(&html).into_owned())
}

/// Fait `work` sur chaque élément, quelques-uns à la fois, en disant combien sont finis sur combien. Les résultats sont dans
/// l'ordre des éléments.
fn in_parallel<T: Sync, R: Send>(
    items: &[T],
    advance: impl Fn(usize, usize) + Sync,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let worker = || {
        let mut results = Vec::new();
        while let index = next.fetch_add(1, Ordering::Relaxed)
            && let Some(item) = items.get(index)
        {
            results.push((index, work(item)));
            advance(finished.fetch_add(1, Ordering::Relaxed) + 1, items.len());
        }
        results
    };
    let mut results: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..AT_ONCE.min(items.len())).map(|_| scope.spawn(worker)).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("un fil de téléchargement a paniqué")).collect()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Une texture du site, en PNG, ramenée à une taille raisonnable.
fn to_webp(png: Vec<u8>) -> Result<Vec<u8>, Reason> {
    let mut picture = image::load_from_memory_with_format(&png, ImageFormat::Png)?;
    if picture.width().max(picture.height()) > LARGEST_TEXTURE {
        picture = picture.resize(LARGEST_TEXTURE, LARGEST_TEXTURE, FilterType::Lanczos3);
    }
    let mut config = webp_lossy::Config::new(TEXTURE_QUALITY);
    // Même invisible, la couleur d'un point transparent compte : le filtrage la mélange à celle de ses voisins.
    config.exact = true;
    let encoder = webp_lossy::Encoder::new(config);
    let (width, height) = (picture.width(), picture.height());
    Ok(if picture.color().has_alpha() {
        encoder.encode_rgba(width, height, &picture.into_rgba8())?
    } else {
        encoder.encode_rgb(width, height, &picture.into_rgb8())?
    })
}

/// Écrit un fichier d'un seul coup : interrompu, il n'existe pas, ou garde son ancien contenu.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(Error::io(parent))?;
    }
    let draft = path.with_added_extension("part");
    let written = File::create(&draft).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    written.and_then(|()| fs::rename(&draft, path)).map_err(Error::io(path))
}

/// Le vrai site.
pub struct KingdomArchives {
    client: ureq::Agent,
}

impl KingdomArchives {
    pub fn new() -> Self {
        let tls =
            TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(rustls_graviola::default_provider()));
        let config = ureq::Agent::config_builder()
            .tls_config(tls.build())
            .user_agent("aimlabs-assets")
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_recv_body(Some(Duration::from_secs(300)));
        Self { client: config.build().into() }
    }
}

impl Default for KingdomArchives {
    fn default() -> Self {
        Self::new()
    }
}

impl Site for KingdomArchives {
    fn get(&self, path: &str) -> Result<Option<Vec<u8>>, Reason> {
        const LARGEST_FILE: u64 = 1 << 28;
        let mut answer = self.client.get(format!("{ROOT}{path}")).call()?;
        match answer.status().as_u16() {
            200 => Ok(Some(answer.body_mut().with_config().limit(LARGEST_FILE).read_to_vec()?)),
            404 => Ok(None),
            status => Err(format!("le site a répondu {status}").into()),
        }
    }
}

impl Catalog {
    /// Remplace l'entrée `id`. `materials` donne les matières de ses modèles, sous le nom que leur donne le site.
    fn put(&mut self, id: &str, mut entry: Entry, materials: BTreeMap<String, Material>) {
        match entry {
            Entry::Agent(_) => drop(self.agents.remove(id)),
            Entry::Weapon(_) => drop(self.weapons.remove(id)),
        }
        let used: BTreeSet<String> =
            self.models().flat_map(|model| &model.parts).map(|part| part.material.clone()).collect();
        self.materials.retain(|name, _| used.contains(name));

        let models = match &mut entry {
            Entry::Agent(agent) => vec![&mut agent.body, &mut agent.arms],
            Entry::Weapon(weapon) => vec![&mut weapon.model],
        };
        for part in models.into_iter().flat_map(|model| &mut model.parts) {
            let Some(material) = materials.get(&part.material) else { continue };
            // Deux modèles qui donnent la même matière la partagent ; le site donne parfois le même nom à deux matières.
            if self.materials.get(&part.material).is_some_and(|known| known != material) {
                part.material = format!("{}@{id}", part.material);
            }
            self.materials.insert(part.material.clone(), material.clone());
        }
        match entry {
            Entry::Agent(agent) => drop(self.agents.insert(id.to_owned(), *agent)),
            Entry::Weapon(weapon) => drop(self.weapons.insert(id.to_owned(), *weapon)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};

    use super::*;

    fn png(picture: impl Into<DynamicImage>) -> Vec<u8> {
        let mut png = Cursor::new(Vec::new());
        picture.into().write_to(&mut png, ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn a_texture_keeps_its_colours_and_its_transparency() {
        let half = |x, _| if x < 32 { Rgba([200, 60, 20, 255]) } else { Rgba([20, 90, 180, 0]) };
        let webp = to_webp(png(RgbaImage::from_fn(64, 64, half))).unwrap();
        let read = image::load_from_memory_with_format(&webp, ImageFormat::WebP).unwrap();
        assert_eq!(read.dimensions(), (64, 64));
        for (x, expected) in [(8, half(8, 0)), (56, half(56, 0))] {
            let found = read.get_pixel(x, 40);
            assert_eq!(found[3], expected[3]);
            assert!(found.0.iter().zip(expected.0).all(|(found, expected)| found.abs_diff(expected) < 12), "{found:?}");
        }
    }

    #[test]
    fn a_huge_texture_is_brought_back_to_a_reasonable_size() {
        let webp = to_webp(png(image::RgbImage::new(4096, 1024))).unwrap();
        let read = image::load_from_memory_with_format(&webp, ImageFormat::WebP).unwrap();
        assert_eq!(read.dimensions(), (2048, 512));
    }
}
