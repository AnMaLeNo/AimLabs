//! `aimlabs` : le jeu, son labo, et leur ligne de commande.

mod assets;
mod bench;
mod bots;
mod home;
mod lab;
mod play;
mod runs;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::home::Home;

#[derive(Parser)]
#[command(version, about = "Un FPS dont le vrai jeu est d'écrire sa propre aide à la visée.")]
struct Cli {
    #[command(flatten)]
    place: Place,
    #[command(subcommand)]
    command: Option<Command>,
}

/// Où sont les choses.
#[derive(Args)]
struct Place {
    /// Où garder réglages, résultats, parties et modèles [par défaut : le dossier de données de ta session]
    #[arg(long, global = true, value_name = "DOSSIER")]
    data: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Ouvre le jeu (c'est aussi ce que fait aimlabs tout court)
    Play(play::PlayArgs),
    /// Passe une épreuve et dit ce qu'elle a mesuré
    Bench(Box<bench::BenchArgs>),
    /// Ouvre l'interface sans le jeu : relire des résultats, entraîner le détecteur
    Lab(lab::LabArgs),
    /// Liste les résultats gardés, ou montre celui qu'on nomme
    Runs(runs::RunsArgs),
    /// Crée un programme de visée à partir de l'exemple
    NewBot(bots::NewBotArgs),
    /// Télécharge les personnages et les armes qui manquent
    FetchAssets(assets::FetchArgs),
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,aimlabs=info,aimlabs_lab=info,bot=info".into()),
        )
        .without_time()
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("aimlabs : {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let home = Home::find(cli.place.data)?;
    match cli.command.unwrap_or_else(|| Command::Play(play::PlayArgs::default())) {
        Command::Play(args) => play::run(&home, args),
        Command::Bench(args) => bench::run(&home, *args),
        Command::Lab(args) => lab::run(&home, &args),
        Command::Runs(args) => runs::run(&home, &args),
        Command::NewBot(args) => bots::create(&home, &args),
        Command::FetchAssets(args) => assets::fetch(&home, &args),
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_holds_together() {
        Cli::command().debug_assert();
    }
}
