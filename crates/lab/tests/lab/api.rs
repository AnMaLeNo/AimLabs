//! Chaque adresse du tableau de `api.rs`, et ses refus.

use aimlabs_core::behavior::{BehaviorReport, RecordingChunk, Reference, SessionSummary};
use aimlabs_core::bench::{BenchConfig, BenchPlan, CrossingConfig};
use aimlabs_core::control::GameCommand;
use aimlabs_core::run::{PlayerSummary, Run, RunSummary};
use aimlabs_core::settings::Stage;
use aimlabs_lab::api::{LabInfo, ReferenceChoice};

use crate::world::{World, eventually, recording, run, whole};

#[test]
fn the_lab_introduces_itself() {
    let world = World::new();
    let info: LabInfo = world.client.get("/api/lab").json();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!((info.agents[0].slug.as_str(), info.weapons[0].slug.as_str()), ("jett", "vandal"));
    assert_eq!(info.data_dir, world.scratch.path().join("data").display().to_string());
    assert_eq!(info.bots_dir, world.scratch.path().join("bots").display().to_string());
    assert_eq!((info.embedded, info.remote_urls), (false, vec![]));
}

#[test]
fn a_command_reaches_the_game_and_comes_back_with_its_answer() {
    let world = World::new();
    let game = world.attach();
    world.client.send("POST", "/api/game", &GameCommand::SetStage(Stage::Arena)).done();
    eventually("le jeu a changé de terrain", || game.state().settings.stage == Stage::Arena);
    let refused = world.client.send("POST", "/api/game", &GameCommand::Quit);
    assert_eq!(refused.refusal(409), "Le faux jeu ne se ferme pas.");
    // Le faux jeu ne sait pas faire le reste et abandonne la réponse.
    world.client.send("POST", "/api/game", &GameCommand::Reset).refusal(409);
}

#[test]
fn without_a_game_a_command_is_refused() {
    let world = World::new();
    let ask = || world.client.send("POST", "/api/game", &GameCommand::Pause);
    assert_eq!(ask().refusal(409), "Aucun jeu n'est ouvert.");
    world.attach();
    world.lab.detach_game();
    ask().refusal(409);
}

#[test]
fn a_senseless_request_is_refused_in_a_sentence() {
    let world = World::new();
    let game = |kind, body| world.client.call("POST", "/api/game", Some((kind, body)));
    assert!(game("application/json", "{\"do\":\"fly\"}").refusal(422).contains("fly"));
    game("application/json", "{\"do\":").refusal(400);
    game("text/plain", "{\"do\":\"pause\"}").refusal(415);
    // Deux mégaoctets, plus un octet.
    game("application/json", &format!("\"{}\"", "a".repeat((2 << 20) - 1))).refusal(413);
    world.client.get("/api/game").refusal(405);
    world.client.get("/api/live").refusal(400);
    for unknown in ["/api", "/api/", "/api/nothing", "/api/runs/a/b"] {
        world.client.get(unknown).refusal(404);
    }
    world.client.get("/api/runs/%ff").refusal(400);
}

#[test]
fn a_bench_is_planned_with_the_real_weapon() {
    let world = World::new();
    let plan = |bench: &BenchConfig| world.client.send("POST", "/api/bench/plan", bench);
    let crossing = |weapon: &str| {
        BenchConfig::Crossing(CrossingConfig { weapon: weapon.into(), distances: vec![5.0], ..Default::default() })
    };
    // Une arme du catalogue, à sa cadence ; le jeu remplace celle qu'il n'a pas, et le plan aussi.
    let slow = plan(&crossing("escargot")).json::<BenchPlan>();
    assert_eq!(slow, crossing("escargot").plan_at(0.1).unwrap());
    assert_ne!(slow, crossing("escargot").plan().unwrap());
    assert_eq!(plan(&crossing("inconnue")).json::<BenchPlan>(), crossing("inconnue").plan().unwrap());

    // Ce qui ne peut pas se jouer : la phrase que dirait le jeu.
    let empty = BenchConfig::Crossing(CrossingConfig { distances: vec![], ..Default::default() });
    assert_eq!(plan(&empty).refusal(422), empty.check().unwrap_err().to_string());
    let nonsense = world.client.call("POST", "/api/bench/plan", Some(("application/json", "{\"kind\":\"danse\"}")));
    assert!(nonsense.refusal(422).contains("danse"));
}

#[test]
fn results_are_listed_read_and_removed() {
    let world = World::new();
    let list = || world.client.get("/api/runs").json::<Vec<RunSummary>>();
    assert_eq!(list(), vec![]);
    let older = world.lab.save_run(run(1_798_000_000, 0.5));
    let newer = world.lab.save_run(run(1_798_000_500, 0.75));
    eventually("les deux résultats sont gardés", || list().len() == 2);
    assert_eq!(list().iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), [&newer, &older]);

    let full: Run = world.client.get(&format!("/api/runs/{older}")).json();
    assert_eq!(full, Run { id: older.clone(), ..run(1_798_000_000, 0.5) });
    assert_eq!(list()[1], RunSummary::from(&full));
    // La liste dit qui a joué, ce qu'il avait de changé et dans quelles conditions : de quoi ne classer ensemble que ce qui
    // se compare. Les explications restent dans le résultat entier.
    let line = &list()[1];
    let changed = vec!["Confiance minimale : 0,35".into()];
    assert_eq!(line.player, PlayerSummary::Bot { name: "Tireur".into(), version: "1".into(), changed, remote: false });
    assert_eq!((line.view, line.gpu.as_str(), line.fps), ([1920, 1080], "Carte d'essai", 240.0));
    assert!(!world.client.get("/api/runs").text().contains("il ne tire pas"));

    world.client.delete(&format!("/api/runs/{older}")).done();
    world.client.delete(&format!("/api/runs/{older}")).refusal(404);
    world.client.get(&format!("/api/runs/{older}")).refusal(404);
    assert_eq!(list().len(), 1);
}

#[test]
fn a_name_never_leads_out_of_its_folder() {
    let world = World::with(|scratch| {
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        std::fs::write(scratch.join("data/precieux.json"), "{}").unwrap();
    });
    for kind in ["runs", "sessions", "detector/models"] {
        for escape in ["..%2Fprecieux", "..%5Cprecieux", "%2E%2E%2Fprecieux", "precieux%00"] {
            let path = format!("/api/{kind}/{escape}");
            world.client.delete(&path).refusal(404);
        }
    }
    assert!(world.data("precieux.json").exists());
}

#[test]
fn a_session_is_in_the_list_while_it_is_being_recorded() {
    let world = World::new();
    let list = || world.client.get("/api/sessions").json::<Vec<SessionSummary>>();
    // Par morceaux, coupés n'importe où, le premier avant même la fin de l'en-tête.
    let bytes = recording(12);
    let piece = |range: std::ops::Range<usize>, last| RecordingChunk { session: 1, bytes: bytes[range].to_vec(), last };
    world.lab.record(piece(0..10, false));
    world.lab.record(piece(10..150, false));
    eventually("elle est là, en cours", || list().iter().any(|session| session.ongoing));
    let ongoing = list().remove(0);
    assert!((1..12).contains(&ongoing.shots), "{ongoing:?}");
    let path = format!("/api/sessions/{}", ongoing.id);
    assert_eq!(world.client.get(&path).json::<BehaviorReport>().session, ongoing);
    // Pas encore de quoi la supprimer, ni en faire une référence.
    assert!(world.client.delete(&path).refusal(409).contains("s'enregistre encore"));
    let choice = ReferenceChoice { sessions: vec![ongoing.id.clone()] };
    assert!(world.client.send("PUT", "/api/reference", &choice).refusal(409).contains("s'enregistre encore"));

    // Une autre commence pendant que la première finit.
    world.lab.record(piece(150..bytes.len(), true));
    world.lab.record(RecordingChunk { last: false, ..whole(2, 1) });
    eventually("la première est finie", || list().iter().any(|session| !session.ongoing));
    let finished = list().into_iter().find(|session| !session.ongoing).unwrap();
    assert_eq!((&finished.id, finished.shots), (&ongoing.id, 12));
    assert!(now().abs_diff(finished.started_at) < 5);

    // Le jeu se ferme sans finir l'autre : elle est gardée telle quelle. Puis il recompte depuis un.
    world.lab.detach_game();
    world.lab.record(whole(1, 2));
    eventually("les trois parties sont là", || list().iter().filter(|session| !session.ongoing).count() == 3);
    let mut shots: Vec<u32> = list().iter().map(|session| session.shots).collect();
    shots.sort();
    assert_eq!(shots, [1, 2, 12]);
}

#[test]
fn sessions_are_judged_again_when_the_reference_changes() {
    let world = World::new();
    let list = World::sessions;
    world.lab.record(whole(1, 3));
    eventually("la première partie est gardée", || list(&world).len() == 1);
    let short = list(&world)[0].id.clone();
    // Pas la même seconde : la plus récente d'abord.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    world.lab.record(whole(2, 60));
    eventually("la seconde aussi", || list(&world).len() == 2);
    let long = list(&world)[0].id.clone();

    let judged = |world: &World| -> Vec<(String, bool, bool)> {
        list(world).into_iter().map(|session| (session.id, session.score.is_some(), session.in_reference)).collect()
    };
    let nobody = [(long.clone(), false, false), (short.clone(), false, false)];
    assert_eq!(judged(&world), nobody);
    let report: BehaviorReport = world.client.get(&format!("/api/sessions/{long}")).json();
    assert_eq!((report.session.id.as_str(), report.session.shots), (long.as_str(), 60));

    // Une référence : une partie qui n'existe pas l'empêche, une bonne la fait.
    let choose = |sessions: &[&str]| {
        let sessions = sessions.iter().map(|id| (*id).to_owned()).collect();
        world.client.send("PUT", "/api/reference", &ReferenceChoice { sessions })
    };
    assert_eq!(world.client.get("/api/reference").json::<Reference>(), Reference::default());
    choose(&[&long, "1kvp5f0x7qa"]).refusal(404);
    assert_eq!(judged(&world), nobody);
    let reference: Reference = choose(&[&long, &long]).json();
    assert_eq!((reference.windows, &reference.sessions), (4, &vec![long.clone()]));
    // La courte n'a pas assez d'appuis pour ressembler à quoi que ce soit.
    let compared = [(long.clone(), true, true), (short.clone(), false, false)];
    assert_eq!(judged(&world), compared);

    // Rouvert, le labo retrouve la référence.
    let world = world.reopened();
    assert_eq!(world.client.get("/api/reference").json::<Reference>(), reference);
    assert_eq!(judged(&world), compared);

    // Celle qui sert de référence ne se supprime pas ; elle s'en retire d'abord.
    let long_path = format!("/api/sessions/{long}");
    world.client.delete(&long_path).refusal(409);
    let none = ReferenceChoice { sessions: vec![] };
    assert_eq!(world.client.send("PUT", "/api/reference", &none).json::<Reference>(), Reference::default());
    world.client.delete(&long_path).done();
    world.client.get(&long_path).refusal(404);
    world.client.delete(&long_path).refusal(404);
    assert_eq!(judged(&world), [(short, false, false)]);
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

#[test]
fn the_page_answers_every_other_address() {
    let world = World::new();
    // Construite ou non, c'est une page, jamais une erreur en JSON.
    for path in ["/", "/resultats/1kvp5f0x7qa", "/n%27importe/quoi"] {
        let page = world.client.get(path);
        assert!([200, 503].contains(&page.status) && page.text().contains("<html"), "{path} : {}", page.status);
        assert_eq!(page.header("content-type"), "text/html; charset=utf-8");
    }
    assert_eq!(world.client.post("/").status, 405);
}

#[test]
fn the_page_knows_when_it_is_in_the_window_of_the_game() {
    let world = World::new();
    let entered = world.client.get("/?embedded");
    assert_eq!((entered.status, entered.header("location")), (303, "/"));
    let cookie = entered.header("set-cookie").split(';').next().unwrap().to_owned();
    let inside = world.client.having("Cookie", Some(&cookie));
    assert!(inside.get("/api/lab").json::<LabInfo>().embedded);
    assert!(!world.client.get("/api/lab").json::<LabInfo>().embedded);
}
