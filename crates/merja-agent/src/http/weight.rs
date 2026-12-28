use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use merja_protocol::weight::{SetCuts, Weight};
use serde::Deserialize;

use super::{Json, Shared};
use crate::error::ApiResult;
use crate::weight;

/// L'outil dont on veut le poids, et son compte.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct WeightOf {
    /// `claude`, `codex`, ou un outil du catalogue.
    pub tool: String,
    /// Par défaut, le compte d'origine de l'outil.
    pub account_id: Option<String>,
}

/// Dernière mesure de ce que pèse une session au départ. Capacité `projects.weight`.
#[utoipa::path(get, path = "/v1/projects/{id}/weight", params(("id" = String, Path), WeightOf), responses((status = 200, body = Weight)), security(("token" = [])))]
pub async fn read(
    State(app): Shared,
    Path(id): Path<String>,
    Query(of): Query<WeightOf>,
) -> ApiResult<axum::Json<Weight>> {
    weight::get(&app, &id, &of.tool, of.account_id.as_deref()).await.map(axum::Json)
}

/// Mesure de nouveau, sans appel à un modèle. Un événement `projects` en annonce la fin.
#[utoipa::path(post, path = "/v1/projects/{id}/weight", params(("id" = String, Path), WeightOf), responses((status = 202, body = Weight)), security(("token" = [])))]
pub async fn measure(
    State(app): Shared,
    Path(id): Path<String>,
    Query(of): Query<WeightOf>,
) -> ApiResult<(StatusCode, axum::Json<Weight>)> {
    let weight = weight::measure(&app, &id, &of.tool, of.account_id.as_deref()).await?;
    Ok((StatusCode::ACCEPTED, axum::Json(weight)))
}

/// Coupe des serveurs MCP et des skills pour ce projet, ou les rétablit. Aucun réglage de l'outil
/// n'est réécrit.
#[utoipa::path(put, path = "/v1/projects/{id}/cuts", params(("id" = String, Path)), request_body = SetCuts, responses((status = 200, body = Weight)), security(("token" = [])))]
pub async fn cut(
    State(app): Shared,
    Path(id): Path<String>,
    Json(wanted): Json<SetCuts>,
) -> ApiResult<axum::Json<Weight>> {
    weight::cut(&app, &id, wanted).await.map(axum::Json)
}
