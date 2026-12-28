use axum::extract::{Path, State};
use merja_protocol::proofs::Proofs;
use merja_protocol::queue::Queue;

use super::Shared;
use crate::error::{ApiError, ApiResult};
use crate::proofs;

/// Ce qui a vraiment tourné depuis la dernière modification. Capacité `sessions.proofs`.
#[utoipa::path(get, path = "/v1/sessions/{id}/proofs", params(("id" = String, Path)), responses((status = 200, body = Proofs)), security(("token" = [])))]
pub async fn read(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Proofs>> {
    Ok(axum::Json(proofs::read(&app, &id).await?))
}

/// Demande à l'outil, par la file, de lancer ce qui n'est pas prouvé. Merja n'exécute rien.
#[utoipa::path(post, path = "/v1/sessions/{id}/proofs/run", params(("id" = String, Path)), responses((status = 200, body = Queue)), security(("token" = [])))]
pub async fn run(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Queue>> {
    // La mise en file va jusqu'au bout, même si l'app abandonne sa demande.
    let asking = tokio::spawn(async move { proofs::ask(&app, &id).await });
    let queue = asking.await.map_err(|error| ApiError::internal("the request failed", error))??;
    Ok(axum::Json(queue))
}
