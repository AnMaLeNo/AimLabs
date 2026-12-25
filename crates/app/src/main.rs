//! `aimlabs` : le jeu, son labo, et leur ligne de commande.

mod assets;
mod bench;
mod bots;
mod french;
mod home;
mod lab;
mod play;
mod runs;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{ArgAction, Args, Parser, Subcommand};

use crate::home::Home;

#[derive(Parser)]
#[command(version, about = "Un FPS dont le vrai jeu est d'écrire sa propre aide à la visée.")]
#[command(disable_help_flag = true, disable_help_subcommand = true, disable_version_flag = true)]
struct Cli {
    #[command(flatten)]
    place: Place,
    /// Montre la version
    #[arg(short = 'V', long, action = ArgAction::Version)]
    version: Option<bool>,
    #[command(subcommand)]
    command: Option<Command>,
}

/// Ce que toute commande accepte, montré après ce qui lui est propre.
#[derive(Args)]
#[command(next_display_order = 200)]
struct Place {
    /// Où garder réglages, résultats, parties et modèles [par défaut : le dossier de données de ta session]
    #[arg(long, global = true, value_name = "DOSSIER")]
    data: Option<PathBuf>,
    /// Montre cette aide
    #[arg(short, long, global = true, action = ArgAction::Help)]
    help: Option<bool>,
}

#[derive(Subcommand)]
enum Command {
    /// Ouvre le jeu (c'est aussi ce que fait aimlabs tout court)
    Play(play::PlayArgs),
    /// Passe une épreuve et dit ce qu'elle a mesuré ; Ctrl+C l'arrête et garde ce qui est fait
    Bench(Box<bench::BenchArgs>),
    /// Ouvre l'interface sans le jeu : relire des résultats, entraîner le détecteur
    Lab(lab::LabArgs),
    /// Liste les résultats gardés, ou montre celui qu'on nomme
    Runs(runs::RunsArgs),
    /// Crée un bot à partir de l'exemple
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
    match run(french::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("aimlabs : {}", explain(&error));
            ExitCode::FAILURE
        }
    }
}

/// L'erreur et ses causes. Beaucoup de nos messages citent déjà la leur : elle ne se dit pas deux fois.
fn explain(error: &anyhow::Error) -> String {
    error.chain().map(ToString::to_string).fold(String::new(), |said, cause| match said.as_str() {
        "" => cause,
        said if said.contains(&cause) => said.to_owned(),
        said => format!("{said} : {cause}"),
    })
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
    use anyhow::Context;
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_holds_together() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_cause_is_told_once() {
        let error = Err::<(), _>(std::io::Error::other("disque plein")).context("rien n'est gardé : disque plein");
        assert_eq!(explain(&error.unwrap_err()), "rien n'est gardé : disque plein");
        let error = Err::<(), _>(std::io::Error::other("disque plein")).context("rien n'est gardé");
        assert_eq!(explain(&error.unwrap_err()), "rien n'est gardé : disque plein");
    }
}
