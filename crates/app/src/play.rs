//! Le jeu, dans sa fenêtre.

use aimlabs_assets::Catalog;
use aimlabs_bridge::wire::DEFAULT_PORT as BOT_PORT;
use aimlabs_game::{GameOptions, Surface};
use aimlabs_lab::DEFAULT_PORT;
use clap::Args;

use crate::french::number;
use crate::home::Home;
use crate::lab;

#[derive(Args)]
pub struct PlayArgs {
    /// Lance ce bot avec le jeu (le nom de son dossier dans bots/)
    #[arg(long, value_name = "BOT")]
    bot: Option<String>,
    /// Port de l'interface ; un autre est pris s'il est occupé [par défaut : 4646]
    #[arg(long, value_name = "PORT", value_parser = number::<u16>, default_value_t = DEFAULT_PORT, hide_default_value = true)]
    port: u16,
    /// Port où les bots se connectent [par défaut : 7777]
    #[arg(long, value_name = "PORT", value_parser = number::<u16>, default_value_t = BOT_PORT, hide_default_value = true)]
    bot_port: u16,
}

impl Default for PlayArgs {
    fn default() -> Self {
        Self { bot: None, port: DEFAULT_PORT, bot_port: BOT_PORT }
    }
}

pub fn run(home: &Home, args: PlayArgs) -> anyhow::Result<()> {
    let catalog = Catalog::open(home.assets())?;
    let lab = lab::open(home, &catalog, args.port)?;
    let interface = lab.serve()?;
    println!("L'interface est aussi sur {}", interface.url);
    aimlabs_game::run(
        &lab,
        GameOptions {
            surface: Surface::Window,
            settings: lab.settings(),
            catalog,
            bot_port: args.bot_port,
            interface: Some(interface),
            bot: args.bot,
            trial: None,
            watch: None,
        },
    )?;
    Ok(())
}
