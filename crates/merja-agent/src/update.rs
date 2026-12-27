//! Mise à jour de l'agent, avec retour automatique à la version précédente.
//!
//! La bascule est faite par l'ancien binaire, dans un processus à part : une nouvelle version qui
//! plante au démarrage ne peut pas empêcher ce retour.

use std::path::{Path, PathBuf};
use std::time::Duration;

use http_body_util::{BodyExt, Empty};
use hyper::Method;
use hyper_util::rt::TokioIo;
use merja_protocol::system::{AgentBuild, AgentVersions, ServiceMode, UpdatePhase, UpdateStatus};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;

use crate::error::{ApiError, ApiResult};
use crate::legacy;
use crate::paths::Paths;
use crate::release::Releases;
use crate::run;
use crate::service::Service;
use crate::util::{
    create_private_dir, now_ms, read_json, sha256_hex, write_executable, write_json,
};

/// Temps laissé à la nouvelle version pour répondre correctement.
const HEALTH_LIMIT: Duration = Duration::from_secs(30);
/// Au-delà, une version encore muette est abandonnée sans attendre davantage.
const FIRST_ANSWER_LIMIT: Duration = Duration::from_secs(15);
/// Réponses correctes consécutives demandées : une version qui répond puis tombe est refusée.
const STEADY: u32 = 5;
const BINARY: &str = "merja-agent";

/// État interne exposé sur la socket d'administration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminState {
    pub pid: u32,
    pub build_id: String,
    pub sessions: Vec<String>,
    pub tmux: bool,
    pub listening: Vec<String>,
}

/// Ce que l'agent sait de ses versions, écrit à chaque changement réussi.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct History {
    /// Version active au moment de l'écriture. Si le lien dit autre chose, le reste ne vaut plus.
    current: String,
    previous: Option<String>,
    installed_at_ms: Option<i64>,
}

/// Réponse de `merja-agent self-check`.
#[derive(Debug, Serialize, Deserialize)]
pub struct SelfCheck {
    pub version: String,
    pub api: String,
}

#[derive(Debug)]
pub struct Updates {
    status_path: PathBuf,
    /// Un seul envoi traité à la fois.
    receiving: tokio::sync::Mutex<()>,
}

impl Updates {
    #[must_use]
    pub fn new(paths: &Paths) -> Self {
        Self { status_path: paths.state().join("update.json"), receiving: Default::default() }
    }

    #[must_use]
    pub fn status(&self) -> UpdateStatus {
        read_json(&self.status_path).ok().flatten().unwrap_or(UpdateStatus {
            phase: UpdatePhase::Idle,
            from: None,
            to: None,
            reason: None,
            updated_at_ms: None,
        })
    }

    /// Vérifie et range un nouveau binaire, puis confie la bascule à un superviseur.
    pub async fn receive(
        &self,
        paths: &Paths,
        service: &Service,
        binary: &[u8],
        sha256: &str,
    ) -> ApiResult<UpdateStatus> {
        let _receiving = self.begin()?;
        let digest = sha256_hex(binary);
        if !digest.eq_ignore_ascii_case(sha256) {
            return Err(ApiError::invalid("checksum_mismatch", "the binary is damaged"));
        }
        self.install(paths, service, binary, &digest).await
    }

    /// Va chercher la version publiée, et l'installe comme un binaire envoyé.
    pub async fn install_release(
        &self,
        paths: &Paths,
        service: &Service,
        releases: &Releases,
        version: &str,
    ) -> ApiResult<UpdateStatus> {
        let _receiving = self.begin()?;
        let binary = releases.fetch(paths, version).await?;
        self.install(paths, service, &binary, &sha256_hex(&binary)).await
    }

    async fn install(
        &self,
        paths: &Paths,
        service: &Service,
        binary: &[u8],
        digest: &str,
    ) -> ApiResult<UpdateStatus> {
        let current = active(paths).ok_or_else(|| {
            ApiError::conflict("not_installed", "the running agent was not installed by Merja")
        })?;
        if label(&current) == digest[..12] {
            return Err(ApiError::conflict("already_installed", "this build is already running"));
        }
        let failed = |error| ApiError::internal("the binary could not be stored", error);
        let folder = store(paths, binary, digest).map_err(failed)?;
        let check = self_check(&folder.join(BINARY)).await;
        let check = check.map_err(|reason| {
            let _ = std::fs::remove_dir_all(&folder);
            ApiError::invalid("binary_rejected", reason)
        })?;
        self.launch(service, &current, &folder, &check.version).await
    }

    /// Revient à la version précédente, par la même bascule surveillée qu'une mise à jour.
    pub async fn roll_back(&self, paths: &Paths, service: &Service) -> ApiResult<UpdateStatus> {
        let _receiving = self.begin()?;
        let current = active(paths).ok_or_else(|| {
            ApiError::conflict("not_installed", "the running agent was not installed by Merja")
        })?;
        let (folder, build) = previous(paths).await.ok_or_else(|| {
            ApiError::conflict("no_previous_version", "there is no usable previous version")
        })?;
        self.launch(service, &current, &folder, &build.version).await
    }

    fn begin(&self) -> ApiResult<tokio::sync::MutexGuard<'_, ()>> {
        let running = || ApiError::conflict("update_running", "an update is already running");
        let guard = self.receiving.try_lock().map_err(|_| running())?;
        if self.status().phase == UpdatePhase::Restarting && !self.stale() {
            return Err(running());
        }
        Ok(guard)
    }

    /// Confie la bascule vers `folder` à un superviseur lancé par la version active.
    async fn launch(
        &self,
        service: &Service,
        current: &Path,
        folder: &Path,
        version: &str,
    ) -> ApiResult<UpdateStatus> {
        let status = UpdateStatus {
            phase: UpdatePhase::Restarting,
            from: Some(label(current)),
            to: Some(format!("{version} ({})", label(folder))),
            reason: None,
            updated_at_ms: Some(now_ms()),
        };
        self.write(&status);
        let target = folder.to_string_lossy();
        let supervisor = current.join(BINARY);
        let mut args = vec!["supervise-update", &*target];
        if service.mode == ServiceMode::Detached {
            args.push("--detached");
        }
        if let Err(reason) = service.spawn_apart(&supervisor, &args).await {
            self.write(&UpdateStatus {
                phase: UpdatePhase::Failed,
                reason: Some(reason.clone()),
                ..status
            });
            return Err(ApiError::internal("the update could not start", reason));
        }
        Ok(status)
    }

    /// Un superviseur interrompu, par un redémarrage du VPS par exemple, ne doit pas tout bloquer.
    fn stale(&self) -> bool {
        self.status().updated_at_ms.is_none_or(|at| now_ms() - at > 180_000)
    }

    fn write(&self, status: &UpdateStatus) {
        if let Err(error) = write_json(&self.status_path, status) {
            tracing::error!(%error, "update status not saved");
        }
    }
}

fn label(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Range un binaire dans son dossier de version, nommé d'après son empreinte.
pub fn store(paths: &Paths, binary: &[u8], digest: &str) -> std::io::Result<PathBuf> {
    let folder = paths.versions().join(&digest[..12]);
    create_private_dir(&folder)?;
    write_executable(&folder.join(BINARY), binary)?;
    if let Some(former) = legacy::former(paths) {
        legacy::alias(&folder, &former)?;
    }
    Ok(folder)
}

/// Essai à blanc : le binaire démarre-t-il ici, et parle-t-il la même API ?
pub async fn self_check(binary: &Path) -> Result<SelfCheck, String> {
    let mut command = run::command(binary);
    let output = run::capture(command.arg("self-check"), Duration::from_secs(10))
        .await
        .map_err(|error| error.to_string())?;
    let check: SelfCheck = serde_json::from_slice(&output.stdout)
        .map_err(|_| "the binary did not pass its self-check".to_owned())?;
    if !output.success || check.api != merja_protocol::API_VERSION {
        return Err("the binary speaks another API version".to_owned());
    }
    Ok(check)
}

fn history_path(paths: &Paths) -> PathBuf {
    paths.state().join("versions.json")
}

fn history(paths: &Paths) -> Option<History> {
    let known: History = read_json(&history_path(paths)).ok().flatten()?;
    (active(paths).is_some_and(|folder| label(&folder) == known.current)).then_some(known)
}

/// Note le passage à `current`. `before` : la version quittée, si ce n'est pas la même.
pub fn record(paths: &Paths, current: &str, before: Option<&str>) {
    let known: History = read_json(&history_path(paths)).ok().flatten().unwrap_or_default();
    let before = before.filter(|before| *before != current);
    // La même version réinstallée ne change rien à ce qui est noté.
    if known.current == current && before.is_none() {
        return;
    }
    let next = History {
        current: current.to_owned(),
        previous: before.map(str::to_owned),
        installed_at_ms: Some(now_ms()),
    };
    if let Err(error) = write_json(&history_path(paths), &next) {
        tracing::error!(%error, "version history not saved");
    }
}

/// Dossier de la version précédente. Sans note fiable, après une mise à jour faite par un agent
/// d'avant ces notes, c'est la seule autre version gardée ; à plusieurs, on ne devine pas.
fn previous_folder(paths: &Paths) -> Option<PathBuf> {
    let current = label(&active(paths)?);
    let folder = match history(paths) {
        Some(known) => paths.versions().join(known.previous?),
        None => {
            let mut others = std::fs::read_dir(paths.versions())
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|folder| label(folder) != current);
            others.next().filter(|_| others.next().is_none())?
        }
    };
    (label(&folder) != current).then_some(folder)
}

/// Version précédente, seulement si son binaire est intact et démarre ici.
async fn previous(paths: &Paths) -> Option<(PathBuf, AgentBuild)> {
    let folder = previous_folder(paths)?;
    let binary = folder.join(BINARY);
    let read = binary.clone();
    let data = tokio::task::spawn_blocking(move || std::fs::read(read)).await.ok()?.ok()?;
    // Le dossier porte l'empreinte de ce qui y a été rangé.
    if sha256_hex(&data)[..12] != label(&folder) {
        return None;
    }
    let version = self_check(&binary).await.ok()?.version;
    let build_id = label(&folder);
    Some((folder, AgentBuild { version, build_id }))
}

/// Version en service et version à laquelle on peut revenir.
pub async fn versions(paths: &Paths, version: &str, build_id: &str) -> AgentVersions {
    let installed = history(paths).filter(|known| known.current == build_id);
    AgentVersions {
        current: AgentBuild { version: version.to_owned(), build_id: build_id.to_owned() },
        installed_at_ms: installed.and_then(|known| known.installed_at_ms),
        previous: previous(paths).await.map(|(_, build)| build),
    }
}

/// Dossier de la version active, d'après le lien.
#[must_use]
pub fn active(paths: &Paths) -> Option<PathBuf> {
    let binary = std::fs::canonicalize(paths.binary()).ok()?;
    let folder = binary.parent()?.to_path_buf();
    let versions = std::fs::canonicalize(paths.versions()).ok()?;
    folder.starts_with(versions).then_some(folder)
}

/// Fait pointer le lien vers une version, en une seule opération.
pub fn activate(paths: &Paths, folder: &Path) -> std::io::Result<()> {
    let link = paths.binary();
    let parent = link.parent().ok_or_else(|| std::io::Error::other("no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let temporary = parent.join(".merja-agent.new");
    let _ = std::fs::remove_file(&temporary);
    std::os::unix::fs::symlink(folder.join(BINARY), &temporary)?;
    std::fs::rename(temporary, link)
}

/// Interroge l'agent par sa socket locale.
pub async fn admin_state(paths: &Paths) -> Option<AdminState> {
    admin(paths, Method::GET, "/admin/state").await
}

/// Demande quelque chose à l'agent en cours, par sa socket locale. `None` : il ne répond pas.
pub async fn admin<T: DeserializeOwned>(paths: &Paths, method: Method, path: &str) -> Option<T> {
    let request = async {
        let stream = UnixStream::connect(paths.admin_socket()).await.ok()?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.ok()?;
        tokio::spawn(connection);
        let request = hyper::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "merja")
            .body(Empty::<bytes::Bytes>::new())
            .ok()?;
        let body = sender.send_request(request).await.ok()?.into_body();
        serde_json::from_slice(&body.collect().await.ok()?.to_bytes()).ok()
    };
    tokio::time::timeout(Duration::from_secs(3), request).await.ok()?
}

/// Attend que la version `folder` réponde durablement, avec tous les terminaux de `before`.
async fn healthy(paths: &Paths, folder: &Path, before: &AdminState) -> Result<(), String> {
    let start = tokio::time::Instant::now();
    let expected = label(folder);
    let mut steady = 0;
    let mut problem = "the new version never answered".to_owned();
    let mut pid = None;
    while start.elapsed() < if pid.is_some() { HEALTH_LIMIT } else { FIRST_ANSWER_LIMIT } {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let Some(state) = admin_state(paths).await else {
            steady = 0;
            continue;
        };
        let missing = before.sessions.iter().filter(|id| !state.sessions.contains(id)).count();
        if state.build_id != expected {
            problem = "another version answered".to_owned();
        } else if before.tmux && !state.tmux {
            problem = "the new version cannot reach the terminals".to_owned();
        } else if missing > 0 {
            problem = format!("{missing} terminal(s) are missing");
        } else if state.listening.is_empty() {
            problem = "the new version does not listen".to_owned();
        } else if pid == Some(state.pid) {
            steady += 1;
            if steady >= STEADY {
                return Ok(());
            }
            continue;
        } else {
            problem = "the new version keeps restarting".to_owned();
        }
        pid = Some(state.pid);
        steady = 0;
    }
    Err(problem)
}

/// Corps du superviseur, exécuté par l'ancienne version.
pub async fn supervise(paths: &Paths, service: &Service, target: &Path) -> UpdatePhase {
    let updates = Updates::new(paths);
    let mut status = updates.status();
    let finish = |mut status: UpdateStatus, phase, reason| {
        status.phase = phase;
        status.reason = reason;
        status.updated_at_ms = Some(now_ms());
        updates.write(&status);
        phase
    };
    let (Some(previous), Some(before)) = (active(paths), admin_state(paths).await) else {
        return finish(status, UpdatePhase::Failed, Some("the agent is not running".to_owned()));
    };
    status.from = Some(label(&previous));
    // Lue avant la bascule, qui la rend illisible : à garder si la nouvelle version échoue.
    let older = previous_folder(paths).filter(|folder| folder != target);
    let switched = switch(paths, service, target, Some(before.pid)).await;
    let result = match switched {
        Ok(()) => healthy(paths, target, &before).await,
        Err(reason) => Err(reason),
    };
    let Err(reason) = result else {
        record(paths, &label(target), Some(&label(&previous)));
        prune(paths, &[target, &previous]);
        return finish(status, UpdatePhase::Succeeded, None);
    };
    tracing::error!(reason, "update failed, going back");
    let failing = admin_state(paths).await.map(|state| state.pid);
    let restored = match switch(paths, service, &previous, failing).await {
        Ok(()) => healthy(paths, &previous, &before).await,
        Err(error) => Err(error),
    };
    match restored {
        Ok(()) => {
            match &older {
                Some(older) => prune(paths, &[&previous, older]),
                None => prune(paths, &[&previous]),
            }
            finish(status, UpdatePhase::RolledBack, Some(reason))
        }
        Err(error) => {
            let reason = format!("{reason}; going back also failed: {error}");
            finish(status, UpdatePhase::Failed, Some(reason))
        }
    }
}

async fn switch(
    paths: &Paths,
    service: &Service,
    folder: &Path,
    running: Option<u32>,
) -> Result<(), String> {
    activate(paths, folder).map_err(|error| error.to_string())?;
    service.restart_agent(running).await
}

/// Ne garde que les versions indiquées.
fn prune(paths: &Paths, kept: &[&Path]) {
    for entry in std::fs::read_dir(paths.versions()).into_iter().flatten().flatten() {
        if !kept.iter().any(|kept| kept.file_name() == Some(&entry.file_name())) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_stored_activated_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().canonicalize().unwrap());
        assert_eq!(active(&paths), None);
        let folders: Vec<PathBuf> = [&b"un"[..], b"deux", b"trois"]
            .iter()
            .map(|content| store(&paths, content, &sha256_hex(content)).unwrap())
            .collect();
        activate(&paths, &folders[0]).unwrap();
        assert_eq!(active(&paths).as_ref(), Some(&folders[0]));
        activate(&paths, &folders[1]).unwrap();
        assert_eq!(active(&paths).as_ref(), Some(&folders[1]));
        assert_eq!(std::fs::read(paths.binary()).unwrap(), b"deux");
        prune(&paths, &[&folders[0], &folders[1]]);
        assert!(folders[0].exists() && folders[1].exists() && !folders[2].exists());
    }

    #[tokio::test]
    async fn a_program_that_is_not_an_agent_is_rejected() {
        assert!(self_check(Path::new("/bin/true")).await.is_err());
        assert!(self_check(Path::new("/bin/false")).await.is_err());
        assert!(self_check(Path::new("/absent")).await.is_err());
    }
}
