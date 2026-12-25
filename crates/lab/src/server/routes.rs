//! Ce qui répond à chaque adresse du tableau de [`crate::api`].

use std::sync::Arc;

use aimlabs_core::behavior::{BehaviorReport, Reference, SessionSummary};
use aimlabs_core::bench::{BenchConfig, BenchPlan};
use aimlabs_core::control::GameCommand;
use aimlabs_core::run::{Run, RunSummary};
use axum::extract::{Extension, Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::Response;
use axum::routing::{any, delete, get, post};
use axum::{Json, Router};
use tokio::task::spawn_blocking;

use super::guard::{self, Reach};
use super::pages;
use crate::api::{DetectorOverview, LabInfo, ReferenceChoice, TrainingRequest};
use crate::error::ApiError;
use crate::id::Id;
use crate::lab::Shared;
use crate::viewer::{Leash, Viewer};
use crate::{live, sessions, vision};

/// Un navigateur n'a rien à dire au-delà d'un « je suis là ».
const MESSAGE_BYTES: usize = 1 << 10;

type Lab = State<Arc<Shared>>;
type Answer<T> = Result<Json<T>, ApiError>;
/// Rien à répondre : c'est fait.
type Done = Result<StatusCode, ApiError>;
const DONE: Done = Ok(StatusCode::NO_CONTENT);

/// Tout ce que sert une porte. `leash` relie à elle ceux qui restent connectés.
pub fn router(lab: Arc<Shared>, reach: Reach, leash: Leash) -> Router {
    Router::new()
        .route("/api/lab", get(info))
        .route("/api/live", get(watch_live))
        .route("/api/vision", get(watch_vision))
        .route("/api/game", post(command))
        .route("/api/bench/plan", post(plan_bench))
        .route("/api/bots/{id}/start", post(start_bot))
        .route("/api/bots/stop", post(stop_bot))
        .route("/api/runs", get(runs))
        .route("/api/runs/{id}", get(run).delete(remove_run))
        .route("/api/sessions", get(sessions))
        .route("/api/sessions/{id}", get(session).delete(remove_session))
        .route("/api/reference", get(reference).put(choose_reference))
        .route("/api/detector", get(detector))
        .route("/api/detector/training", post(train).delete(stop_training))
        .route("/api/detector/models/{id}", delete(remove_model))
        // Sans quoi une adresse mal écrite rendrait l'interface.
        .route("/api", any(StatusCode::NOT_FOUND))
        .route("/api/", any(StatusCode::NOT_FOUND))
        .route("/api/{*rest}", any(StatusCode::NOT_FOUND))
        .route("/", get(pages::index))
        .route("/{*path}", get(pages::file))
        .layer(Extension(leash))
        .layer(from_fn_with_state(reach, guard::check))
        .with_state(lab)
}

async fn info(State(lab): Lab, headers: HeaderMap) -> Json<LabInfo> {
    Json(lab.info(pages::is_embedded(&headers)))
}

async fn watch_live(
    State(lab): Lab,
    Extension(leash): Extension<Leash>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let embedded = pages::is_embedded(&headers);
    let upgrade = upgrade.max_message_size(MESSAGE_BYTES);
    upgrade.on_upgrade(move |socket| live::show(lab, Viewer::new(socket, leash), embedded))
}

async fn watch_vision(State(lab): Lab, Extension(leash): Extension<Leash>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.max_message_size(MESSAGE_BYTES).on_upgrade(|socket| vision::show(lab, Viewer::new(socket, leash)))
}

async fn command(State(lab): Lab, Json(command): Json<GameCommand>) -> Done {
    lab.game.request(command).await?;
    DONE
}

async fn plan_bench(State(lab): Lab, Json(bench): Json<BenchConfig>) -> Answer<BenchPlan> {
    let plan = lab.aside(move |lab| match lab.catalog.weapons.iter().find(|weapon| weapon.slug == bench.weapon()) {
        Some(weapon) => bench.plan_at(weapon.shots_per_second),
        // Le jeu met l'arme de départ à la place de celle qu'il n'a pas.
        None => bench.plan(),
    });
    plan.await?.map(Json).map_err(|refused| ApiError::invalid(refused.to_string()))
}

async fn start_bot(State(lab): Lab, Path(id): Path<String>) -> Done {
    lab.start_bot(&id).await?;
    DONE
}

async fn stop_bot(State(lab): Lab) -> Done {
    lab.bots.stop().await;
    DONE
}

async fn runs(State(lab): Lab) -> Answer<Vec<RunSummary>> {
    lab.aside(|lab| lab.runs.list()).await.map(Json)
}

async fn run(State(lab): Lab, Path(id): Path<String>) -> Answer<Run> {
    let found = lab.aside(move |lab| lab.runs.get(&Id::parse(&id)?)).await?;
    found.map(Json).ok_or_else(unknown_run)
}

async fn remove_run(State(lab): Lab, Path(id): Path<String>) -> Done {
    let id = Id::parse(&id).ok_or_else(unknown_run)?;
    lab.aside(move |lab| lab.runs.remove(&id)).await?.map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => unknown_run(),
        _ => ApiError::internal(format!("Ce résultat n'a pas pu être supprimé : {error}")),
    })?;
    DONE
}

async fn sessions(State(lab): Lab) -> Answer<Vec<SessionSummary>> {
    lab.aside(|lab| lab.sessions.list()).await.map(Json)
}

async fn session(State(lab): Lab, Path(id): Path<String>) -> Answer<BehaviorReport> {
    let found = lab.aside(move |lab| lab.sessions.report(&Id::parse(&id)?)).await?;
    found.map(Json).ok_or_else(sessions::unknown)
}

async fn remove_session(State(lab): Lab, Path(id): Path<String>) -> Done {
    let id = Id::parse(&id).ok_or_else(sessions::unknown)?;
    lab.aside(move |lab| lab.sessions.remove(&id)).await??;
    DONE
}

async fn reference(State(lab): Lab) -> Json<Reference> {
    Json(lab.sessions.reference())
}

async fn choose_reference(State(lab): Lab, Json(choice): Json<ReferenceChoice>) -> Answer<Reference> {
    let reference = lab.aside(move |lab| lab.sessions.choose(choice.sessions)).await??;
    // Toutes les notes en dépendent : elles se refont sans faire attendre, et celles qui changent s'annoncent.
    spawn_blocking(move || lab.sessions.list());
    Ok(Json(reference))
}

async fn detector(State(lab): Lab) -> Answer<DetectorOverview> {
    lab.aside(|lab| lab.detector.refresh()).await.map(Json)
}

async fn train(State(lab): Lab, Json(request): Json<TrainingRequest>) -> Done {
    lab.detector.train(request).await?;
    DONE
}

async fn stop_training(State(lab): Lab) -> Done {
    lab.detector.stop().await;
    DONE
}

async fn remove_model(State(lab): Lab, Path(id): Path<String>) -> Done {
    lab.aside(move |lab| lab.detector.remove(&id)).await??;
    DONE
}

fn unknown_run() -> ApiError {
    ApiError::not_found("Ce résultat n'existe pas, ou plus.")
}
