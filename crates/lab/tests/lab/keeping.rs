//! Ce qui est gardé sur le disque : fermé et rouvert, abîmé, en grand nombre.

use std::time::Instant;

use aimlabs_core::behavior::{RecordingChunk, SessionSummary};
use aimlabs_core::bench::{
    AimHeight, BenchResult, CrossingPass, CrossingResult, CrossingSeries, CrossingShot, Estimate, Span,
};
use aimlabs_core::hit::Zone;
use aimlabs_core::run::{Run, RunSummary};
use aimlabs_core::settings::{Settings, Stage};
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
    assert_eq!(world.client.get("/api/sessions").json::<Vec<SessionSummary>>()[0].shots, 7);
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
    let list = || world.client.get("/api/sessions").json::<Vec<SessionSummary>>();
    eventually("elle est gardée entière", || list().first().is_some_and(|session| session.shots == 7));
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
    for name in ["settings.json", "reference.json", "models/brisé.json"] {
        half(name);
    }

    let world = World::with(|fresh| copy(&data, &fresh.join("data")));
    assert_eq!(world.lab.settings(), Settings::default());
    let runs: Vec<RunSummary> = world.client.get("/api/runs").json();
    assert_eq!(runs.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), [&good]);
    world.client.get(&format!("/api/runs/{cut}")).refusal(404);
    assert_eq!(world.client.get("/api/sessions").json::<Vec<serde_json::Value>>().len(), 0);
    world.client.get("/api/reference").json::<serde_json::Value>();

    let said = world.client.page().text();
    // Un chemin s'écrit avec le séparateur du système.
    let said = said.replace('\\', "/");
    for damaged in [
        &*format!("runs/{cut}.json"),
        "sessions/illisible.recording",
        "models/brisé.json",
        "settings.json",
        "reference.json",
    ] {
        assert!(said.contains(&format!("{damaged} est abîmé")), "{damaged} :\n{said}");
        assert!(world.data("damaged").join(damaged.replace('/', "-")).exists(), "{damaged}");
    }
}

fn copy(from: &std::path::Path, to: &std::path::Path) {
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
    let told = Client::local(served.port).page().text();
    assert!(told.contains(&served.url), "{told}");
}

#[test]
fn a_folder_that_cannot_hold_data_is_said_to_be_so() {
    let scratch = tempfile::tempdir().unwrap();
    std::fs::write(scratch.path().join("data"), "un fichier, pas un dossier").unwrap();
    let error = Lab::open(options(scratch.path())).err().unwrap();
    assert!(error.to_string().contains("data"), "{error}");
}
