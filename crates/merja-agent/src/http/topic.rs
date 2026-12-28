use axum::extract::{Path, State};
use merja_protocol::topic::{DecideTopic, TopicOutcome, TopicState};

use super::{Json, Shared};
use crate::error::{ApiError, ApiResult};

/// Changement de sujet en attente. Capacité `sessions.topic`.
#[utoipa::path(get, path = "/v1/sessions/{id}/topic", params(("id" = String, Path)), responses((status = 200, body = TopicState)), security(("token" = [])))]
pub async fn read(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<TopicState>> {
    app.sessions.get(&id)?;
    Ok(axum::Json(app.topics.read(&id)))
}

/// Ce que l'utilisateur décide de la carte.
#[utoipa::path(post, path = "/v1/sessions/{id}/topic", params(("id" = String, Path)), request_body = DecideTopic, responses((status = 200, body = TopicOutcome)), security(("token" = [])))]
pub async fn decide(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<DecideTopic>,
) -> ApiResult<axum::Json<TopicOutcome>> {
    // Une ouverture commencée va jusqu'au bout.
    let deciding = tokio::spawn(async move { app.topics.decide(&app, &id, request.action).await });
    let done = deciding.await.map_err(|error| ApiError::internal("the choice failed", error))??;
    Ok(axum::Json(done))
}
