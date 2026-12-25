//! `aimlabs-training` : entraîne le détecteur du jeu, et regarde travailler un modèle.

mod review;

use std::io::Write;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aimlabs_detector::Size;
use aimlabs_training::{Options, train};
use anyhow::Context;
use clap::{Args, Parser, Subcommand, ValueEnum};

/// Le code de sortie habituel d'un programme arrêté par Ctrl+C.
const INTERRUPTED: u8 = 130;

#[derive(Parser)]
#[command(version, about = "Entraîne le détecteur du jeu, sur des images que le jeu dessine lui-même.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Le dossier des personnages et des armes [par défaut : assets/ka, ici ou dans un dossier au-dessus]
    #[arg(long, global = true, value_name = "DOSSIER")]
    assets: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Entraîne un modèle, sur une carte NVIDIA ; interrompu, la même commande le reprend
    Train(TrainArgs),
    /// Juge un modèle dans les conditions du jeu, et dessine ce qu'il voit
    Review(review::ReviewArgs),
}

#[derive(Args)]
struct TrainArgs {
    /// Son nom : des lettres sans accent, des chiffres, des tirets et des soulignés
    #[arg(long)]
    name: String,
    /// Combien de lots de 64 images apprendre
    #[arg(long, default_value_t = aimlabs_training::STEPS, value_parser = lots)]
    steps: u32,
    /// Le modèle dont partir : livré avec le jeu, ou du dossier des modèles [par défaut : de zéro]
    #[arg(long, value_name = "MODÈLE")]
    from: Option<String>,
    /// La taille du réseau, si on part de zéro
    #[arg(long, value_enum, default_value_t = Network::Small)]
    size: Network,
    /// Où écrire le modèle
    #[arg(long, value_name = "DOSSIER")]
    models: PathBuf,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Network {
    #[value(name = "petit")]
    Small,
    #[value(name = "grand")]
    Large,
}

fn lots(text: &str) -> Result<u32, &'static str> {
    text.parse().ok().filter(|lots| *lots > 0).ok_or("il faut un nombre entier, d'au moins 1")
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let done = find_assets(cli.assets).and_then(|assets| match cli.command {
        Command::Train(args) => run_training(args, assets),
        Command::Review(args) => review::run(&args, &assets).map(|()| ExitCode::SUCCESS),
    });
    done.unwrap_or_else(|error| {
        eprintln!("aimlabs-training : {error:#}");
        ExitCode::FAILURE
    })
}

/// Entraîne, en disant chaque progrès au labo sur une ligne de JSON.
fn run_training(args: TrainArgs, assets: PathBuf) -> anyhow::Result<ExitCode> {
    let size = match args.size {
        Network::Small => Size::Small,
        Network::Large => Size::Large,
    };
    let options = Options { name: args.name, steps: args.steps, from: args.from, size, models: args.models, assets };
    let stop = Arc::new(AtomicBool::new(false));
    let asked = stop.clone();
    ctrlc::set_handler(move || asked.store(true, Ordering::Relaxed))?;
    let model = train(&options, |progress| {
        let line = serde_json::to_string(&progress).expect("un progrès s'écrit en JSON");
        // Personne n'écoute plus : le labo est parti.
        let heard = writeln!(std::io::stdout(), "{line}").is_ok();
        if heard && !stop.load(Ordering::Relaxed) { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    })?;
    if model.is_some() {
        return Ok(ExitCode::SUCCESS);
    }
    eprintln!("Interrompu. La même commande reprendra l'entraînement où il en est.");
    Ok(ExitCode::from(INTERRUPTED))
}

/// Le dossier demandé ; sinon `assets/ka`, cherché ici puis dans chaque dossier au-dessus.
fn find_assets(asked: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    if let Some(folder) = asked {
        return Ok(folder);
    }
    let here = std::env::current_dir().context("le dossier courant n'existe plus")?;
    let found = here.ancestors().map(|folder| folder.join("assets/ka")).find(|folder| folder.is_dir());
    found.context("assets/ka n'est ni ici ni au-dessus : dis où il est avec --assets")
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_holds_together() {
        Cli::command().debug_assert();
    }

    #[test]
    fn the_lab_can_start_a_training() {
        let line = "aimlabs-training train --name tete --steps 500 --from petit --models modeles";
        let Command::Train(args) = Cli::parse_from(line.split(' ')).command else { panic!("ce n'est pas `train`") };
        assert_eq!((args.name.as_str(), args.steps, args.from.as_deref()), ("tete", 500, Some("petit")));
    }

    #[test]
    fn the_assets_of_the_repository_are_found_from_inside_it() {
        // Les tests se lancent depuis le dossier du crate.
        assert!(find_assets(None).unwrap().join("catalog.json").is_file());
        assert_eq!(find_assets(Some("ailleurs".into())).unwrap(), PathBuf::from("ailleurs"));
    }
}
