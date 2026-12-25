//! Le labo : l'ouvrir pour le jeu, ou seul.

use aimlabs_assets::Catalog;
use aimlabs_lab::api::{AgentInfo, WeaponInfo};
use aimlabs_lab::{DEFAULT_PORT, Lab, LabOptions};
use anyhow::Context;
use clap::Args;

use crate::home::Home;

#[derive(Args)]
pub struct LabArgs {
    /// Port de l'interface ; un autre est pris s'il est occupé
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
}

/// Ouvre l'interface et attend qu'on l'interrompe.
pub fn run(home: &Home, args: &LabArgs) -> anyhow::Result<()> {
    let catalog = Catalog::open(home.assets())?;
    let lab = open(home, &catalog, args.port)?;
    println!("L'interface est sur {}. Ctrl+C pour la fermer.", lab.serve()?.url);
    let (stop, stopped) = std::sync::mpsc::channel();
    ctrlc::set_handler(move || {
        // Un second Ctrl+C pendant la fermeture n'a plus personne à prévenir.
        let _ = stop.send(());
    })?;
    stopped.recv()?;
    Ok(())
}

pub fn open(home: &Home, catalog: &Catalog, port: u16) -> anyhow::Result<Lab> {
    let program = std::env::current_exe().context("le programme ne sait pas où il est")?;
    Ok(Lab::open(LabOptions {
        data_dir: home.data.clone(),
        bots_dir: home.bots(),
        port,
        catalog: choices(catalog),
        builtin_models: Vec::new(),
        trainer: vec![program.into(), "detector".into(), "train".into()],
    })?)
}

/// Ce que l'interface propose : tous les personnages, et les armes qu'on peut tenir.
fn choices(catalog: &Catalog) -> aimlabs_lab::Catalog {
    let agents = catalog.agents.iter().map(|(slug, agent)| AgentInfo { slug: slug.clone(), name: agent.name.clone() });
    let weapons = catalog.weapons.iter().filter_map(|(slug, weapon)| {
        let held = weapon.held.as_ref()?;
        Some(WeaponInfo {
            slug: slug.clone(),
            name: weapon.name.clone(),
            automatic: held.automatic,
            shots_per_second: held.fire_rate,
        })
    });
    aimlabs_lab::Catalog { agents: agents.collect(), weapons: weapons.collect() }
}
