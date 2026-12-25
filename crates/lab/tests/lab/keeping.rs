//! Ce qui est gardé sur le disque : fermé et rouvert, abîmé, refusé, partagé, en grand nombre.

use std::path::Path;
use std::time::Instant;

use aimlabs_core::behavior::{RecordingChunk, SessionSummary};
use aimlabs_core::bench::{
    AimHeight, BenchResult, CrossingPass, CrossingResult, CrossingSeries, CrossingShot, Estimate, Span,
};
use aimlabs_core::control::GameCommand;
use aimlabs_core::hit::Zone;
use aimlabs_core::run::{Run, RunSummary};
use aimlabs_core::settings::{Network, Settings, Stage};
use aimlabs_lab::{Lab, LabOptions};

use crate::client::Client;
use crate::world::{World, eventually, options, recording, run, whole};

#[test]
fn settings_come_back() {
    let world = World::new();
    assert_eq!(world.lab.settings(), Settings::default());
    for sensitivity in 0..200 {
        let mut settings = Settings { stage: Stage::Arena, ..Settings::default() };
        settings.controls.sensitivity = sensitivity as f32;
        world.lab.save_settings(settings);
    }
    let world = world.reopened();
    assert_eq!((world.lab.settings().stage, world.lab.settings().controls.sensitivity), (Stage::Arena, 199.0));
}

#[test]
fn what_is_given_just_before_closing_is_kept() {
    let world = World::new();
    let result = world.lab.save_run(run(1_798_000_000, 0.5));
    // Une partie que le jeu n'a pas le temps de finir.
    world.lab.record(RecordingChunk { last: false, ..whole(1, 7) });
    let world = world.reopened();
    assert_eq!(world.client.get(&format!("/api/runs/{result}")).status, 200);
    assert_eq!(world.sessions()[0].shots, 7);
}

#[test]
fn a_session_cut_by_a_crash_is_recovered() {
    let world = World::with(|scratch| {
        let whole = recording(9);
        std::fs::create_dir_all(scratch.join("data/sessions")).unwrap();
        std::fs::write(scratch.join("data/sessions/1kvp5f0x7qa.ongoing"), &whole[..whole.len() - 20]).unwrap();
    });
    let sessions: Vec<SessionSummary> = world.client.get("/api/sessions").json();
    assert_eq!((sessions[0].id.as_str(), sessions[0].started_at), ("1kvp5f0x7qa", 1_740_314_080));
    assert!((6..9).contains(&sessions[0].shots), "{}", sessions[0].shots);
}

fn stage(stage: Stage) -> Settings {
    Settings { stage, ..Settings::default() }
}

fn settings_kept(world: &World) -> Option<Settings> {
    serde_json::from_slice(&std::fs::read(world.data(Lab::SETTINGS)).ok()?).ok()
}

/// Met un fichier à la place d'un dossier, ou l'inverse : plus rien ne s'y écrit, quels que soient les droits de qui essaie.
fn obstruct(path: &Path) {
    if path.is_dir() {
        // Windows ne déplace pas un dossier que le labo est en train de lire.
        eventually("il est déplacé", || std::fs::rename(path, path.with_extension("mis-de-cote")).is_ok());
        std::fs::write(path, "").unwrap();
    } else {
        let _ = std::fs::remove_file(path);
        std::fs::create_dir_all(path.join("occupé")).unwrap();
    }
}

fn restore(path: &Path) {
    if path.is_dir() {
        std::fs::remove_dir_all(path).unwrap();
    } else {
        std::fs::remove_file(path).unwrap();
        std::fs::rename(path.with_extension("mis-de-cote"), path).unwrap();
    }
}

#[test]
fn a_result_the_disk_refuses_is_read_from_memory_then_written() {
    let world = World::new();
    let mut page = world.client.page();
    let written = world.lab.save_run(run(1_798_000_000, 0.5));
    page.until("le premier est annoncé", |page| page.saved.len() == 1);
    obstruct(&world.data("runs"));
    let refused = world.lab.save_run(run(1_798_000_100, 0.75));
    let removed = world.lab.save_run(run(1_798_000_200, 0.25));
    let told = page.told("Les résultats ne s'enregistrent plus");
    assert!(told.contains(&page.lab.data_dir), "{told}");
    page.until("ils sont annoncés quand même", |page| page.saved.len() == 3);

    // Il se lit et se supprime comme un autre.
    let list = || world.client.get("/api/runs").json::<Vec<RunSummary>>();
    assert_eq!(list(), [page.saved[2].clone(), page.saved[1].clone()]);
    let read: Run = world.client.get(&format!("/api/runs/{refused}")).json();
    assert_eq!(read, Run { id: refused.clone(), ..run(1_798_000_100, 0.75) });
    world.client.delete(&format!("/api/runs/{removed}")).done();
    world.client.get(&format!("/api/runs/{removed}")).refusal(404);

    // Le disque accepte de nouveau : tout y est, sauf ce qui a été supprimé entre-temps, et on le sait.
    restore(&world.data("runs"));
    page.told("Les résultats qui attendaient sont enregistrés");
    assert_eq!(list().iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), [&refused, &written]);
    let world = world.reopened();
    assert_eq!(world.client.get("/api/runs").json::<Vec<RunSummary>>().len(), 2);
}

#[test]
fn a_result_refused_to_the_end_is_put_elsewhere() {
    let world = World::new();
    obstruct(&world.data("runs"));
    let id = world.lab.save_run(run(1_798_000_000, 0.5));
    let elsewhere = std::env::temp_dir().join(format!("aimlabs-{id}.json"));
    drop(world);
    let kept: Run = serde_json::from_slice(&std::fs::read(&elsewhere).unwrap()).unwrap();
    std::fs::remove_file(&elsewhere).unwrap();
    assert_eq!(kept, Run { id, ..run(1_798_000_000, 0.5) });
}

#[test]
fn settings_the_disk_refuses_are_told_and_written_later() {
    let world = World::new();
    let mut page = world.client.page();
    obstruct(&world.data(Lab::SETTINGS));
    world.lab.save_settings(stage(Stage::Arena));
    page.told("Les réglages ne s'enregistrent plus");
    // Changés encore, refusés encore : les derniers s'écriront sans qu'on y retouche.
    world.lab.save_settings(stage(Stage::Showcase));
    std::thread::sleep(std::time::Duration::from_millis(600));
    restore(&world.data(Lab::SETTINGS));
    page.told("Les réglages s'enregistrent de nouveau");
    assert_eq!(settings_kept(&world), Some(stage(Stage::Showcase)));
    // Un seul avis pour chaque, même si le labo a essayé plusieurs fois.
    page.settle(&world.lab);
    assert_eq!(page.notices.len(), 2, "{:?}", page.notices);
}

#[test]
fn a_session_the_disk_refuses_is_told_once() {
    let world = World::new();
    let mut page = world.client.page();
    obstruct(&world.data("sessions"));
    for session in 1..=3 {
        world.lab.record(whole(session, 2));
    }
    page.told("Les parties ne s'enregistrent plus");
    restore(&world.data("sessions"));
    world.lab.record(whole(4, 2));
    page.told("Les parties s'enregistrent de nouveau");
    page.until("celle-là est gardée", |page| page.sessions.last().is_some_and(|session| !session.ongoing));
    page.settle(&world.lab);
    assert_eq!(page.notices.len(), 2, "{:?}", page.notices);
}

/// Deux jeux ouverts sur le même dossier : le second lit les réglages du premier, mais ne les remplace pas.
#[test]
fn the_second_game_on_a_folder_leaves_the_settings_of_the_first() {
    let first = World::new();
    first.attach();
    first.lab.save_settings(stage(Stage::Arena));
    eventually("le premier garde les siens", || settings_kept(&first) == Some(stage(Stage::Arena)));

    let second = World::opened(first.scratch.clone(), options(first.scratch.path()));
    assert_eq!(second.lab.settings().stage, Stage::Arena);
    let mut page = second.client.page();
    second.attach();
    let told = page.told("Un autre AimLabs est ouvert");
    assert!(told.contains("--data"), "{told}");
    // Un résultat, lui, ne gêne personne.
    second.lab.save_settings(stage(Stage::Showcase));
    let result = second.lab.save_run(run(1_798_000_000, 0.5));
    eventually("le résultat est chez les deux", || first.client.get(&format!("/api/runs/{result}")).status == 200);
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(settings_kept(&second), Some(stage(Stage::Arena)));

    // Le premier parti, le second garde les siens.
    drop(first);
    second.lab.save_settings(stage(Stage::Range));
    eventually("il garde les siens", || settings_kept(&second) == Some(stage(Stage::Range)));
    page.settle(&second.lab);
    assert_eq!(page.notices.len(), 1, "{:?}", page.notices);
}

/// Relire ses résultats pendant qu'un jeu est ouvert n'a rien d'un second jeu.
#[test]
fn a_lab_without_a_game_takes_nothing_from_the_one_that_has_it() {
    let aside = World::new();
    let playing = World::opened(aside.scratch.clone(), options(aside.scratch.path()));
    let _game = playing.attach();
    let network = GameCommand::SetNetwork(Network { remote_bots: true, remote_lab: false });
    playing.client.send("POST", "/api/game", &network).done();
    eventually("les réglages sont gardés", || settings_kept(&playing).is_some_and(|kept| kept.network.remote_bots));
    let mut page = playing.client.page();
    page.settle(&playing.lab);
    assert_eq!(page.notices, Vec::<String>::new());
}

/// `aimlabs runs` pendant une partie ouvre un second labo sur le même dossier.
#[test]
fn another_lab_leaves_the_session_being_recorded_alone() {
    let world = World::new();
    let ongoing = || {
        let files = std::fs::read_dir(world.data("sessions")).unwrap().flatten();
        files.filter(|file| file.path().extension().is_some_and(|extension| extension == "ongoing")).count()
    };
    let bytes = recording(7);
    world.lab.record(RecordingChunk { session: 1, bytes: bytes[..40].to_vec(), last: false });
    eventually("la partie s'enregistre", || ongoing() == 1);
    drop(Lab::open(options(world.scratch.path())).unwrap());
    assert_eq!(ongoing(), 1);
    world.lab.record(RecordingChunk { session: 1, bytes: bytes[40..].to_vec(), last: true });
    eventually("elle est gardée entière", || world.sessions().first().is_some_and(|session| session.shots == 7));
}

/// Un labo ouvert à l'instant où aucun jeu ne tient plus le dossier croit abandonnée la partie d'un second jeu.
#[test]
fn a_session_put_away_too_early_is_still_whole() {
    let world = World::new();
    let mut page = world.client.page();
    let bytes = recording(7);
    world.lab.record(RecordingChunk { session: 1, bytes: bytes[..150].to_vec(), last: false });
    page.until("elle commence", |page| !page.sessions.is_empty());
    let ongoing = world.data("sessions").join(format!("{}.ongoing", page.sessions[0].id));
    std::fs::rename(&ongoing, ongoing.with_extension("recording")).unwrap();
    world.lab.record(RecordingChunk { session: 1, bytes: bytes[150..].to_vec(), last: true });
    page.until("elle est entière", |page| page.sessions.last().is_some_and(|session| session.shots == 7));
    page.settle(&world.lab);
    assert_eq!(page.notices, Vec::<String>::new());
}

#[test]
fn a_damaged_file_is_set_aside_and_told() {
    let world = World::new();
    let good = world.lab.save_run(run(1_798_000_000, 0.5));
    let cut = world.lab.save_run(run(1_798_000_100, 0.5));
    let scratch = world.scratch.clone();
    drop(world);
    let data = scratch.path().join("data");
    let half = |name: &str| {
        let whole = std::fs::read(data.join(name)).unwrap_or_default();
        std::fs::write(data.join(name), &whole[..whole.len() / 2]).unwrap();
    };
    half(&format!("runs/{cut}.json"));
    std::fs::write(data.join("sessions/illisible.recording"), "autre chose").unwrap();
    for name in ["settings.json", "reference.json", "models/brisé.safetensors"] {
        half(name);
    }

    let world = World::with(|fresh| copy(&data, &fresh.join("data")));
    assert_eq!(world.lab.settings(), Settings::default());
    let runs: Vec<RunSummary> = world.client.get("/api/runs").json();
    assert_eq!(runs.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), [&good]);
    world.client.get(&format!("/api/runs/{cut}")).refusal(404);
    assert_eq!(world.client.get("/api/sessions").json::<Vec<serde_json::Value>>().len(), 0);
    world.client.get("/api/reference").json::<serde_json::Value>();

    // L'interface dit ce qui change pour la personne ; le journal, le détail de chaque fichier.
    let mut page = world.client.page();
    page.told("Les réglages étaient illisibles");
    page.told("La référence humaine était illisible");
    page.told("Des fichiers abîmés ont été mis de côté");
    page.settle(&world.lab);
    assert_eq!(page.notices.len(), 3, "{:?}", page.notices);
    let said = page.text();
    // Un chemin s'écrit avec le séparateur du système.
    let said = said.replace('\\', "/");
    for damaged in [
        &*format!("runs/{cut}.json"),
        "sessions/illisible.recording",
        "models/brisé.safetensors",
        "settings.json",
        "reference.json",
    ] {
        assert!(said.contains(&format!("{damaged} est abîmé")), "{damaged} :\n{said}");
        assert!(world.data("damaged").join(damaged.replace('/', "-")).exists(), "{damaged}");
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let place = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &place);
        } else {
            std::fs::copy(entry.path(), place).unwrap();
        }
    }
}

/// Une traversée complète telle que le jeu la garde : quatre distances, vingt-quatre passages chacune.
fn heavy(started_at: u64) -> Run {
    let pass = CrossingPass {
        speed: 12.345,
        rightwards: true,
        success: true,
        on_target: vec![Span { from: -0.412_345, to: 0.387_654 }],
        seen: (0..6).map(|n| Span { from: n as f32 * 0.123, to: n as f32 * 0.123 + 0.061 }).collect(),
        beside: vec![Span { from: -0.512_34, to: -0.498_76 }],
        right_marks: 41,
        wrong_marks: 0,
        shots: vec![CrossingShot { at: 0.012_34, delay_ms: Some(21.37), hit: Some(Zone::Body) }],
        first_mark_ms: Some(14.2),
    };
    let series = CrossingSeries {
        height: AimHeight::Chest,
        distance: 10.0,
        limit: Some(Estimate { value: 12.0, low: 10.0, high: 14.0 }),
        reach: 2.4,
        passes: vec![pass; 24],
    };
    let result = BenchResult::Crossing(CrossingResult { series: vec![series; 4] });
    Run { result, ..run(started_at, 0.5) }
}

#[test]
fn a_thousand_results_are_listed_quickly() {
    let world = World::new();
    for number in 0..1000 {
        world.lab.save_run(heavy(1_798_000_000 + number));
    }
    let world = world.reopened();
    let size: u64 = std::fs::read_dir(world.data("runs")).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum();
    let list = || {
        let start = Instant::now();
        let runs: Vec<RunSummary> = world.client.get("/api/runs").json();
        assert_eq!(runs.len(), 1000);
        assert!(runs.is_sorted_by(|a, b| a.started_at > b.started_at));
        start.elapsed()
    };
    let (first, again) = (list(), list());
    println!("mille résultats ({} Mo) : {first:?}, puis {again:?}", size >> 20);
    assert!(first.as_secs() < 5 && again.as_millis() < 500, "{first:?}, puis {again:?}");
}

#[test]
fn a_taken_port_is_replaced_and_the_lab_says_so() {
    let first = World::new();
    let taken = first.client.address.port();
    let scratch = tempfile::tempdir().unwrap();
    let second = Lab::open(LabOptions { port: taken, ..options(scratch.path()) }).unwrap();
    let served = second.serve().unwrap();
    assert_ne!(served.port, taken);
    assert_eq!(served.url, format!("http://127.0.0.1:{}", served.port));
    let told = Client::local(served.port).page().told("est déjà pris");
    assert!(told.contains(&served.url), "{told}");
}

#[test]
fn a_folder_that_cannot_hold_data_is_said_to_be_so() {
    let scratch = tempfile::tempdir().unwrap();
    std::fs::write(scratch.path().join("data"), "un fichier, pas un dossier").unwrap();
    let error = Lab::open(options(scratch.path())).err().unwrap();
    assert!(error.to_string().contains("data"), "{error}");
}
