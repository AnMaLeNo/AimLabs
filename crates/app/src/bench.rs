//! Une épreuve lancée du terminal, sans fenêtre : de quoi comparer deux versions d'un programme, ou dix réglages.

use std::cell::Cell;
use std::ops::ControlFlow;
use std::rc::Rc;
use std::str::FromStr;
use std::time::{Duration, Instant};

use aimlabs_assets::Catalog;
use aimlabs_core::bench::{
    AimConfig, AimHeight, BenchConfig, Case, CrossingConfig, CrossingSpeeds, CrossingSuccess, SituationsConfig,
};
use aimlabs_core::params::ParamValue;
use aimlabs_game::{GameOptions, Surface, Trial, Watch};
use aimlabs_lab::BotWatch;
use aimlabs_lab::api::BotProgramState;
use anyhow::{Context, bail};
use clap::{Args, Subcommand};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::home::Home;
use crate::{lab, runs};

#[derive(Args)]
pub struct BenchArgs {
    #[command(subcommand)]
    bench: Bench,
    #[command(flatten)]
    how: How,
}

#[derive(Subcommand)]
enum Bench {
    /// La cible passe sous le réticule, de plus en plus vite : jusqu'à quelle vitesse le programme la touche-t-il ?
    Crossing(CrossingArgs),
    /// Dix situations de partie, la vue bougée par un joueur simulé : le programme tire-t-il au bon moment ?
    Situations(SituationsArgs),
    /// La cible apparaît loin du réticule, puis se déplace : le programme sait-il l'atteindre et la suivre ?
    Aim(AimArgs),
}

/// Qui la passe, et dans quelles conditions.
#[derive(Args)]
struct How {
    /// Le programme qui la passe (son dossier dans bots/) [par défaut : on attend qu'un programme se connecte]
    #[arg(long, global = true, value_name = "PROGRAMME", conflicts_with = "ceiling")]
    bot: Option<String>,
    /// Le jeu la passe lui-même, en sachant tout : on ne peut pas faire mieux
    #[arg(long, global = true)]
    ceiling: bool,
    /// Un paramètre du programme, pour cette fois : --param confidence=0.6
    #[arg(long, global = true, value_name = "NOM=VALEUR", requires = "bot")]
    param: Vec<Param>,
    /// Taille de l'écran simulé
    #[arg(long, global = true, value_name = "LARGEURxHAUTEUR", default_value = "2560x1440")]
    view: Size,
    /// Dans la fenêtre du jeu, pour la regarder
    #[arg(long, global = true)]
    window: bool,
    /// Le personnage qui sert de cible
    #[arg(long, global = true)]
    target: Option<String>,
    #[arg(long, global = true, help = "L'arme en main")]
    weapon: Option<String>,
    /// Autorise les programmes d'une autre machine à se connecter
    #[arg(long, global = true)]
    remote: bool,
    /// Écrit le résultat entier en JSON sur la sortie
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Args)]
struct CrossingArgs {
    /// Ce qui fait un passage réussi : seen, hit ou oneBullet
    #[arg(long, value_parser = json_name::<CrossingSuccess>)]
    success: Option<CrossingSuccess>,
    /// Une vitesse fixe, en m/s, au lieu de chercher la limite
    #[arg(long)]
    speed: Option<f32>,
    /// Passages par distance et par hauteur
    #[arg(long)]
    passes: Option<u32>,
    /// Distances de la cible, en mètres : 5,10,20
    #[arg(long, value_delimiter = ',')]
    distances: Vec<f32>,
    /// Où passe le réticule : head, chest, pelvis, knees, feet
    #[arg(long, value_delimiter = ',', value_parser = json_name::<AimHeight>)]
    heights: Vec<AimHeight>,
}

#[derive(Args)]
struct SituationsArgs {
    /// Les situations : flickSide, peekHeld, crossHeld… [par défaut : toutes]
    #[arg(long, value_delimiter = ',', value_parser = json_name::<Case>)]
    cases: Vec<Case>,
    /// Essais par situation
    #[arg(long)]
    trials: Option<u32>,
}

#[derive(Args)]
struct AimArgs {
    /// Nombre d'apparitions à rejoindre
    #[arg(long)]
    acquisitions: Option<u32>,
    /// Distances de la cible, en mètres : 8,15,25
    #[arg(long, value_delimiter = ',')]
    distances: Vec<f32>,
}

pub fn run(home: &Home, args: BenchArgs) -> anyhow::Result<()> {
    let How { bot, ceiling, param, view, window, target, weapon, remote, json } = args.how;
    let catalog = Catalog::open(home.assets())?;
    for (kind, name, known) in [
        ("un personnage", &target, catalog.agents.keys().collect::<Vec<_>>()),
        (
            "une arme",
            &weapon,
            catalog.weapons.iter().filter(|(_, weapon)| weapon.held.is_some()).map(|(slug, _)| slug).collect(),
        ),
    ] {
        if let Some(name) = name.as_ref().filter(|name| !known.contains(name)) {
            bail!("« {name} » n'est pas {kind} du jeu ; il y a {}", join(&known));
        }
    }
    let bench = config(args.bench, target, weapon);
    bench.check()?;

    let lab = lab::open(home, &catalog, 0)?;
    let mut settings = lab.settings();
    settings.network.remote_bots = remote;
    if let Some(bot) = &bot {
        let chosen = settings.bot_params.entry(program_name(home, bot)?).or_default();
        chosen.extend(param.into_iter().map(|Param { id, value }| (id, value)));
    }
    let surface = if window { Surface::Window } else { Surface::Offscreen { size: view.0 } };
    if bot.is_none() && !ceiling {
        eprintln!("L'épreuve commencera quand un programme de visée se connectera.");
    }
    let lost = Rc::new(Cell::new(false));
    let watch = bot.as_ref().map(|bot| stop_without(lab.watch_bot(bot), lost.clone()));
    let run = aimlabs_game::run(
        &lab,
        GameOptions {
            surface,
            settings,
            catalog,
            bot_port: if remote || bot.is_none() { aimlabs_bridge::wire::DEFAULT_PORT } else { 0 },
            interface: None,
            bot,
            trial: Some(Trial { bench, oracle: ceiling }),
            watch,
        },
    )?;
    if lost.get() {
        bail!("le programme s'est arrêté avant la fin de l'épreuve ; ce qu'il a dit est plus haut");
    }
    let run = run.context("l'épreuve s'est arrêtée avant d'avoir rien mesuré")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&run)?);
    } else {
        runs::print(&run);
    }
    Ok(())
}

/// Ferme le jeu quand le programme qui passe l'épreuve n'est plus là : il l'attendrait sans fin.
fn stop_without(bot: BotWatch, lost: Rc<Cell<bool>>) -> Watch {
    let mut started = false;
    let mut looked = Instant::now();
    Box::new(move |_| {
        if looked.elapsed() < Duration::from_millis(200) {
            return ControlFlow::Continue(());
        }
        looked = Instant::now();
        match bot.state() {
            BotProgramState::Building | BotProgramState::Running => started = true,
            BotProgramState::Failed { .. } => lost.set(true),
            BotProgramState::Stopped => lost.set(started),
        }
        if lost.get() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    })
}

/// L'épreuve par défaut, avec ce que la ligne de commande y change.
fn config(bench: Bench, target: Option<String>, weapon: Option<String>) -> BenchConfig {
    match bench {
        Bench::Crossing(args) => {
            let usual = CrossingConfig::default();
            let speeds = match (args.speed, usual.speeds) {
                (Some(speed), usual) => CrossingSpeeds::Fixed { passes: args.passes.unwrap_or(usual.passes()), speed },
                (None, CrossingSpeeds::Limit { passes, slowest, fastest }) => {
                    CrossingSpeeds::Limit { passes: args.passes.unwrap_or(passes), slowest, fastest }
                }
                (None, fixed) => fixed,
            };
            BenchConfig::Crossing(CrossingConfig {
                success: args.success.unwrap_or(usual.success),
                speeds,
                distances: or(args.distances, usual.distances),
                heights: or(args.heights, usual.heights),
                target: target.unwrap_or(usual.target),
                weapon: weapon.unwrap_or(usual.weapon),
            })
        }
        Bench::Situations(args) => {
            let usual = SituationsConfig::default();
            BenchConfig::Situations(SituationsConfig {
                cases: or(args.cases, usual.cases),
                trials: args.trials.unwrap_or(usual.trials),
                target: target.unwrap_or(usual.target),
                weapon: weapon.unwrap_or(usual.weapon),
                ..SituationsConfig::default()
            })
        }
        Bench::Aim(args) => {
            let usual = AimConfig::default();
            BenchConfig::Aim(AimConfig {
                acquisitions: args.acquisitions.unwrap_or(usual.acquisitions),
                distances: or(args.distances, usual.distances),
                target: target.unwrap_or(usual.target),
                weapon: weapon.unwrap_or(usual.weapon),
                ..AimConfig::default()
            })
        }
    }
}

fn or<T>(given: Vec<T>, usual: Vec<T>) -> Vec<T> {
    if given.is_empty() { usual } else { given }
}

fn join(names: &[&String]) -> String {
    names.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(", ")
}

/// Le nom sous lequel le jeu garde les paramètres d'un programme : celui de son `bot.toml`.
fn program_name(home: &Home, id: &str) -> anyhow::Result<String> {
    #[derive(Deserialize)]
    struct Manifest {
        name: String,
    }
    let path = home.bots().join(id).join("bot.toml");
    let text = std::fs::read_to_string(&path).with_context(|| format!("aucun programme ne s'appelle {id}"))?;
    let manifest: Manifest = toml::from_str(&text).with_context(|| format!("{} est illisible", path.display()))?;
    Ok(manifest.name)
}

/// Une valeur sous le nom qu'elle a dans les fichiers et dans l'interface (`oneBullet`).
fn json_name<T: DeserializeOwned>(name: &str) -> Result<T, String> {
    serde_json::from_value(name.into()).map_err(|error| error.to_string())
}

#[derive(Debug, Clone, PartialEq)]
struct Param {
    id: String,
    value: ParamValue,
}

impl FromStr for Param {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (id, value) = text.split_once('=').ok_or("il faut nom=valeur")?;
        let value = match (value.parse(), value.parse()) {
            (Ok(on), _) => ParamValue::Toggle(on),
            (_, Ok(number)) => ParamValue::Number(number),
            _ => ParamValue::Choice(value.to_owned()),
        };
        Ok(Self { id: id.to_owned(), value })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Size([u32; 2]);

impl FromStr for Size {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let size = text.split_once('x').and_then(|(width, height)| Some([width.parse().ok()?, height.parse().ok()?]));
        size.filter(|size| size.iter().all(|side| (64..=8192).contains(side)))
            .map(Self)
            .ok_or_else(|| "il faut une taille comme 2560x1440".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parameter_takes_the_kind_its_value_has() {
        let value = |text: &str| text.parse::<Param>().unwrap().value;
        assert_eq!(value("anticipate=false"), ParamValue::Toggle(false));
        assert_eq!(value("confidence=0.6"), ParamValue::Number(0.6));
        assert_eq!(value("zone=head"), ParamValue::Choice("head".into()));
        assert!("confidence".parse::<Param>().is_err());
    }

    #[test]
    fn a_screen_size_is_read_or_refused() {
        assert_eq!("1920x1080".parse(), Ok(Size([1920, 1080])));
        for nonsense in ["1920", "1920x", "0x0", "axb", "99999x99999"] {
            assert!(nonsense.parse::<Size>().is_err(), "{nonsense}");
        }
    }

    #[test]
    fn a_fixed_speed_replaces_the_search_for_the_limit() {
        let args =
            CrossingArgs { success: None, speed: Some(12.0), passes: None, distances: vec![10.0], heights: vec![] };
        let BenchConfig::Crossing(config) = config(Bench::Crossing(args), None, Some("vandal".into())) else {
            panic!("ce n'est pas une traversée");
        };
        assert_eq!(config.speeds, CrossingSpeeds::Fixed { passes: 24, speed: 12.0 });
        assert_eq!((config.distances, config.weapon.as_str()), (vec![10.0], "vandal"));
        assert_eq!(config.heights, CrossingConfig::default().heights);
    }
}
