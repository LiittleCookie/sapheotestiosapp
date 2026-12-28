use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use merja_protocol::launch::{LaunchOptions, LaunchRequest, SessionEffort, SetEffort};
use merja_protocol::sessions::{
    CreateSession, RenameSession, ScreenText, Session, SetSize, SwitchAccount, TerminalInput,
    TrustFolders,
};
use serde::Deserialize;

use super::{Json, Shared};
use crate::effort;
use crate::error::{ApiError, ApiResult};
use crate::team::{self, TeamCall};
use crate::upkeep;
use crate::waits::{self, WaitCall};

/// Terminaux connus, y compris ceux que le redémarrage du VPS a interrompus.
#[utoipa::path(get, path = "/v1/sessions", responses((status = 200, body = Vec<Session>)), security(("token" = [])))]
pub async fn list(State(app): Shared) -> axum::Json<Vec<Session>> {
    axum::Json(app.sessions.list())
}

/// Ouvre un terminal, dans une copie du projet si la demande en contient une.
#[utoipa::path(post, path = "/v1/sessions", request_body = CreateSession, responses((status = 201, body = Session)), security(("token" = [])))]
pub async fn create(
    State(app): Shared,
    Json(request): Json<CreateSession>,
) -> ApiResult<(StatusCode, axum::Json<Session>)> {
    // Une copie prend du temps : un téléphone qui raccroche ne doit pas la laisser à moitié faite.
    let opening = tokio::spawn(async move { app.open_session(request, None).await });
    let opened = opening.await.map_err(|error| ApiError::internal("the session failed", error))?;
    Ok((StatusCode::CREATED, axum::Json(opened?.0)))
}

#[utoipa::path(get, path = "/v1/sessions/{id}", params(("id" = String, Path)), responses((status = 200, body = Session)), security(("token" = [])))]
pub async fn get(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Session>> {
    app.sessions.get(&id).map(axum::Json)
}

/// Renomme un terminal.
#[utoipa::path(patch, path = "/v1/sessions/{id}", params(("id" = String, Path)), request_body = RenameSession, responses((status = 200, body = Session)), security(("token" = [])))]
pub async fn rename(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<RenameSession>,
) -> ApiResult<axum::Json<Session>> {
    app.sessions.rename(&id, request.name.as_deref()).map(axum::Json)
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ScreenQuery {
    /// Garder les couleurs et les styles.
    #[serde(default)]
    colors: bool,
    /// Lignes passées à placer avant l'écran, 10 000 au plus.
    #[serde(default)]
    history: u32,
}

/// Écran du terminal, en texte. Capacité `sessions.screen`.
#[utoipa::path(get, path = "/v1/sessions/{id}/screen", params(("id" = String, Path), ScreenQuery), responses((status = 200, body = ScreenText)), security(("token" = [])))]
pub async fn screen(
    State(app): Shared,
    Path(id): Path<String>,
    Query(query): Query<ScreenQuery>,
) -> ApiResult<axum::Json<ScreenText>> {
    app.sessions.screen(&id, query.colors, query.history).await.map(axum::Json)
}

/// Saisit du texte et des touches dans le terminal, dans l'ordre. Capacité `sessions.input`.
#[utoipa::path(post, path = "/v1/sessions/{id}/input", params(("id" = String, Path)), request_body = TerminalInput, responses((status = 204)), security(("token" = [])))]
pub async fn input(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<TerminalInput>,
) -> ApiResult<StatusCode> {
    // Une saisie commencée se termine, même si le client raccroche : à moitié faite, elle serait pire.
    let typing = tokio::spawn(async move { app.chats.type_in(&id, &request.steps).await });
    typing.await.map_err(|error| ApiError::internal("the input failed", error))??;
    Ok(StatusCode::NO_CONTENT)
}

/// Fixe la taille sous laquelle aucun client ne peut réduire le terminal. Capacité `sessions.size`.
#[utoipa::path(put, path = "/v1/sessions/{id}/size", params(("id" = String, Path)), request_body = SetSize, responses((status = 200, body = Session)), security(("token" = [])))]
pub async fn set_size(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<SetSize>,
) -> ApiResult<axum::Json<Session>> {
    app.sessions.set_size(&id, request).await.map(axum::Json)
}

/// Ferme un terminal et les programmes qui y tournent.
#[utoipa::path(delete, path = "/v1/sessions/{id}", params(("id" = String, Path)), responses((status = 204)), security(("token" = [])))]
pub async fn close(State(app): Shared, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let awaited = team::farewell(&app, &id);
    app.sessions.close(&id).await?;
    app.queue.forget(&id);
    app.waits.forget(&app, &id);
    app.recaps.forget(&app, &id);
    app.topics.forget(&app.sessions, &id);
    app.chats.points().forget(&id).await;
    if let Some(member) = awaited {
        team::closed(&app, &member);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Rouvre un terminal interrompu, en reprenant la conversation quand c'est possible.
#[utoipa::path(post, path = "/v1/sessions/{id}/reopen", params(("id" = String, Path)), responses((status = 200, body = Session)), security(("token" = [])))]
pub async fn reopen(State(app): Shared, Path(id): Path<String>) -> ApiResult<axum::Json<Session>> {
    let session = app.sessions.get(&id)?;
    upkeep::ready(&app, session.kind, session.assistant.as_deref())?;
    app.reopen(&id).await.map(axum::Json)
}

/// Ferme l'outil, puis rouvre la même conversation avec un autre compte.
///
/// Le journal de la conversation est recopié dans le dossier de ce compte ; l'original reste en place.
#[utoipa::path(post, path = "/v1/sessions/{id}/account", params(("id" = String, Path)), request_body = SwitchAccount, responses((status = 200, body = Session)), security(("token" = [])))]
pub async fn switch_account(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<SwitchAccount>,
) -> ApiResult<axum::Json<Session>> {
    let session = app.sessions.get(&id)?;
    upkeep::ready(&app, session.kind, session.assistant.as_deref())?;
    app.switch_account(&id, &request.account_id).await.map(axum::Json)
}

/// Modèles et effort proposés pour une session à ouvrir. Capacité `sessions.advice`.
#[utoipa::path(post, path = "/v1/launch-options", request_body = LaunchRequest, responses((status = 200, body = LaunchOptions)), security(("token" = [])))]
pub async fn launch_options(
    State(app): Shared,
    Json(request): Json<LaunchRequest>,
) -> ApiResult<axum::Json<LaunchOptions>> {
    // Une lecture commencée se termine et se garde, même si la frappe abandonne la demande.
    let reading = tokio::spawn(async move { effort::launch_options(&app, request).await });
    let read = reading.await.map_err(|error| ApiError::internal("the tool was not read", error))?;
    read.map(axum::Json)
}

/// Effort d'une session en marche et niveaux possibles. Capacité `sessions.effort`.
#[utoipa::path(get, path = "/v1/sessions/{id}/effort", params(("id" = String, Path)), responses((status = 200, body = SessionEffort)), security(("token" = [])))]
pub async fn effort(
    State(app): Shared,
    Path(id): Path<String>,
) -> ApiResult<axum::Json<SessionEffort>> {
    effort::session_effort(&app, &id).await.map(axum::Json)
}

/// Change l'effort d'une session en marche. Capacité `sessions.effort`.
#[utoipa::path(post, path = "/v1/sessions/{id}/effort", params(("id" = String, Path)), request_body = SetEffort, responses((status = 204)), security(("token" = [])))]
pub async fn set_effort(
    State(app): Shared,
    Path(id): Path<String>,
    Json(request): Json<SetEffort>,
) -> ApiResult<StatusCode> {
    // Une saisie commencée se termine, même si le client raccroche.
    let typing = tokio::spawn(async move { effort::set_session_effort(&app, &id, request).await });
    typing.await.map_err(|error| ApiError::internal("the effort was not changed", error))??;
    Ok(StatusCode::NO_CONTENT)
}

/// Message d'une session qui dirige une équipe, transmis par `merja-agent team`. Socket locale
/// seulement.
pub async fn team(
    State(app): Shared,
    axum::Json(call): axum::Json<TeamCall>,
) -> axum::Json<serde_json::Value> {
    axum::Json(team::answer(app, call).await)
}

/// Ce que demande la commande `merja`. Socket locale seulement.
pub async fn command(
    State(app): Shared,
    axum::Json(call): axum::Json<WaitCall>,
) -> axum::Json<waits::Reply> {
    axum::Json(waits::order(&app, &call.session, call.order).await)
}

/// Approbation automatique des dossiers.
#[utoipa::path(get, path = "/v1/folders/trust", responses((status = 200, body = TrustFolders)), security(("token" = [])))]
pub async fn trust(State(app): Shared) -> axum::Json<TrustFolders> {
    axum::Json(TrustFolders { enabled: app.config.get().trust_folders })
}

/// Active ou coupe l'approbation automatique des dossiers.
#[utoipa::path(put, path = "/v1/folders/trust", request_body = TrustFolders, responses((status = 200, body = TrustFolders)), security(("token" = [])))]
pub async fn set_trust(
    State(app): Shared,
    Json(request): Json<TrustFolders>,
) -> ApiResult<axum::Json<TrustFolders>> {
    app.config
        .update(|settings| settings.trust_folders = request.enabled)
        .map_err(|error| ApiError::internal("cannot save the settings", error))?;
    Ok(axum::Json(request))
}
