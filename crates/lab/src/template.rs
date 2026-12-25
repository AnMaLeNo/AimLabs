//! Un nouveau bot : une copie de l'exemple, à son nom.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{ApiError, reason};
use crate::id::random;

/// Le dossier de l'exemple, et le nom sous lequel il se présente au jeu.
const EXAMPLE: &str = "debutant";
const EXAMPLE_TITLE: &str = "Débutant";

/// Les dossiers que cargo crée dans `target/` : un programme de ce nom lui fait refuser tout le dépôt.
const RESERVED: [&str; 4] = ["build", "deps", "examples", "incremental"];

/// Crée le bot `name` parmi les autres, et rend son dossier.
pub fn create(bots: &Path, name: &str) -> Result<PathBuf, ApiError> {
    let place = bots.join(name);
    let taken = || ApiError::conflict(format!("Il y a déjà un bot « {name} »."));
    if !is_crate_name(name) {
        return Err(ApiError::invalid(format!(
            "« {name} » ne peut pas être le nom d'un bot : il faut des minuscules, des chiffres et des tirets, en \
             commençant par une lettre."
        )));
    }
    if place.exists() || bots.join(format!("{name}.toml")).exists() {
        return Err(taken());
    }
    if RESERVED.contains(&name) || packages(bots).iter().any(|package| package == name) {
        return Err(ApiError::conflict(format!(
            "« {name} » sert déjà à autre chose dans ce dépôt : choisis un autre nom."
        )));
    }
    let example = bots.join(EXAMPLE);
    if !example.is_dir() {
        return Err(ApiError::conflict(format!("L'exemple à copier n'est plus là : {}.", example.display())));
    }
    // Préparé à côté, puis mis en place d'un coup : cargo refuse tout le dépôt tant qu'un de ses dossiers est incomplet.
    let draft = bots.with_file_name(format!(".bot-{}", random(8)));
    let made = copy(&example, &draft, name).and_then(|()| fs::rename(&draft, &place));
    made.map_err(|error| {
        let _ = fs::remove_dir_all(&draft);
        match error.kind() {
            io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::AlreadyExists => taken(),
            _ => ApiError::internal(format!("{} n'a pas pu être créé : {}.", place.display(), reason(&error))),
        }
    })?;
    Ok(place)
}

fn is_crate_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name.len() <= 64
}

/// Les programmes et les bibliothèques de ce dépôt : cargo n'en veut pas deux du même nom.
fn packages(bots: &Path) -> Vec<String> {
    #[derive(Deserialize, Default)]
    struct Lock {
        package: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        /// D'où elle vient, pour celles des autres.
        source: Option<String>,
    }
    let lock = fs::read_to_string(bots.with_file_name("Cargo.lock")).unwrap_or_default();
    let Lock { package } = toml::from_str(&lock).unwrap_or_default();
    package.into_iter().filter(|package| package.source.is_none()).map(|package| package.name).collect()
}

/// Copie ce qui fait un bot, sans les essais de l'exemple ni leurs images.
fn copy(example: &Path, place: &Path, name: &str) -> io::Result<()> {
    fs::create_dir_all(place.join("src"))?;
    fs::write(place.join("Cargo.toml"), manifest(&fs::read_to_string(example.join("Cargo.toml"))?, name))?;
    fs::write(place.join("bot.toml"), description(name))?;
    for entry in fs::read_dir(example.join("src"))? {
        let file = entry?.file_name();
        if file == "tests.rs" {
            continue;
        }
        let text = fs::read_to_string(example.join("src").join(&file))?;
        let text = if file == "main.rs" { program(&text, name) } else { text };
        fs::write(place.join("src").join(&file), text)?;
    }
    Ok(())
}

/// Le `Cargo.toml` de l'exemple, au nom de la copie et avec une version à elle : celle de l'exemple est celle du jeu.
fn manifest(example: &str, name: &str) -> String {
    let mut copy = String::new();
    let mut section = "";
    for line in example.lines() {
        if line.starts_with('[') {
            section = line;
        }
        let key = line.split(['=', '.']).next().unwrap_or_default().trim();
        match (section, key) {
            // Ce qu'il ne fallait qu'aux essais ; et c'est `bot.toml` qui dit ce que fait un bot.
            ("[dev-dependencies]", _) | ("[package]", "description") => continue,
            ("[package]", "name") => copy += &format!("name = \"{name}\""),
            ("[package]", "version") => {
                copy +=
                    "# À augmenter quand il change : l'interface classe chaque version à part.\nversion = \"0.1.0\"";
            }
            _ => copy += line,
        }
        copy += "\n";
    }
    copy
}

fn description(name: &str) -> String {
    format!(
        "name = \"{name}\"\n\
         description = \"Parti de l'exemple. Ce qu'il fait maintenant se dit dans bots/{name}/bot.toml.\"\n\
         run = [\"cargo\", \"run\", \"--release\", \"--quiet\", \"-p\", \"{name}\"]\n"
    )
}

fn program(example: &str, name: &str) -> String {
    // Les essais de l'exemple portent sur sa détection à lui.
    let program = example.split("\n#[cfg(test)]").next().unwrap_or_default().trim_end();
    let (_title, program) = program.split_once('\n').unwrap_or_default();
    let program = program.replace(&format!("Bot::new(\"{EXAMPLE_TITLE}\")"), &format!("Bot::new(\"{name}\")"));
    format!("//! {name}, parti de l'exemple « {EXAMPLE_TITLE} » : à toi de le réécrire.\n{program}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les vrais bots du dépôt, exemple compris.
    fn real() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bots")
    }

    #[test]
    fn a_new_bot_is_the_example_under_its_own_name() {
        let elsewhere = tempfile::tempdir().unwrap();
        let place = elsewhere.path().join("mon-bot");
        copy(&real().join(EXAMPLE), &place, "mon-bot").unwrap();
        let read = |file: &str| fs::read_to_string(place.join(file)).unwrap();

        let program = read("src/main.rs");
        assert!(program.contains("Bot::new(\"mon-bot\")") && !program.contains("cfg(test)"), "{program}");
        assert_eq!(program.matches(EXAMPLE_TITLE).count(), 1, "il ne cite l'exemple que dans sa première ligne");
        // Chaque module cité est venu avec lui.
        for module in program.lines().filter_map(|line| line.strip_prefix("mod ")?.strip_suffix(';')) {
            assert!(place.join(format!("src/{module}.rs")).exists(), "{module}");
        }

        let [ours, example] =
            [read("Cargo.toml"), fs::read_to_string(real().join(EXAMPLE).join("Cargo.toml")).unwrap()]
                .map(|text| toml::from_str::<toml::Table>(&text).unwrap());
        let package = |key: &str| ours["package"].get(key).and_then(|value| value.as_str());
        assert_eq!(
            (package("name"), package("version"), package("description")),
            (Some("mon-bot"), Some("0.1.0"), None)
        );
        assert_eq!((ours.get("dev-dependencies"), &ours["dependencies"]), (None, &example["dependencies"]));

        let bot: toml::Table = toml::from_str(&read("bot.toml")).unwrap();
        assert_eq!(bot["name"].as_str(), Some("mon-bot"));
        assert_eq!(bot["run"].as_array().unwrap().last().unwrap().as_str(), Some("mon-bot"));
        assert!(!read("bot.toml").contains(EXAMPLE));
    }

    #[test]
    fn a_name_must_suit_cargo() {
        assert!(is_crate_name("tireur-2"));
        for name in ["", "2tireur", "Tireur", "mon bot", "../ailleurs", "é", &"a".repeat(65)] {
            assert!(!is_crate_name(name), "{name}");
        }
        for name in ["build", "aimlabs-core", "simsimd", "debutant"] {
            assert_eq!(create(&real(), name).unwrap_err().status, 409, "{name}");
        }
    }
}
