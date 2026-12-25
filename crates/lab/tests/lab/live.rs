//! `/api/live` : l'ouverture, le rythme, et les navigateurs lents.

use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};

use aimlabs_core::run::RunSummary;
use aimlabs_lab::api::LiveMessage;

use crate::client::Page;
use crate::world::{World, eventually, run};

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
    let opening: Vec<LiveMessage> = (0..4).map(|_| live.next().unwrap()).collect();
    assert!(matches!(&opening[0], LiveMessage::Game { snapshot: None }));
    assert!(matches!(&opening[1], LiveMessage::Bots { programs } if programs.is_empty()));
    assert!(matches!(&opening[2], LiveMessage::Detector { overview } if overview.models.len() == 1));
    match &opening[3] {
        LiveMessage::BotLog { reset: true, lines } => assert_eq!(lines[0].text, "dit avant que la page ne s'ouvre"),
        other => panic!("{other:?}"),
    }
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
fn a_saved_result_is_announced() {
    let world = World::new();
    let mut page = world.client.page();
    let id = world.lab.save_run(run(1_798_000_000, 0.5));
    page.until("le résultat est annoncé", |page| !page.saved.is_empty());
    assert_eq!(page.saved[0].id, id);
    assert_eq!(world.client.get("/api/runs").json::<Vec<RunSummary>>(), page.saved);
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

    // Trente états ont passé. La page lente en retrouve quelques vieux dans les tuyaux, puis le présent.
    let now = game.state().stats.shots;
    let mut seen = vec![next_state(&mut slow)];
    while *seen.last().unwrap() < now {
        seen.push(next_state(&mut slow));
    }
    assert!(seen.is_sorted_by(|a, b| a < b), "dans le désordre : {seen:?}");
    assert!(seen.len() < 15, "des états périmés faisaient la queue : {seen:?}");
}

#[test]
fn closing_the_lab_closes_the_page() {
    let world = World::new();
    let mut page = world.client.page();
    drop(world);
    while page.listen() {}
}
