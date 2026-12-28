use axum::extract::{Path, State};
use axum::http::StatusCode;
use merja_protocol::waits::{AddWait, WaitAnswer, Waits};

use super::{Json, Shared};
use crate::error::ApiResult;

/// Attentes d'une session. Capacité `sessions.waits`.
#[utoipa::path(get, path = "/v1/sessions/{id}/waits", params(("id" = String, Path)), responses((status = 200, body = Waits)), security(("token" = [])))]
pub async fn list(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Waits>> {
    app.sessions.get(&id)?;
    Ok(axum::Json(app.waits.read(&id)))
}

/// Demande à être prévenu. Déjà fait, le résultat revient aussitôt et rien n'est enregistré.
#[utoipa::path(post, path = "/v1/sessions/{id}/waits", params(("id" = String, Path)), request_body = AddWait, responses((status = 201, body = WaitAnswer)), security(("token" = [])))]
pub async fn add(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<AddWait>,
) -> ApiResult<(StatusCode, axum::Json<WaitAnswer>)> {
    Ok((StatusCode::CREATED, axum::Json(app.waits.add(&app, &id, request).await?)))
}

/// Ne plus attendre.
#[utoipa::path(delete, path = "/v1/sessions/{id}/waits/{wait}", params(("id" = String, Path), ("wait" = String, Path)), responses((status = 200, body = Waits)), security(("token" = [])))]
pub async fn cancel(
    State(app): Shared,
    Path((id, wait)): Path<(String, String)>,
) -> ApiResult<axum::Json<Waits>> {
    Ok(axum::Json(app.waits.cancel(&app.sessions, &id, &wait)?))
}
