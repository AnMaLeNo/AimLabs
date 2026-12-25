//! Le téléchargement, sans réseau : les pages sont des extraits des vraies, les modèles ceux du dossier `assets/ka`.

mod support;

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aimlabs_assets::{Catalog, FetchError, Progress, Reason, Report, Site, Step, fetch};
use image::{ImageFormat, RgbImage};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");
const PAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pages");
/// Un personnage, une arme qui ne fait que se poser, une qui se tient, et des bras sans personnage.
const MODELS: [&str; 4] = ["omen", "spike", "vandal", "veto-fp-ult"];

/// Le site tel qu'il a été enregistré.
#[derive(Default)]
struct Recorded {
    /// Une adresse qui n'existe pas.
    lost: Option<&'static str>,
    files_asked: Mutex<Vec<String>>,
}

impl Site for Recorded {
    fn get(&self, path: &str) -> Result<Option<Vec<u8>>, Reason> {
        let Some(file) = path.strip_prefix("uploads/models/") else {
            let page = path.trim_start_matches("modelviewer/").replace("?held=", "_held_");
            return Ok(fs::read(format!("{PAGES}/{page}.html")).ok());
        };
        self.files_asked.lock().expect("un test a déjà échoué").push(file.to_owned());
        if self.lost == Some(file) {
            return Ok(None);
        }
        if file.ends_with(".glb") {
            return Ok(Some(fs::read(Path::new(ASSETS).join(file))?));
        }
        let mut png = Cursor::new(Vec::new());
        RgbImage::new(4, 4).write_to(&mut png, ImageFormat::Png)?;
        Ok(Some(png.into_inner()))
    }
}

fn run(site: &Recorded, dir: &Path, only: &[&str]) -> Result<Report, FetchError> {
    let only: Vec<String> = only.iter().map(ToString::to_string).collect();
    fetch(site, dir, &only, |_| {})
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).expect("le dossier d'un test").flatten().map(|entry| entry.path());
    entries.flat_map(|path| if path.is_dir() { files_in(&path) } else { vec![path] }).collect()
}

#[test]
fn what_is_downloaded_is_what_the_catalog_cites() {
    let dir = tempfile::tempdir().unwrap();
    let site = Recorded::default();
    let report = run(&site, dir.path(), &MODELS).unwrap();
    assert_eq!(report.updated, MODELS.map(String::from));
    assert_eq!((report.failures, report.remarks), (vec![], vec![]));

    let catalog = Catalog::open(dir.path()).unwrap();
    let cited = support::files(&catalog);
    assert!(cited.iter().all(|file| catalog.path(file).is_file()));
    assert_eq!(files_in(dir.path()).len(), cited.len() + 1);
    assert_eq!(cited.len(), report.files);

    // Le catalogue du dépôt vient bien de ces pages-là.
    let ours = Catalog::open(ASSETS).unwrap();
    assert_eq!(catalog.agents["omen"], ours.agents["omen"]);
    for weapon in &MODELS[1..] {
        assert_eq!(catalog.weapons[*weapon], ours.weapons[*weapon]);
    }
    assert!(catalog.materials.iter().all(|(name, material)| ours.materials[name] == *material));
}

#[test]
fn a_second_download_only_reads_the_pages() {
    let dir = tempfile::tempdir().unwrap();
    run(&Recorded::default(), dir.path(), &MODELS).unwrap();
    let before = Catalog::open(dir.path()).unwrap();

    let site = Recorded::default();
    let report = run(&site, dir.path(), &["vandal"]).unwrap();
    assert_eq!((report.updated, report.files), (vec!["vandal".to_owned()], 0));
    assert!(site.files_asked.lock().unwrap().is_empty());
    // Ce qui n'a pas été demandé reste.
    assert_eq!(Catalog::open(dir.path()).unwrap(), before);
}

#[test]
fn a_model_that_lacks_a_file_waits_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let texture = "weapons/vandal/standard/textures/nm.png";
    let report =
        run(&Recorded { lost: Some(texture), ..Default::default() }, dir.path(), &["vandal", "spike"]).unwrap();
    assert_eq!(report.updated, ["spike"]);
    let [(model, reason)] = report.failures.as_slice() else { panic!("{:?}", report.failures) };
    assert_eq!(model, "vandal");
    assert!(reason.contains("weapons/vandal/standard/textures/nm.webp"), "{reason}");
    assert!(!Catalog::open(dir.path()).unwrap().weapons.contains_key("vandal"));

    let site = Recorded::default();
    let report = run(&site, dir.path(), &["vandal"]).unwrap();
    assert_eq!((report.updated, report.files), (vec!["vandal".to_owned()], 1));
    assert_eq!(*site.files_asked.lock().unwrap(), [texture]);
}

#[test]
fn an_unknown_name_is_refused_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let error = run(&Recorded::default(), dir.path(), &["omen", "omenn"]).unwrap_err();
    assert_eq!(error.to_string(), "Le site n'a ni personnage ni arme nommé « omenn ».");
    assert!(files_in(dir.path()).is_empty());
}

#[test]
fn progress_goes_to_the_end_of_each_step() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Mutex::new(Vec::new());
    fetch(&Recorded::default(), dir.path(), &["spike".into()], |progress| seen.lock().unwrap().push(progress)).unwrap();
    let seen = seen.into_inner().unwrap();
    for (step, total) in [(Step::Pages, 1), (Step::Models, 1), (Step::Textures, 3)] {
        assert!(seen.contains(&Progress { step, done: total, total }), "{step:?} dans {seen:?}");
    }
}
