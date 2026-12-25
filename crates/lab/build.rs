//! L'interface construite (`web/dist`) est embarquée dans le programme : il se recompile quand elle change.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // En développement, `rust-embed` lit les fichiers sur le disque à chaque demande : rien à recompiler.
    if std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some() {
        return;
    }
    // Un dossier surveillé qui n'existe pas fait tout recompiler à chaque fois ; vide, il attend sagement l'interface.
    let dist = Path::new("../../web/dist");
    if let Err(error) = std::fs::create_dir_all(dist) {
        println!("cargo::warning=web/dist n'a pas pu être créé : {error}");
    }
    println!("cargo::rerun-if-changed={}", dist.display());
}
