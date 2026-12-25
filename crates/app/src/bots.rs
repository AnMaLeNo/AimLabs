//! Un nouveau programme de visée : une copie de l'exemple, à son nom.

use std::fs;
use std::path::Path;

use anyhow::{Context, ensure};
use clap::Args;

use crate::home::Home;

const EXAMPLE: &str = "debutant";
const EXAMPLE_TITLE: &str = "Débutant";

#[derive(Args)]
pub struct NewBotArgs {
    /// Son nom : des minuscules, des chiffres et des tirets
    #[arg(value_name = "NOM")]
    name: String,
}

pub fn create(home: &Home, args: &NewBotArgs) -> anyhow::Result<()> {
    let name = &args.name;
    ensure!(
        is_crate_name(name),
        "« {name} » ne peut pas être un nom de programme : des minuscules, des chiffres et des tirets, en commençant par une lettre"
    );
    let bots = home.bots();
    let dir = bots.join(name);
    ensure!(!dir.exists(), "il y a déjà un programme {name} dans {}", bots.display());
    copy_example(&bots.join(EXAMPLE), &dir, name)
        .with_context(|| format!("le programme n'a pas pu être créé dans {}", dir.display()))?;
    println!("{} est prêt. Réécris src/main.rs, puis lance-le depuis l'interface ou avec :", dir.display());
    println!("  cargo run --release -p {name}");
    Ok(())
}

fn is_crate_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Copie ce qui fait un programme (pas les images des essais de l'exemple), à ce nom.
fn copy_example(example: &Path, dir: &Path, name: &str) -> anyhow::Result<()> {
    fs::create_dir_all(dir.join("src"))?;
    for file in ["Cargo.toml", "bot.toml", "src/main.rs"] {
        let text = fs::read_to_string(example.join(file))?;
        // Les essais de l'exemple sont dans son propre dossier et portent sur sa détection.
        let text = text.split("\n#[cfg(test)]").next().unwrap_or_default().trim_end();
        fs::write(dir.join(file), format!("{}\n", text.replace(EXAMPLE, name).replace(EXAMPLE_TITLE, name)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_bot_is_the_example_under_its_own_name() {
        let bots = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bots");
        let elsewhere = tempfile::tempdir().unwrap();
        let dir = elsewhere.path().join("mon-bot");
        copy_example(&bots.join(EXAMPLE), &dir, "mon-bot").unwrap();
        for file in ["Cargo.toml", "bot.toml", "src/main.rs"] {
            let text = fs::read_to_string(dir.join(file)).unwrap();
            assert!(!text.contains(EXAMPLE) && !text.contains(EXAMPLE_TITLE), "{file} cite encore l'exemple");
            assert!(!text.contains("cfg(test)"));
        }
        assert!(fs::read_to_string(dir.join("Cargo.toml")).unwrap().contains("name = \"mon-bot\""));
    }

    #[test]
    fn a_name_must_suit_cargo() {
        assert!(is_crate_name("tireur-2"));
        for name in ["", "2tireur", "Tireur", "mon bot", "../ailleurs"] {
            assert!(!is_crate_name(name), "{name}");
        }
    }
}
