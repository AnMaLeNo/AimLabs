//! `/api/live` : ce qui se passe, au moment où ça se passe.
//!
//! Chaque sorte de message a sa dernière valeur, que tous les navigateurs lisent à leur rythme : un navigateur lent
//! saute les états qu'il n'a pas eu le temps de voir, et n'en voit jamais un plus ancien que le précédent. Ce qui est
//! gardé s'annonce chose par chose, et rien ne s'en perd (voir [`crate::news`]).

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep};

use crate::api::LiveMessage;
use crate::journal::News;
use crate::lab::Shared;
use crate::viewer::Viewer;

/// L'état du jeu : dix fois par seconde.
const GAME_PACE: Duration = Duration::from_millis(100);
/// Les dossiers où l'on peut poser un bot ou un modèle à la main.
const FOLDERS_PACE: Duration = Duration::from_secs(1);
/// La partie qui s'enregistre.
const SESSIONS_PACE: Duration = Duration::from_secs(2);
/// Elle se relit en entier : plus elle est longue, moins on la relit, pour n'y passer qu'une petite part du temps.
const SESSIONS_REST: u32 = 50;

impl LiveMessage {
    pub(crate) fn to_text(&self) -> Utf8Bytes {
        serde_json::to_string(self).expect("un message du direct s'écrit toujours en JSON").into()
    }
}

/// `embedded` : la page est dans la fenêtre du jeu.
pub async fn show(lab: Arc<Shared>, mut viewer: Viewer, embedded: bool) {
    let _ticket = lab.audience.enter();
    // Personne ne regardait, peut-être : ce qui a été montré la dernière fois a vieilli.
    lab.game.refresh().await;
    lab.refresh_folders().await;

    let mut remote_urls = lab.remote_urls.subscribe();
    let mut game = lab.game.subscribe();
    let mut bots = lab.bots.subscribe();
    let mut detector = lab.detector.subscribe();
    let mut bot_log = lab.journal.reader();
    let mut training_log = lab.detector.journal.reader();
    let mut runs = lab.runs.saved();
    let mut sessions = lab.sessions.told();
    let mut notices = lab.journal.notices().reader();

    let opening = [
        LiveMessage::Lab { info: lab.info(embedded) }.to_text(),
        latest(&mut game),
        LiveMessage::Bots { programs: latest(&mut bots) }.to_text(),
        LiveMessage::Detector { overview: latest(&mut detector) }.to_text(),
        bot_lines(bot_log.next().await),
        training_lines(training_log.next().await),
    ];
    for message in opening {
        if viewer.send(Message::Text(message)).await.is_err() {
            return;
        }
    }
    loop {
        let message = tokio::select! {
            _ = viewer.gone() => return,
            Ok(()) = remote_urls.changed() => LiveMessage::Lab { info: lab.info(embedded) }.to_text(),
            Ok(()) = game.changed() => latest(&mut game),
            Ok(()) = bots.changed() => LiveMessage::Bots { programs: latest(&mut bots) }.to_text(),
            Ok(()) = detector.changed() => LiveMessage::Detector { overview: latest(&mut detector) }.to_text(),
            news = bot_log.next() => bot_lines(news),
            news = training_log.next() => training_lines(news),
            run = runs.next() => LiveMessage::RunSaved { run }.to_text(),
            session = sessions.next() => LiveMessage::SessionSaved { session }.to_text(),
            text = notices.next() => LiveMessage::Notice { text }.to_text(),
        };
        if viewer.send(Message::Text(message)).await.is_err() {
            return;
        }
        lab.journal.notices().confirm(&notices);
    }
}

fn bot_lines(News { reset, lines }: News) -> Utf8Bytes {
    LiveMessage::BotLog { reset, lines }.to_text()
}

fn training_lines(News { reset, lines }: News) -> Utf8Bytes {
    LiveMessage::TrainingLog { reset, lines }.to_text()
}

/// La dernière valeur, notée comme vue.
pub fn latest<T: Clone>(feed: &mut watch::Receiver<T>) -> T {
    feed.borrow_and_update().clone()
}

/// Montre une valeur à ceux qui la suivent, si elle a changé.
pub fn publish<T: PartialEq>(feed: &watch::Sender<T>, value: T) {
    feed.send_if_modified(|shown| {
        let news = *shown != value;
        *shown = value;
        news
    });
}

/// Relit l'état du jeu tant que quelqu'un regarde.
pub async fn follow_game(lab: Arc<Shared>) {
    let mut pace = interval(GAME_PACE);
    pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        lab.audience.present().await;
        pace.tick().await;
        lab.game.refresh().await;
    }
}

/// Relit la partie qui s'enregistre tant que quelqu'un regarde, et annonce où elle en est.
pub async fn follow_sessions(lab: Arc<Shared>) {
    loop {
        lab.audience.present().await;
        let start = Instant::now();
        if let Err(error) = lab.aside(|lab| _ = lab.sessions.follow()).await {
            tracing::error!("{}", error.message);
        }
        sleep(SESSIONS_PACE.max(start.elapsed() * SESSIONS_REST)).await;
    }
}

/// Relit les dossiers tant que quelqu'un regarde. Une relecture ne coûte que quelques `stat` ; et contrairement aux
/// avertissements du système, elle marche sur tous les disques et ne parcourt pas ce que les programmes y compilent.
pub async fn follow_folders(lab: Arc<Shared>) {
    let mut pace = interval(FOLDERS_PACE);
    pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        lab.audience.present().await;
        pace.tick().await;
        lab.refresh_folders().await;
    }
}
