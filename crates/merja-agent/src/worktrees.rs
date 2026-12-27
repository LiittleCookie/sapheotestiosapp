//! Les dossiers de travail d'un projet, avec ce qui s'y passe : sessions, programmes, pull request.

use std::path::{Path, PathBuf};

use merja_protocol::projects::{WorkingProcess, WorktreeDetail, WorktreeLabel, Worktrees};
use merja_protocol::system::Topic;

use crate::app::App;
use crate::error::{ApiError, ApiResult};
use crate::git::trees;
use crate::legacy;
use crate::process;

const MAX_PROCESSES: usize = 50;

/// Rang du worktree le plus profond qui contient `path`.
fn holder(folders: &[PathBuf], path: &Path) -> Option<usize> {
    let holding = folders.iter().enumerate().filter(|(_, folder)| path.starts_with(folder));
    holding.max_by_key(|(_, folder)| folder.components().count()).map(|(rank, _)| rank)
}

pub async fn list(app: &App, project: &Path) -> ApiResult<Worktrees> {
    // Avant de lancer quoi que ce soit dans ces dossiers.
    let working = process::working();
    let found = trees::list(project, legacy::former(&app.paths).as_ref()).await?;
    let branches: Vec<String> =
        found.iter().filter_map(|tree| tree.worktree.branch.clone()).collect();
    let pulls = app.pulls.of_branches(&app.paths.home, project, &branches).await;

    let folders: Vec<PathBuf> = found.iter().map(|tree| tree.folder.clone()).collect();
    let mut labels = app.labels.worktrees();
    let mut worktrees: Vec<WorktreeDetail> = found
        .into_iter()
        .map(|tree| {
            let label = labels.remove(&tree.folder).unwrap_or_default();
            let branch = tree.worktree.branch.as_ref();
            let pull = branch.and_then(|branch| pulls.as_ref()?.get(branch).cloned());
            WorktreeDetail {
                worktree: tree.worktree,
                ours: tree.ours,
                locked: tree.locked,
                missing: tree.missing,
                name: label.name,
                note: label.note,
                pull,
                changes: tree.changes,
                last_activity_ms: tree.last_activity_ms,
                sessions: Vec::new(),
                processes: Vec::new(),
            }
        })
        .collect();

    for session in app.sessions.list() {
        let cwd = Path::new(&session.cwd);
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let Some(rank) = holder(&folders, &cwd) else { continue };
        let tree = &mut worktrees[rank];
        tree.last_activity_ms = tree.last_activity_ms.max(session.last_activity_ms);
        tree.sessions.push(session.id);
    }
    for process in working {
        let Some(rank) = holder(&folders, &process.folder) else { continue };
        let processes = &mut worktrees[rank].processes;
        processes.push(WorkingProcess { pid: process.pid, name: process.name });
    }
    for tree in &mut worktrees {
        tree.processes.sort_unstable_by_key(|process| process.pid);
        tree.processes.truncate(MAX_PROCESSES);
    }
    Ok(Worktrees { worktrees, pulls_known: pulls.is_some() })
}

pub async fn label(
    app: &App,
    project: &Path,
    worktree: &Path,
    label: WorktreeLabel,
) -> ApiResult<()> {
    let folder = worktree.canonicalize().unwrap_or_else(|_| worktree.to_path_buf());
    if !trees::knows(project, &folder).await? {
        return Err(ApiError::not_found("copy_not_found", "this is not a copy of the project"));
    }
    app.labels.set_worktree(&folder, label)?;
    app.events.changed(Topic::Projects, None);
    Ok(())
}
