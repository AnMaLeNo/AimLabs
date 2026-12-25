//! Ce qui répond à chaque adresse du tableau de [`crate::api`].

use std::sync::Arc;

use aimlabs_core::behavior::{BehaviorReport, Reference, SessionSummary};
use aimlabs_core::bench::{BenchConfig, BenchPlan};
use aimlabs_core::control::GameCommand;
use aimlabs_core::run::{Run, RunSummary};
use axum::extract::{Extension, FromRequest, Path, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::REQUEST_TIME;
use super::code::Code;
use super::guard::{self, Reach};
use super::pages;
use crate::api::{DetectorOverview, LabInfo, NewBot, ReferenceChoice, TrainingRequest};
use crate::error::{ApiError, reason};
use crate::id::Id;
use crate::lab::Shared;
use crate::viewer::{Leash, Viewer};
use crate::{live, sessions, template, vision};

/// Un navigateur n'a rien à dire au-delà d'un « je suis là ».
const MESSAGE_BYTES: usize = 1 << 10;

type Lab = State<Arc<Shared>>;
type Answer<T> = Result<Json<T>, ApiError>;
/// Rien à répondre : c'est fait.
type Done = Result<StatusCode, ApiError>;
const DONE: Done = Ok(StatusCode::NO_CONTENT);

/// Le contenu d'une demande, en JSON, s'il arrive à temps.
struct Sent<T>(T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Sent<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        match timeout(REQUEST_TIME, Json::from_request(request, state)).await {
            Ok(Ok(Json(content))) => Ok(Self(content)),
            Ok(Err(refused)) => Err(refused.into_response()),
            Err(_) => Err(StatusCode::REQUEST_TIMEOUT.into_response()),
        }
    }
}

/// Tout ce que sert une porte. Elle y ajoute, pour chaque connexion, la [`Leash`] qui y relie ceux qui restent.
pub fn router(lab: Arc<Shared>, reach: Reach) -> Router {
    Router::new()
        .route("/api/lab", get(info))
        .route("/api/lab/code", post(change_code))
        .route("/api/live", get(watch_live))
        .route("/api/vision", get(watch_vision))
        .route("/api/game", post(command))
        .route("/api/bench/plan", post(plan_bench))
        .route("/api/bots", post(create_bot))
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
        .layer(Extension(reach.clone()))
        .layer(from_fn_with_state(reach, guard::check))
        .with_state(lab)
}

async fn info(State(lab): Lab, headers: HeaderMap) -> Json<LabInfo> {
    Json(lab.info(pages::is_embedded(&headers)))
}

/// Un nouveau code : ceux qui étaient entrés avec l'ancien sortent. Le navigateur qui le demande reçoit le nouveau, sans quoi
/// il sortirait avec eux.
async fn change_code(State(lab): Lab, Extension(reach): Extension<Reach>) -> Result<Response, ApiError> {
    let code = lab.aside(|lab| Code::draw(&lab.disk)).await?.map_err(|error| {
        ApiError::internal(format!("Le nouveau code n'a pas pu être enregistré : {}.", reason(&error)))
    })?;
    lab.code_changed.notify_one();
    Ok(match reach {
        Reach::Local => StatusCode::NO_CONTENT.into_response(),
        Reach::Network(_) => ([guard::pass(&code)], StatusCode::NO_CONTENT).into_response(),
    })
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

async fn command(State(lab): Lab, Sent(command): Sent<GameCommand>) -> Done {
    lab.game.request(command).await?;
    DONE
}

async fn plan_bench(State(lab): Lab, Sent(bench): Sent<BenchConfig>) -> Answer<BenchPlan> {
    let plan = lab.aside(move |lab| match lab.catalog.weapons.iter().find(|weapon| weapon.slug == bench.weapon()) {
        Some(weapon) => bench.plan_at(weapon.shots_per_second),
        // Le jeu met l'arme de départ à la place de celle qu'il n'a pas.
        None => bench.plan(),
    });
    plan.await?.map(Json).map_err(|refused| ApiError::invalid(refused.to_string()))
}

async fn create_bot(State(lab): Lab, Sent(NewBot { name }): Sent<NewBot>) -> Done {
    let created = lab.aside(move |lab| {
        template::create(lab.bots.dir(), &name)?;
        // La liste le montre dès la réponse.
        lab.bots.refresh();
        Ok(())
    });
    created.await??;
    DONE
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
        _ => ApiError::internal(format!("Ce résultat n'a pas pu être supprimé : {}.", reason(&error))),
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

async fn choose_reference(State(lab): Lab, Sent(choice): Sent<ReferenceChoice>) -> Answer<Reference> {
    let reference = lab.aside(move |lab| lab.sessions.choose(choice.sessions)).await??;
    // Toutes les notes en dépendent : elles se refont sans faire attendre, et celles qui changent s'annoncent.
    spawn_blocking(move || lab.sessions.list());
    Ok(Json(reference))
}

async fn detector(State(lab): Lab) -> Answer<DetectorOverview> {
    lab.aside(|lab| lab.detector.refresh()).await.map(Json)
}

async fn train(State(lab): Lab, Sent(request): Sent<TrainingRequest>) -> Done {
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
