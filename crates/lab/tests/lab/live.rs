//! `/api/live` : l'ouverture, le rythme, et les navigateurs lents.

use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};

use aimlabs_core::behavior::{RecordingChunk, Reference, SessionSummary};
use aimlabs_core::run::RunSummary;
use aimlabs_lab::api::{LabInfo, LiveMessage, ReferenceChoice};

use crate::client::Page;
use crate::world::{World, eventually, recording, run, whole, write_bot};

/// Le faux jeu compte ses images : le numéro de la prochaine que la page montrera.
fn next_state(page: &mut Page) -> u32 {
    let shown = |page: &Page| page.game.as_ref().map(|game| game.stats.shots);
    let before = shown(page);
    page.until("un autre état du jeu", |page| shown(page) != before);
    shown(page).unwrap()
}

#[test]
fn a_page_learns_everything_when_it_opens() {
    let world = World::new();
    world.lab.log("dit avant que la page ne s'ouvre");
    let mut live = world.client.socket("/api/live").unwrap();
    let opening: Vec<LiveMessage> = (0..6).map(|_| live.next().unwrap()).collect();
    let info: LabInfo = world.client.get("/api/lab").json();
    assert!(matches!(&opening[0], LiveMessage::Lab { info: told } if *told == info && !info.embedded));
    assert!(matches!(&opening[1], LiveMessage::Game { snapshot: None }));
    assert!(matches!(&opening[2], LiveMessage::Bots { programs } if programs.is_empty()));
    assert!(matches!(&opening[3], LiveMessage::Detector { overview } if overview.models.len() == 1));
    match &opening[4] {
        LiveMessage::BotLog { reset: true, lines } => assert_eq!(lines[0].text, "dit avant que la page ne s'ouvre"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(&opening[5], LiveMessage::TrainingLog { reset: true, lines } if lines.is_empty()));
}

/// Un avis attend quelqu'un, puis ne se répète pas : la page se rebranche à chaque fois qu'on la revoit.
#[test]
fn a_notice_is_told_once_to_whoever_is_there() {
    let world = World::new();
    let scratch = world.scratch.path();
    // Personne ne regarde.
    write_bot(scratch, "un", &[]);
    let mut page = world.client.page();
    page.told("bots/un/bot.toml");
    // Une ligne de plus lui est arrivée : le labo sait donc qu'elle a reçu ce qui précède.
    world.lab.log("la suite");
    page.until("la suite", |page| page.text().contains("la suite"));
    let mut other = world.client.page();
    write_bot(scratch, "deux", &[]);
    page.told("bots/deux/bot.toml");
    other.told("bots/deux/bot.toml");
    assert_eq!((page.notices.len(), other.notices.len()), (2, 1));
    // Le journal, lui, les garde tous.
    assert!(["un", "deux"].iter().all(|id| world.client.page().text().contains(&format!("bots/{id}/bot.toml"))));
}

/// Deux pages ouvertes sur le même labo n'apprennent pas la même chose de lui : l'une est dans la fenêtre du jeu.
#[test]
fn each_page_learns_where_it_is_shown() {
    let world = World::new();
    let inside = world.client.having("Cookie", Some("aimlabs-embedded=1"));
    assert_eq!((inside.page().lab.embedded, world.client.page().lab.embedded), (true, false));
}

#[test]
fn the_game_shows_itself_ten_times_a_second() {
    let world = World::new();
    world.attach();
    let mut page = world.client.page();
    next_state(&mut page);
    let start = Instant::now();
    let states: Vec<u32> = (0..20).map(|_| next_state(&mut page)).collect();
    let seconds = start.elapsed().as_secs_f32();
    assert!(seconds > 1.8, "20 états en {seconds} s");
    assert!(states.is_sorted_by(|a, b| a < b), "{states:?}");
}

/// Chaque page qui s'ouvre fait relire l'état du jeu : ces lectures en croisent d'autres.
#[test]
fn no_page_ever_sees_an_older_state() {
    let world = World::new();
    let _game = world.attach();
    let mut page = world.client.page();
    let mut states = vec![next_state(&mut page)];
    std::thread::scope(|scope| {
        let crowd: Vec<_> = (0..8).map(|_| scope.spawn(|| (0..40).for_each(|_| drop(world.client.page())))).collect();
        while !crowd.iter().all(|visitor| visitor.is_finished()) {
            states.push(next_state(&mut page));
        }
    });
    assert!(states.len() > 20 && states.is_sorted_by(|a, b| a < b), "{states:?}");
}

#[test]
fn nobody_watching_costs_the_game_nothing() {
    let world = World::new();
    let game = world.attach();
    let asked = || game.snapshots_asked.load(Ordering::Relaxed) + game.visions_asked.load(Ordering::Relaxed);
    sleep(Duration::from_millis(300));
    assert_eq!(asked(), 0);
    drop(world.client.page());
    let mut last = 0;
    eventually("plus personne ne demande rien", || {
        let before = std::mem::replace(&mut last, asked());
        sleep(Duration::from_millis(250));
        before == last
    });
}

#[test]
fn a_game_that_closes_says_so_once() {
    let world = World::new();
    let _game = world.attach();
    let mut live = world.client.socket("/api/live").unwrap();
    assert!(matches!(live.next(), Some(LiveMessage::Lab { .. })));
    assert!(matches!(live.next(), Some(LiveMessage::Game { snapshot: Some(_) })));
    world.lab.detach_game();
    while !matches!(live.next(), Some(LiveMessage::Game { snapshot: None })) {}
    sleep(Duration::from_millis(300));
    world.lab.log("la suite");
    // Rien d'autre n'a été dit entre les deux.
    match live.next() {
        Some(LiveMessage::BotLog { lines, .. }) => assert_eq!(lines[0].text, "la suite"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_session_is_announced_while_it_is_being_recorded() {
    let world = World::new();
    let mut page = world.client.page();
    let bytes = recording(12);
    let (start, rest) = bytes.split_at(bytes.len() / 2);
    world.lab.record(RecordingChunk { session: 1, bytes: start.to_vec(), last: false });
    page.until("elle commence", |page| !page.sessions.is_empty());
    let begun = page.sessions[0].clone();
    assert!(begun.ongoing && (1..12).contains(&begun.shots), "{begun:?}");
    world.lab.record(RecordingChunk { session: 1, bytes: rest.to_vec(), last: false });
    page.until("elle avance", |page| page.sessions.last().unwrap().shots == 12);
    assert!(page.sessions.last().unwrap().ongoing);
    world.lab.record(RecordingChunk { session: 1, bytes: Vec::new(), last: true });
    page.until("elle est finie", |page| !page.sessions.last().unwrap().ongoing);
    // Toujours la même, et rien ne la redit en cours ensuite.
    assert!(page.sessions.iter().all(|session| session.id == begun.id));
    sleep(Duration::from_millis(2500));
    let last = page.sessions.last().unwrap().clone();
    world.lab.record(whole(2, 1));
    page.until("la suivante", |page| page.sessions.last().unwrap().id != begun.id);
    let told: Vec<_> = page.sessions.iter().filter(|session| session.id == begun.id).collect();
    assert_eq!(told.last(), Some(&&last));
}

#[test]
fn a_saved_result_is_announced() {
    let world = World::new();
    let mut page = world.client.page();
    let id = world.lab.save_run(run(1_798_000_000, 0.5));
    page.until("le résultat est annoncé", |page| !page.saved.is_empty());
    assert_eq!(page.saved[0].id, id);
    assert_eq!(world.client.get("/api/runs").json::<Vec<RunSummary>>(), page.saved);
}

/// Rien ne se perd ni ne se répète : une page suit la liste des parties sans jamais la relire.
#[test]
fn a_session_is_announced_when_it_is_saved_and_when_its_mark_changes() {
    let world = World::new();
    // Une partie d'avant que la page ne s'ouvre, et la liste que la page lit en s'ouvrant : ce n'est pas une nouvelle.
    world.lab.record(whole(1, 60));
    let list = || world.client.get("/api/sessions").json::<Vec<SessionSummary>>();
    eventually("la première partie est gardée", || list().len() == 1);
    let mut page = world.client.page();
    let mut other = world.client.page();
    let long = list().remove(0);

    world.lab.record(whole(2, 3));
    page.until("la partie est annoncée", |page| !page.sessions.is_empty());
    let short = page.sessions[0].clone();
    assert_eq!((short.shots, short.score, page.sessions.len()), (3, None, 1));
    let mut known = [long.clone(), short.clone()];
    known.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
    assert_eq!(list(), known);

    // La référence change : la longue a une note et y entre. La courte n'a pas assez d'appuis, rien ne change pour elle.
    let choose = |sessions: Vec<String>| {
        world.client.send("PUT", "/api/reference", &ReferenceChoice { sessions }).json::<Reference>();
    };
    choose(vec![long.id.clone()]);
    page.until("sa note est annoncée", |page| page.sessions.len() == 2);
    let judged = page.sessions[1].clone();
    assert_eq!((&judged.id, judged.in_reference, judged.score.is_some()), (&long.id, true, true));

    // Sans référence, elle redevient ce qu'elle était. Une autre page l'apprend aussi : si elle est lente, sans l'étape du
    // milieu.
    choose(vec![]);
    page.until("son ancienne note est annoncée", |page| page.sessions.len() == 3);
    assert_eq!(page.sessions[2], long);
    other.until("les mêmes annonces", |page| page.sessions.last() == Some(&long));
    assert_eq!(other.sessions[0], short);

    // Relire la liste n'annonce rien, et une partie supprimée ne s'annonce pas non plus.
    list();
    world.client.delete(&format!("/api/sessions/{}", short.id)).done();
    world.lab.record(whole(3, 5));
    page.until("la suivante", |page| page.sessions.len() == 4);
    assert_eq!(page.sessions[3].shots, 5);
}

#[test]
fn a_slow_page_skips_states_without_slowing_the_others() {
    let world = World::new();
    let game = world.attach();
    // Des états si gros que quelques-uns suffisent à remplir les tampons du système.
    game.weigh(100_000);
    let mut slow = world.client.cramped().page();
    let mut quick = world.client.page();
    let start = Instant::now();
    for _ in 0..30 {
        next_state(&mut quick);
    }
    assert!(start.elapsed() < Duration::from_secs(6), "la page rapide a attendu : {:?}", start.elapsed());

    // Ce qui est gardé pendant ce temps ne se saute pas, sauf ce qui est supprimé avant qu'elle l'ait lu.
    let mut saved: Vec<String> = (0..40).map(|number| world.lab.save_run(run(1_798_000_000 + number, 0.5))).collect();
    let runs = || world.client.get("/api/runs").json::<Vec<RunSummary>>();
    eventually("les quarante résultats sont gardés", || runs().len() == 40);
    world.client.delete(&format!("/api/runs/{}", saved.remove(30))).done();
    let sessions = || world.client.get("/api/sessions").json::<Vec<SessionSummary>>();
    for number in 1..=2 {
        world.lab.record(whole(number, 3));
    }
    eventually("les deux parties sont gardées", || sessions().len() == 2);
    // Le temps que leur annonce soit faite.
    sleep(Duration::from_millis(200));
    let [kept, removed] = &sessions()[..] else { unreachable!() };
    world.client.delete(&format!("/api/sessions/{}", removed.id)).done();

    // Trente états ont passé. La page lente en retrouve quelques vieux dans les tuyaux, puis le présent.
    let now = game.state().stats.shots;
    let mut seen = vec![next_state(&mut slow)];
    while *seen.last().unwrap() < now {
        seen.push(next_state(&mut slow));
    }
    assert!(seen.is_sorted_by(|a, b| a < b), "dans le désordre : {seen:?}");
    assert!(seen.len() < 15, "des états périmés faisaient la queue : {seen:?}");
    slow.until("tout ce qui a été gardé", |page| page.saved.len() == saved.len() && !page.sessions.is_empty());
    next_state(&mut slow);
    assert!(slow.saved.iter().map(|run| &run.id).eq(&saved), "{:?}", slow.saved);
    assert!(slow.sessions.iter().eq([kept]), "{:?}", slow.sessions);
}

#[test]
fn closing_the_lab_closes_the_page() {
    let world = World::new();
    let mut page = world.client.page();
    drop(world);
    while page.listen() {}
}
