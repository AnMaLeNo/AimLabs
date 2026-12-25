//! `/api/live` : ce qui se passe, au moment où ça se passe.
//!
//! Chaque sorte de message a sa dernière valeur, que tous les navigateurs lisent à leur rythme : un navigateur lent
//! saute les états qu'il n'a pas eu le temps de voir, et n'en voit jamais un plus ancien que le précédent.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes};
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval};

use crate::api::LiveMessage;
use crate::lab::Shared;
use crate::viewer::Viewer;

/// L'état du jeu : dix fois par seconde.
const GAME_PACE: Duration = Duration::from_millis(100);
/// Les dossiers où l'on peut poser un programme ou un modèle à la main.
const FOLDERS_PACE: Duration = Duration::from_secs(1);

impl LiveMessage {
    pub(crate) fn to_text(&self) -> Utf8Bytes {
        serde_json::to_string(self).expect("un message du direct s'écrit toujours en JSON").into()
    }
}

pub async fn show(lab: Arc<Shared>, mut viewer: Viewer) {
    let _ticket = lab.audience.enter();
    // Personne ne regardait, peut-être : ce qui a été montré la dernière fois a vieilli.
    lab.game.refresh().await;
    lab.refresh_folders().await;

    let mut game = lab.game.subscribe();
    let mut bots = lab.bots.subscribe();
    let mut detector = lab.detector.subscribe();
    let mut runs = lab.saved.subscribe();
    let mut log = lab.journal.reader();

    let news = log.next().await;
    let opening = [
        latest(&mut game),
        LiveMessage::Bots { programs: latest(&mut bots) }.to_text(),
        LiveMessage::Detector { overview: latest(&mut detector) }.to_text(),
        LiveMessage::BotLog { reset: news.reset, lines: news.lines }.to_text(),
    ];
    for message in opening {
        if viewer.send(Message::Text(message)).await.is_err() {
            return;
        }
    }
    loop {
        let message = tokio::select! {
            _ = viewer.gone() => return,
            Ok(()) = game.changed() => latest(&mut game),
            Ok(()) = bots.changed() => LiveMessage::Bots { programs: latest(&mut bots) }.to_text(),
            Ok(()) = detector.changed() => LiveMessage::Detector { overview: latest(&mut detector) }.to_text(),
            news = log.next() => LiveMessage::BotLog { reset: news.reset, lines: news.lines }.to_text(),
            // Un navigateur très en retard ne voit pas passer les plus anciens : la liste, elle, les aura.
            Ok(run) = runs.recv() => LiveMessage::RunSaved { run }.to_text(),
        };
        if viewer.send(Message::Text(message)).await.is_err() {
            return;
        }
    }
}

/// La dernière valeur, notée comme vue.
pub fn latest<T: Clone>(feed: &mut watch::Receiver<T>) -> T {
    feed.borrow_and_update().clone()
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
