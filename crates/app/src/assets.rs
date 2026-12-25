//! Le téléchargement des personnages et des armes.

use aimlabs_assets::{KingdomArchives, Progress, Step};
use anyhow::bail;
use clap::Args;

use crate::home::Home;

#[derive(Args)]
pub struct FetchArgs {
    /// Seulement ceux-là (jett, vandal…) [par défaut : tous]
    #[arg(value_name = "NOM")]
    names: Vec<String>,
}

pub fn fetch(home: &Home, args: &FetchArgs) -> anyhow::Result<()> {
    let report = aimlabs_assets::fetch(&KingdomArchives::new(), &home.assets(), &args.names, |progress| {
        let Progress { step, done, total } = progress;
        // Une ligne de temps en temps, pas une par fichier.
        if done % 20 == 0 || done == total {
            let what = match step {
                Step::Pages => "Pages lues",
                Step::Models => "Modèles",
                Step::Textures => "Textures",
            };
            println!("{what} : {done} sur {total}");
        }
    })?;
    println!("{} modèles au catalogue, {} fichiers téléchargés.", report.updated.len(), report.files);
    for remark in &report.remarks {
        println!("À savoir : {remark}");
    }
    for (model, reason) in &report.failures {
        eprintln!("{model} : {reason}");
    }
    if !report.failures.is_empty() {
        bail!("{} modèles n'ont pas pu être téléchargés ; relance la commande pour réessayer", report.failures.len());
    }
    Ok(())
}
