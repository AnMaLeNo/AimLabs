//! Le jeu, dans sa fenêtre.

use aimlabs_assets::Catalog;
use aimlabs_game::{GameOptions, Surface};
use aimlabs_lab::DEFAULT_PORT;
use clap::Args;

use crate::home::Home;
use crate::lab;

#[derive(Args)]
pub struct PlayArgs {
    /// Lance ce programme de visée avec le jeu (le nom de son dossier dans bots/)
    #[arg(long, value_name = "PROGRAMME")]
    bot: Option<String>,
    /// Port de l'interface ; un autre est pris s'il est occupé
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Port où les programmes de visée se connectent
    #[arg(long, default_value_t = aimlabs_bridge::wire::DEFAULT_PORT)]
    bot_port: u16,
}

impl Default for PlayArgs {
    fn default() -> Self {
        Self { bot: None, port: DEFAULT_PORT, bot_port: aimlabs_bridge::wire::DEFAULT_PORT }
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
