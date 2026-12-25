//! Rust, pour ce qui se compile avant de tourner : les bots et l'entraînement.

use std::env::{self, consts::EXE_SUFFIX};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Le dossier où rustup pose son `cargo`, s'il y est. Rustup ne l'ajoute qu'au `PATH` des terminaux qu'il connaît : ailleurs
/// il manque, ou l'on trouve à sa place le `cargo` du système, trop vieux pour ce dépôt.
fn rustup() -> Option<PathBuf> {
    let home = env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| Some(env::home_dir()?.join(".cargo")))?;
    let folder = home.join("bin");
    folder.join(format!("cargo{EXE_SUFFIX}")).is_file().then_some(folder)
}

/// Le `PATH` de ce que lance le labo : le nôtre, derrière rustup.
pub fn search_path() -> OsString {
    let ours = env::var_os("PATH").unwrap_or_default();
    env::join_paths(rustup().into_iter().chain(env::split_paths(&ours))).unwrap_or(ours)
}

pub fn is_cargo(program: &OsStr) -> bool {
    Path::new(program).file_stem().is_some_and(|name| name == "cargo")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Build,
    Run,
}

/// Ce qu'il faut lancer, dans l'ordre. `cargo run` compile d'abord : on le fait à part, puisque tant que cela dure le
/// programme ne tourne pas encore. La vraie commande passe ensuite telle quelle, avec tout ce que cargo prépare pour elle.
pub fn stages(run: Vec<OsString>) -> impl Iterator<Item = (Stage, Vec<OsString>)> {
    let build = build_step(&run).map(|build| (Stage::Build, build));
    build.into_iter().chain([(Stage::Run, run)])
}

fn build_step(run: &[OsString]) -> Option<Vec<OsString>> {
    let (program, arguments) = run.split_first().filter(|(program, _)| is_cargo(program))?;
    // Après `--`, c'est au programme que cargo parle.
    let own = arguments.split(|argument| argument == "--").next()?;
    let verb = own.iter().position(|argument| argument == "run" || argument == "r")?;
    // Muette, une compilation de deux minutes passerait pour un blocage.
    let spoken = |argument: &&OsString| *argument != "--quiet" && *argument != "-q";
    let mut build = vec![program.clone()];
    build.extend_from_slice(&own[..verb]);
    build.push("build".into());
    build.extend(own[verb + 1..].iter().filter(spoken).cloned());
    Some(build)
}

/// Quoi faire quand cargo n'est nulle part.
pub const MISSING: &str = "Rust n'est pas installé : installe rustup depuis https://rustup.rs, puis recommence.";

/// Une ligne qu'écrit un cargo trop vieux pour ce qu'il doit compiler. Ces cargos-là sont déjà sortis : leurs phrases ne
/// changeront plus.
pub fn is_too_old(line: &str) -> bool {
    // Avant la 1.85, il ne sait pas même lire nos `Cargo.toml`.
    ["requires rustc", "`edition2024`", "`resolver` setting `3`"].iter().any(|sign| line.contains(sign))
}

/// Quoi faire quand il est trop vieux.
pub fn upgrade() -> &'static str {
    let rustup = format!("rustup{EXE_SUFFIX}");
    if env::split_paths(&search_path()).any(|folder| folder.join(&rustup).is_file()) {
        "Ton Rust est trop vieux : lance `rustup update`, puis recommence."
    } else {
        "Le Rust de ce système est trop vieux : installe rustup depuis https://rustup.rs, puis recommence. Le labo se servira du sien."
    }
}

/// Pourquoi cargo refuserait tout le dépôt. `bots/*` en fait partie : le premier de ces dossiers qui n'a pas de
/// `Cargo.toml` empêche de compiler tous les autres, et le jeu.
pub fn stray_folder(bots: &Path) -> Option<String> {
    let folders = std::fs::read_dir(bots).ok()?.flatten().filter(|entry| entry.path().is_dir());
    let mut strays: Vec<_> = folders.filter(|folder| !folder.path().join("Cargo.toml").exists()).collect();
    strays.sort_by_key(|folder| folder.file_name());
    // Le cas courant : tout est en ordre, et il n'y a rien d'autre à lire.
    if strays.is_empty() {
        return None;
    }
    let Manifest { workspace: Workspace { members, exclude } } =
        toml::from_str(&std::fs::read_to_string(bots.with_file_name("Cargo.toml")).ok()?).ok()?;
    let shown = bots.file_name()?.to_string_lossy();
    if !members.contains(&format!("{shown}/*")) {
        return None;
    }
    let names = strays.iter().map(|folder| folder.file_name().to_string_lossy().into_owned());
    let name = names.into_iter().find(|name| !exclude.contains(&format!("{shown}/{name}")))?;
    Some(format!(
        "{shown}/{name} n'a pas de Cargo.toml : tant que ce dossier est là, cargo refuse tout le dépôt, et ni les bots en \
         Rust ni le jeu ne se compilent. Sors-le de {shown}/ ; {shown}/README.md dit comment y décrire un bot d'un autre \
         langage."
    ))
}

#[derive(Deserialize)]
struct Manifest {
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Workspace {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_builds_before_it_runs() {
        let build = |run: &str| {
            let run: Vec<OsString> = run.split(' ').map(OsString::from).collect();
            build_step(&run).map(|build| build.join(OsStr::new(" ")).into_string().unwrap())
        };
        assert_eq!(build("cargo run --release --quiet -p tireur").as_deref(), Some("cargo build --release -p tireur"));
        assert_eq!(build("cargo +nightly r --bin run -- run --x").as_deref(), Some("cargo +nightly build --bin run"));
        assert_eq!(build("/opt/cargo.exe run").as_deref(), Some("/opt/cargo.exe build"));
        assert_eq!(build("cargo -- run"), None);
        assert_eq!(build("cargo xtask bot"), None);
        assert_eq!(build("python3 bot.py run"), None);
    }

    #[test]
    fn a_cargo_too_old_is_known_by_what_it_says() {
        for (version, line) in [
            ("1.93", "  aimlabs-detector@0.1.0 requires rustc 1.97.1"),
            ("1.84", "  feature `edition2024` is required"),
            ("1.75", "  `resolver` setting `3` is not valid, valid options are \"1\" or \"2\""),
        ] {
            assert!(is_too_old(line), "cargo {version}");
        }
        assert!(!is_too_old("error[E0425]: cannot find value `rustc` in this scope"));
    }

    #[test]
    fn a_folder_cargo_would_choke_on_is_named() {
        let scratch = tempfile::tempdir().unwrap();
        let (root, bots) = (scratch.path().join("Cargo.toml"), scratch.path().join("bots"));
        std::fs::create_dir_all(bots.join("tireur")).unwrap();
        std::fs::write(bots.join("tireur/Cargo.toml"), "").unwrap();
        std::fs::write(bots.join("LISEZMOI.md"), "un fichier ne gêne pas cargo").unwrap();
        std::fs::write(&root, "[workspace]\nmembers = ['crates/*', 'bots/*']\nexclude = ['bots/permis']").unwrap();
        assert_eq!(stray_folder(&bots), None);
        std::fs::create_dir(bots.join("permis")).unwrap();
        assert_eq!(stray_folder(&bots), None);
        // Python en laisse un derrière lui dès qu'un fichier de `bots/` en importe un autre.
        std::fs::create_dir(bots.join("__pycache__")).unwrap();
        assert!(stray_folder(&bots).unwrap().starts_with("bots/__pycache__ n'a pas de Cargo.toml"));
        // Des bots rangés hors d'un dépôt de cargo n'ont de comptes à rendre à personne.
        std::fs::write(&root, "[workspace]\nmembers = ['crates/*']").unwrap();
        assert_eq!(stray_folder(&bots), None);
        std::fs::remove_file(&root).unwrap();
        assert_eq!(stray_folder(&bots), None);
    }
}
