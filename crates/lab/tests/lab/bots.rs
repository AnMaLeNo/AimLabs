//! Les bots : créés, trouvés, lancés, écoutés, arrêtés avec toute leur descendance.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aimlabs_lab::Lab;
use aimlabs_lab::api::{BotProgram, BotProgramState, LogSource, NewBot};
use rustix::process::{Pid, test_kill_process};

use crate::world::{FakeGame, World, eventually, options, write_bot, write_bot_file};

/// Le programme écrit son numéro de processus dans ce fichier, puis ceux de ses enfants.
const PIDS: &str = "echo $$ >> pids";

fn pids(world: &World) -> Vec<Pid> {
    let text = std::fs::read_to_string(world.scratch.path().join("pids")).unwrap_or_default();
    // Une ligne sans fin est encore en train de s'écrire.
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    whole.lines().map(|line| Pid::from_raw(line.trim().parse().unwrap()).unwrap()).collect()
}

fn alive(pid: &Pid) -> bool {
    test_kill_process(*pid).is_ok()
}

fn start(world: &World, id: &str) {
    world.client.post(&format!("/api/bots/{id}/start")).done();
}

#[test]
fn programs_are_found_as_they_come_and_go() {
    let world = World::new();
    world.bot("tireur", "true");
    let mut page = world.client.page();
    let expected = |id: &str| BotProgram {
        id: id.into(),
        name: format!("Le {id}"),
        description: "Pour essayer.".into(),
        state: BotProgramState::Stopped,
    };
    assert_eq!(page.programs, [expected("tireur")]);
    world.bot("autre", "true");
    page.until("le nouveau est dans la liste", |page| page.programs == [expected("autre"), expected("tireur")]);
    std::fs::write(world.scratch.path().join("bots/autre/bot.toml"), "name = 'Autre'").unwrap();
    page.until("abîmé, il n'y est plus", |page| page.programs == [expected("tireur")]);
    let told = page.told("bots/autre/bot.toml");
    assert!(told.contains("run"), "{told}");
}

/// Un programme rangé où l'on veut, dans n'importe quel langage : un seul fichier le décrit.
#[test]
fn a_single_file_describes_a_program_kept_elsewhere() {
    let world = World::new();
    let _game = world.attach();
    let scratch = world.scratch.path();
    std::fs::create_dir(scratch.join("ailleurs")).unwrap();
    std::fs::write(scratch.join("ailleurs/programme"), r#"echo "je viens d'ailleurs"; exec sleep 100"#).unwrap();
    write_bot_file(&scratch.join("bots/python.toml"), "python", &["sh", "ailleurs/programme"]);
    let mut page = world.client.page();
    assert_eq!(page.programs.iter().map(|program| program.id.as_str()).collect::<Vec<_>>(), ["python"]);
    start(&world, "python");
    page.until("il parle", |page| page.has_line(LogSource::Output, "je viens d'ailleurs"));

    // Un dossier du même nom passe devant, et on le dit : sinon, on modifierait longtemps le mauvais fichier.
    world.bot("python", "echo du dossier; exec sleep 100");
    let told = page.told("bots/python.toml");
    assert!(told.contains("ignoré") && told.contains("bots/python/bot.toml"), "{told}");
    start(&world, "python");
    page.until("celui du dossier", |page| page.has_line(LogSource::Output, "du dossier"));
}

/// Un dossier sans `Cargo.toml` empêche de compiler tous les bots en Rust, et le jeu : on le dit avant que cargo ne le dise.
#[test]
fn a_folder_that_breaks_cargo_is_told_and_only_stops_what_needs_cargo() {
    let world = World::with(|scratch| {
        std::fs::write(scratch.join("Cargo.toml"), "[workspace]\nmembers = ['bots/*']\n").unwrap();
        write_bot(scratch, "rouille", &["cargo", "run", "-p", "rouille"]);
        std::fs::write(scratch.join("bots/rouille/Cargo.toml"), "").unwrap();
    });
    let _game = world.attach();
    let mut page = world.client.page();
    world.bot("python", "exec sleep 100");
    let told = page.told("bots/python");
    assert!(told.contains("Cargo.toml") && told.contains("bots/README.md"), "{told}");
    assert_eq!(world.client.post("/api/bots/rouille/start").refusal(409), told);
    start(&world, "python");
    page.until("l'entraînement ne se compilerait pas non plus", |page| page.detector.obstacle.as_ref() == Some(&told));

    // Dit une fois, il ne se répète pas ; revenu, si.
    std::fs::rename(world.scratch.path().join("bots/python"), world.scratch.path().join("python")).unwrap();
    page.until("tout est en ordre", |page| page.detector.obstacle.is_none());
    assert_eq!(page.notices, std::slice::from_ref(&told));
    std::fs::rename(world.scratch.path().join("python"), world.scratch.path().join("bots/python")).unwrap();
    page.until("il est revenu", |page| page.notices == [told.clone(), told.clone()]);
}

#[test]
fn a_bot_is_created_from_the_interface() {
    // L'exemple du dépôt, à la place qu'il y a.
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bots/debutant");
    let world = World::with(|scratch| {
        std::fs::create_dir_all(scratch.join("bots/debutant/src")).unwrap();
        for file in ["Cargo.toml", "bot.toml", "src/main.rs", "src/tests.rs"] {
            std::fs::copy(real.join(file), scratch.join("bots/debutant").join(file)).unwrap();
        }
    });
    let mut page = world.client.page();
    let create = |name: &str| world.client.send("POST", "/api/bots", &NewBot { name: name.into() });
    create("mon-bot").done();
    page.until("il est dans la liste", |page| page.state("mon-bot") == Some(&BotProgramState::Stopped));
    let program = page.programs.iter().find(|program| program.id == "mon-bot").unwrap();
    assert_eq!(program.name, "mon-bot");
    // La page sait où le trouver, et sa description dit où la changer.
    let place = Path::new(&page.lab.bots_dir).join("mon-bot");
    assert!(place.join("src/main.rs").exists() && !place.join("src/tests.rs").exists());
    assert!(program.description.contains("bots/mon-bot/bot.toml"), "{}", program.description);
    assert_eq!(std::fs::read_dir(world.scratch.path()).unwrap().count(), 2, "rien d'autre que bots/ et data/");

    assert!(create("mon-bot").refusal(409).contains("déjà"));
    write_bot_file(&world.scratch.path().join("bots/python.toml"), "python", &["true"]);
    assert!(create("python").refusal(409).contains("déjà"));
    for name in ["", "Mon Bot", "../ailleurs", "2pas"] {
        assert!(create(name).refusal(422).contains("minuscules"), "{name}");
    }
    std::fs::remove_dir_all(world.scratch.path().join("bots/debutant")).unwrap();
    assert!(create("un-autre").refusal(409).contains("debutant"));
}

#[test]
fn a_program_is_heard_line_by_line_without_its_colours() {
    let world = World::new();
    let _game = world.attach();
    world.bot(
        "bavard",
        r#"printf '\033[1;32mprêt\033[0m sur %s\n' "$AIMLABS_GAME"
           printf 'aïe\n' >&2
           printf '10 %%\r50 %%\r100 %%\n'
           ls -d bots
           echo "$AIMLABS_MODELS"
           printf 'sans fin'
           echo > parlé
           exec sleep 100"#,
    );
    let mut page = world.client.page();
    start(&world, "bavard");
    page.until("il tourne", |page| page.state("bavard") == Some(&BotProgramState::Running));
    let models = world.data("models").display().to_string();
    for (from, text) in [
        (LogSource::Output, "prêt sur 127.0.0.1:7777"),
        (LogSource::Error, "aïe"),
        (LogSource::Output, "100 %"),
        // Lancé depuis le dossier qui contient `bots/`.
        (LogSource::Output, "bots"),
        (LogSource::Output, &models),
    ] {
        page.until(text, |page| page.has_line(from, text));
    }

    // Il a tout dit, dernière ligne comprise : elle n'arrivera qu'avec sa fin.
    eventually("il a tout dit", || world.scratch.path().join("parlé").exists());
    world.client.post("/api/bots/stop").done();
    page.until("il est arrêté", |page| page.state("bavard") == Some(&BotProgramState::Stopped));
    page.until("sa dernière ligne", |page| page.has_line(LogSource::Output, "sans fin"));
    // Rien ne tourne : il n'y a rien à redire.
    world.client.post("/api/bots/stop").done();
}

#[test]
fn how_a_program_ends_is_told() {
    let world = World::new();
    let _game = world.attach();
    let mut page = world.client.page();
    for (id, script, state, words) in [
        ("plante", "echo adieu >&2; exit 3", BotProgramState::Failed { code: Some(3) }, "code 3"),
        ("tue", "kill -9 $$", BotProgramState::Failed { code: None }, "tué"),
        ("fini", "echo adieu", BotProgramState::Stopped, "a fini"),
    ] {
        world.bot(id, script);
        start(&world, id);
        page.until(words, |page| page.text().contains(words));
        page.until("son état", |page| page.state(id) == Some(&state));
    }
}

#[test]
fn one_program_at_a_time() {
    let world = World::new();
    let _game = world.attach();
    for id in ["un", "deux"] {
        world.bot(id, &format!("{PIDS}; exec sleep 100"));
    }
    start(&world, "un");
    eventually("le premier tourne", || pids(&world).len() == 1);
    start(&world, "deux");
    eventually("le second tourne", || pids(&world).len() == 2);
    let [first, second] = pids(&world)[..] else { unreachable!() };
    assert!(!alive(&first) && alive(&second));
    // Relancer celui qui tourne le remplace.
    start(&world, "deux");
    eventually("un autre a pris sa place", || pids(&world).len() == 3);
    assert_eq!(pids(&world).iter().filter(|pid| alive(pid)).count(), 1);
}

#[test]
fn a_program_that_refuses_to_die_dies_with_its_children() {
    let world = World::new();
    let _game = world.attach();
    let stubborn = format!("trap '' TERM; {PIDS}; while :; do sleep 0.1; done");
    world.bot("tetu", &format!("sh -c \"{}\" & {stubborn}", stubborn.replace('$', "\\$")));
    start(&world, "tetu");
    eventually("le programme et son enfant tournent", || pids(&world).len() == 2);
    let asked = Instant::now();
    world.client.post("/api/bots/stop").done();
    assert!(asked.elapsed() >= Duration::from_secs(3), "tué sans qu'on lui laisse le temps : {:?}", asked.elapsed());
    eventually("tous sont morts", || !pids(&world).iter().any(alive));
}

#[test]
fn a_polite_program_has_time_to_finish() {
    let world = World::new();
    let _game = world.attach();
    world.bot("poli", "trap 'sleep 0.3; echo rangé; exit 0' TERM; echo prêt; while :; do sleep 0.05; done");
    let mut page = world.client.page();
    start(&world, "poli");
    page.until("il est prêt", |page| page.has_line(LogSource::Output, "prêt"));
    world.client.post("/api/bots/stop").done();
    page.until("il a rangé", |page| page.has_line(LogSource::Output, "rangé"));
}

#[test]
fn a_child_left_behind_does_not_stay() {
    let world = World::new();
    let _game = world.attach();
    world.bot("abandon", &format!("sh -c '{PIDS}; exec sleep 100' & sleep 0.3; exit 1"));
    let mut page = world.client.page();
    start(&world, "abandon");
    page.until("il s'est arrêté", |page| page.text().contains("code 1"));
    assert_eq!(pids(&world).len(), 1);
    eventually("l'enfant abandonné est mort", || !pids(&world).iter().any(alive));
}

#[test]
fn a_program_that_cannot_start_says_why() {
    let world = World::new();
    world.bot("tireur", "true");
    assert!(world.client.post("/api/bots/tireur/start").refusal(409).contains("Aucun jeu"));
    let _game = world.attach();
    assert!(world.client.post("/api/bots/inconnu/start").refusal(404).contains("Aucun bot"));
    write_bot(world.scratch.path(), "absent", &["ce-programme-n-existe-pas"]);
    assert!(world.client.post("/api/bots/absent/start").refusal(409).contains("introuvable"));
    write_bot(world.scratch.path(), "fichier", &["bots/fichier/bot.toml"]);
    assert!(world.client.post("/api/bots/fichier/start").refusal(409).contains("exécutable"));
    assert!(world.lab.start_bot("absent").unwrap_err().contains("introuvable"));
    world.lab.start_bot("tireur").unwrap();
}

#[test]
fn a_flood_of_lines_keeps_only_the_last_ones() {
    let world = World::new();
    let _game = world.attach();
    world.bot("deluge", "seq 1 200000; echo fin; exec sleep 100");
    start(&world, "deluge");
    world.client.page().until("la dernière ligne", |page| page.has_line(LogSource::Output, "fin"));
    let late = world.client.page();
    assert_eq!(late.journal.len(), 2000);
    assert!(late.has_line(LogSource::Output, "200000"));
}

#[test]
fn cargo_compiles_before_the_program_runs() {
    let world = World::with(|scratch| {
        let dir = scratch.join("bots/rouille");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = 'rouille'\nedition = '2024'\n[workspace]\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() { println!(\"compilé\"); loop { std::thread::park() } }")
            .unwrap();
        write_bot(scratch, "rouille", &["cargo", "run", "--manifest-path", "bots/rouille/Cargo.toml"]);
    });
    let _game = world.attach();
    let mut page = world.client.page();
    start(&world, "rouille");
    page.until("il se compile", |page| page.state("rouille") == Some(&BotProgramState::Building));
    page.until("il tourne", |page| page.state("rouille") == Some(&BotProgramState::Running));
    page.until("il parle", |page| page.has_line(LogSource::Output, "compilé"));

    // Une faute de frappe : il ne se compile pas, et le journal montre l'erreur de rustc.
    std::fs::write(world.scratch.path().join("bots/rouille/src/main.rs"), "fn main() { println!(compilé) }").unwrap();
    start(&world, "rouille");
    page.until("il ne se compile pas", |page| {
        page.state("rouille") == Some(&BotProgramState::Failed { code: Some(101) })
    });
    page.until("pourquoi", |page| page.text().contains("format argument must be a string literal"));
}

/// Refait cet essai dans un processus à lui, où ces variables d'environnement sont celles de tous ses fils.
fn with_environment(essay: &str, variables: &[(&str, &Path)], body: impl FnOnce()) {
    const INSIDE: &str = "AIMLABS_ESSAI_DEDANS";
    if std::env::var_os(INSIDE).is_some() {
        return body();
    }
    let mut again = Command::new(std::env::current_exe().unwrap());
    let status = again.args(["--exact", essay, "--nocapture"]).env(INSIDE, "1").envs(variables.iter().copied());
    assert!(status.status().unwrap().success());
}

/// Un `cargo` qui dit d'où il vient. Il « compile » sans rien faire, ou refuse.
fn fake_cargo(folder: &Path, says: &str, refuses: bool) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(folder).unwrap();
    let refusal = if refuses { "echo '  aimlabs-lab@0.1.0 requires rustc 1.97.1' >&2; exit 101" } else { "" };
    std::fs::write(folder.join("cargo"), format!("#!/bin/sh\necho {says}\n{refusal}\n")).unwrap();
    std::fs::set_permissions(folder.join("cargo"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Un Mac ne met pas le dossier de rustup dans le `PATH`, et un Linux y met parfois un vieux cargo.
#[test]
fn the_cargo_of_rustup_comes_first() {
    let scratch = tempfile::tempdir().unwrap();
    let (home, system) = (scratch.path().join("rustup"), scratch.path().join("systeme"));
    fake_cargo(&home.join("bin"), "celui de rustup", false);
    fake_cargo(&system, "celui du système", true);
    // `sh` et ce qu'il appelle.
    std::os::unix::fs::symlink("/bin/sh", system.join("sh")).unwrap();
    let environment: &[(&str, &Path)] = &[("CARGO_HOME", &home), ("PATH", &system)];
    with_environment("bots::the_cargo_of_rustup_comes_first", environment, || {
        let world = World::new();
        let _game = world.attach();
        write_bot(world.scratch.path(), "rouille", &["cargo", "run"]);
        world.bot("script", "cargo build");
        for bot in ["rouille", "script"] {
            start(&world, bot);
            world.client.page().until("le bon cargo", |page| page.has_line(LogSource::Output, "celui de rustup"));
        }
        assert!(!world.client.page().text().contains("celui du système"));
    });
}

#[test]
fn a_cargo_too_old_or_missing_says_what_to_install() {
    let scratch = tempfile::tempdir().unwrap();
    let (home, system) = (scratch.path().join("rustup"), scratch.path().join("systeme"));
    fake_cargo(&system, "celui du système", true);
    let environment: &[(&str, &Path)] = &[("CARGO_HOME", &home), ("PATH", &system)];
    with_environment("bots::a_cargo_too_old_or_missing_says_what_to_install", environment, || {
        let world = World::new();
        let _game = world.attach();
        write_bot(world.scratch.path(), "rouille", &["cargo", "run"]);
        start(&world, "rouille");
        let mut page = world.client.page();
        page.until("il faut rustup", |page| page.text().contains("installe rustup"));
        let system = std::env::var_os("PATH").unwrap();
        std::fs::remove_file(Path::new(&system).join("cargo")).unwrap();
        let refused = world.client.post("/api/bots/rouille/start").refusal(409);
        assert!(refused.contains("Rust n'est pas installé") && refused.contains("https://rustup.rs"), "{refused}");
        // Avec rustup, c'est lui qu'il faut mettre à jour.
        let rustup = std::env::var_os("CARGO_HOME").unwrap();
        fake_cargo(&Path::new(&rustup).join("bin"), "celui de rustup", true);
        start(&world, "rouille");
        page.until("il faut le mettre à jour", |page| page.text().contains("rustup update"));
    });
}

#[test]
fn nothing_survives_a_lab_that_closes() {
    let world = World::new();
    let _game = world.attach();
    world.bot("tireur", &format!("sh -c '{PIDS}; exec sleep 100' & {PIDS}; exec sleep 100"));
    start(&world, "tireur");
    eventually("le programme et son enfant tournent", || pids(&world).len() == 2);
    let scratch = world.scratch.clone();
    let running = pids(&world);
    drop(world);
    assert!(!running.iter().any(alive), "{running:?}");
    drop(scratch);
}

#[test]
fn closing_the_game_stops_the_program() {
    let world = World::new();
    let _game = world.attach();
    world.bot("tireur", &format!("{PIDS}; exec sleep 100"));
    start(&world, "tireur");
    eventually("le programme tourne", || pids(&world).len() == 1);
    world.lab.detach_game();
    eventually("il est mort", || !pids(&world).iter().any(alive));
}

/// Un gestionnaire de signal vaut pour tout le processus : il interromprait les appels système des fils du jeu. Tous ces
/// essais partagent un processus, celui-ci voit donc ce qu'ils ont fait aussi.
#[cfg(target_os = "linux")]
#[test]
fn the_lab_catches_no_signal_in_the_process_of_the_game() {
    let world = World::new();
    let _game = world.attach();
    world.bot("tireur", "exec sleep 100");
    write_bot(world.scratch.path(), "absent", &["ce-programme-n-existe-pas"]);
    world.client.post("/api/bots/absent/start").refusal(409);
    start(&world, "tireur");
    drop(world);
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let caught = status.lines().find_map(|line| line.strip_prefix("SigCgt:")).unwrap();
    let caught = u64::from_str_radix(caught.trim(), 16).unwrap();
    let child_ended = 1 << (rustix::process::Signal::CHILD.as_raw() - 1);
    assert_eq!(caught & child_ended, 0, "{caught:x}");
}

/// Le labo tué net, comme par un plantage du jeu : il n'a pas le temps de ranger. L'essai se relance lui-même pour être
/// ce labo-là.
#[test]
fn nothing_survives_a_lab_that_is_killed() {
    const FOLDER: &str = "AIMLABS_ESSAI_LABO_TUE";
    if let Some(folder) = std::env::var_os(FOLDER) {
        let lab = Arc::new(Lab::open(options(Path::new(&folder))).unwrap());
        let _game = FakeGame::attach(&lab);
        lab.start_bot("tetu").unwrap();
        loop {
            std::thread::park();
        }
    }
    let world = World::new();
    let stubborn = format!("trap '' TERM HUP INT; {PIDS}; while :; do sleep 0.1; done");
    world.bot("tetu", &format!("sh -c \"{}\" & {stubborn}", stubborn.replace('$', "\\$")));
    let mut doomed = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "bots::nothing_survives_a_lab_that_is_killed"])
        .env(FOLDER, world.scratch.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    eventually("le programme et son enfant tournent", || pids(&world).len() == 2);
    assert!(pids(&world).iter().all(alive));
    doomed.kill().unwrap();
    doomed.wait().unwrap();
    eventually("tous sont morts avec le labo", || !pids(&world).iter().any(alive));
}
