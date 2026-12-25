//! Le labo : l'ouvrir pour le jeu, ou seul.

use std::ffi::OsString;

use aimlabs_assets::Catalog;
use aimlabs_detector::Model;
use aimlabs_lab::api::{AgentInfo, ModelInfo, WeaponInfo};
use aimlabs_lab::{DEFAULT_PORT, Lab, LabOptions, ModelHeader};
use clap::Args;

use crate::french::number;
use crate::home::Home;

#[derive(Args)]
pub struct LabArgs {
    /// Port de l'interface ; un autre est pris s'il est occupé [par défaut : 4646]
    #[arg(long, value_name = "PORT", value_parser = number::<u16>, default_value_t = DEFAULT_PORT, hide_default_value = true)]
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
    Ok(Lab::open(LabOptions {
        data_dir: home.data.clone(),
        bots_dir: home.bots(),
        port,
        catalog: choices(catalog),
        builtin_models: builtin_models(),
        trainer: trainer(home),
    })?)
}

fn builtin_models() -> Vec<ModelInfo> {
    let models = Model::BUILTIN.iter().filter_map(|name| Model::builtin(name).ok());
    let info = |model: Model| {
        let card = model.card();
        let ModelHeader { created_at, parameters, steps, evaluation } = ModelHeader::from(card);
        ModelInfo { id: card.name.clone(), created_at, builtin: true, parameters, steps, evaluation }
    };
    models.map(info).collect()
}

/// L'entraînement est un programme à part, que cargo compile à la première demande, comme les bots : le jeu n'a pas à
/// porter de quoi calculer sur une carte NVIDIA.
fn trainer(home: &Home) -> Vec<OsString> {
    let mut command: Vec<OsString> = ["cargo", "run", "--release", "--quiet"].map(OsString::from).into();
    command.extend(["--manifest-path".into(), home.manifest().into()]);
    command.extend(["-p", "aimlabs-training", "--", "train", "--assets"].map(OsString::from));
    command.push(home.assets().into());
    command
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
            reach: held.reach(),
        })
    });
    aimlabs_lab::Catalog { agents: agents.collect(), weapons: weapons.collect() }
}
