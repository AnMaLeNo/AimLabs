//! `aimlabs new-bot` : le labo copie l'exemple, comme il le ferait depuis l'interface.

use anyhow::Error;
use clap::Args;

use crate::home::Home;

#[derive(Args)]
pub struct NewBotArgs {
    /// Son nom : des minuscules, des chiffres et des tirets
    #[arg(value_name = "NOM")]
    name: String,
}

pub fn create(home: &Home, NewBotArgs { name }: &NewBotArgs) -> anyhow::Result<()> {
    let place = aimlabs_lab::new_bot(&home.bots(), name).map_err(Error::msg)?;
    println!("{} est prêt. Réécris src/main.rs, puis lance-le depuis l'interface ou avec :", place.display());
    println!("  cargo run --release -p {name}");
    Ok(())
}
