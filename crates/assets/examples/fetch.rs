//! Télécharge les modèles qui manquent et refait le catalogue :
//!
//! ```sh
//! cargo run --release -p aimlabs-assets --example fetch -- assets/ka [jett vandal …]
//! ```
//!
//! Les pages lues restent dans `.ka_cache/` : pour mettre au point, relancer ne les redemande pas au site.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use aimlabs_assets::{KingdomArchives, Progress, Reason, Site, fetch};

/// Le site, dont on garde les pages (et pas les fichiers, qui vont à leur place définitive).
struct Remembered {
    site: KingdomArchives,
    pages: PathBuf,
}

impl Site for Remembered {
    fn get(&self, path: &str) -> Result<Option<Vec<u8>>, Reason> {
        if path.starts_with("uploads/") {
            return self.site.get(path);
        }
        let name = path.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_");
        let kept = self.pages.join(format!("{name}.html"));
        if !kept.exists() {
            // Une page qui n'existe pas se retient aussi : c'est un fichier vide.
            fs::write(&kept, self.site.get(path)?.unwrap_or_default())?;
        }
        Ok(Some(fs::read(kept)?).filter(|page| !page.is_empty()))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let dir = arguments.next().ok_or("Où sont les modèles ? (par exemple assets/ka)")?;
    let only: Vec<String> = arguments.collect();
    let site = Remembered { site: KingdomArchives::new(), pages: ".ka_cache/pages".into() };
    fs::create_dir_all(&site.pages)?;
    let report =
        fetch(&site, Path::new(&dir), &only, |Progress { step, done, total }| eprintln!("{step:?} {done}/{total}"))?;
    println!("{} modèles au catalogue, {} fichiers téléchargés.", report.updated.len(), report.files);
    for remark in &report.remarks {
        println!("À savoir : {remark}");
    }
    for (model, reason) in &report.failures {
        println!("Échec : {model}. {reason}");
    }
    Ok(())
}
