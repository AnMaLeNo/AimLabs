//! Les programmes de visée sous Windows, où un « job » tient lieu de groupe de processus. Il n'y a pas de `sh` là-bas : le
//! programme lancé est cet essai lui-même, relancé dans un rôle.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use aimlabs_lab::Lab;
use aimlabs_lab::api::{BotProgramState, LogSource};

use crate::world::{FakeGame, World, eventually, options, write_bot};

const FOLDER: &str = "AIMLABS_ESSAI_DOSSIER";

/// Les arguments qui font jouer un rôle à une copie de ce programme.
fn role(role: &str) -> Vec<String> {
    let program = std::env::current_exe().unwrap().display().to_string();
    vec![program, "--exact".into(), "bots_windows::plays_a_role".into(), "--nocapture".into(), format!("role={role}")]
}

fn bot(scratch: &Path, id: &str, played: &str) {
    write_bot(scratch, id, &role(played).iter().map(String::as_str).collect::<Vec<_>>());
}

/// Sans rôle, ne fait rien.
#[test]
fn plays_a_role() {
    let Some(played) = std::env::args().find_map(|argument| argument.strip_prefix("role=").map(String::from)) else {
        return;
    };
    match played.as_str() {
        "crash" => {
            println!("\nun mot avant de partir");
            std::process::exit(3);
        }
        "lab" => {
            let folder = std::env::var_os(FOLDER).unwrap();
            let lab = Arc::new(Lab::open(options(Path::new(&folder), Default::default())).unwrap());
            let _game = FakeGame::attach(&lab);
            lab.start_bot("famille").unwrap();
            sleep(Duration::from_secs(100));
        }
        "parent" => {
            let child = role("enfant");
            let mut child = Command::new(&child[0]).args(&child[1..]).spawn().unwrap();
            pulse("parent");
            child.wait().unwrap();
        }
        _ => pulse("enfant"),
    }
}

/// Allonge un fichier tant qu'il vit, une minute au plus.
fn pulse(name: &str) {
    println!("\n{name} pour {}", std::env::var("AIMLABS_GAME").unwrap());
    let mut file = std::fs::File::create(format!("{name}.pouls")).unwrap();
    for _ in 0..3000 {
        file.write_all(b".").unwrap();
        sleep(Duration::from_millis(20));
    }
}

fn beats(scratch: &Path) -> [u64; 2] {
    ["parent", "enfant"]
        .map(|name| std::fs::metadata(scratch.join(name).with_extension("pouls")).map_or(0, |metadata| metadata.len()))
}

fn both_live(scratch: &Path) {
    eventually("les deux vivent", || beats(scratch).iter().all(|beats| *beats > 5));
}

fn assert_both_dead(scratch: &Path) {
    let before = beats(scratch);
    sleep(Duration::from_millis(500));
    assert_eq!(beats(scratch), before, "il en reste un");
}

#[test]
fn a_program_dies_with_its_children() {
    let world = World::new();
    let _game = world.attach();
    bot(world.scratch.path(), "famille", "parent");
    let mut page = world.client.page();
    world.client.post("/api/bots/famille/start").done();
    both_live(world.scratch.path());
    page.until("elle parle", |page| page.has_line(LogSource::Output, "enfant pour 127.0.0.1:7777"));
    world.client.post("/api/bots/stop").done();
    assert_both_dead(world.scratch.path());
    page.until("elle est arrêtée", |page| page.state("famille") == Some(&BotProgramState::Stopped));
}

#[test]
fn how_a_program_ends_is_told() {
    let world = World::new();
    let _game = world.attach();
    bot(world.scratch.path(), "plante", "crash");
    write_bot(world.scratch.path(), "absent", &["ce-programme-n-existe-pas"]);
    let mut page = world.client.page();
    world.client.post("/api/bots/plante/start").done();
    page.until("son code", |page| page.state("plante") == Some(&BotProgramState::Failed { code: Some(3) }));
    page.until("ses mots", |page| page.has_line(LogSource::Output, "un mot avant de partir"));
    assert!(world.client.post("/api/bots/absent/start").refusal(409).contains("introuvable"));
}

#[test]
fn nothing_survives_a_lab_that_is_killed() {
    let scratch = tempfile::tempdir().unwrap();
    bot(scratch.path(), "famille", "parent");
    let lab = role("lab");
    let mut lab =
        Command::new(&lab[0]).args(&lab[1..]).env(FOLDER, scratch.path()).stdout(Stdio::null()).spawn().unwrap();
    both_live(scratch.path());
    lab.kill().unwrap();
    lab.wait().unwrap();
    assert_both_dead(scratch.path());
}
