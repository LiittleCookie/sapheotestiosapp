use axum::extract::{Path, State};
use axum::http::StatusCode;
use merja_protocol::recap::{AskRecap, Recap};

use super::{Json, Shared};
use crate::error::{ApiError, ApiResult};

/// Reprise d'une session. Capacité `sessions.recap`.
#[utoipa::path(get, path = "/v1/sessions/{id}/recap", params(("id" = String, Path)), responses((status = 200, body = Recap)), security(("token" = [])))]
pub async fn read(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Recap>> {
    app.sessions.get(&id)?;
    Ok(axum::Json(app.recaps.read(&id)))
}

/// Demande une reprise. Déjà en cours d'écriture, son état revient sans second envoi.
#[utoipa::path(post, path = "/v1/sessions/{id}/recap", params(("id" = String, Path)), request_body = AskRecap, responses((status = 200, body = Recap)), security(("token" = [])))]
pub async fn ask(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<AskRecap>,
) -> ApiResult<axum::Json<Recap>> {
    // L'envoi va jusqu'au bout, même si l'app abandonne sa demande.
    let asking = tokio::spawn(async move { app.recaps.ask(&app, &id, request.source).await });
    let recap = asking.await.map_err(|error| ApiError::internal("the recap failed", error))??;
    Ok(axum::Json(recap))
}

/// Oublie la reprise, et retire sa demande de la file si elle n'est pas partie.
#[utoipa::path(delete, path = "/v1/sessions/{id}/recap", params(("id" = String, Path)), responses((status = 204)), security(("token" = [])))]
pub async fn forget(State(app): Shared, Path(id): Path<String>) -> ApiResult<StatusCode> {
    app.sessions.get(&id)?;
    app.recaps.forget(&app, &id);
    Ok(StatusCode::NO_CONTENT)
}
