//! Ce que Git sait de chaque worktree d'un dépôt, créé par Merja ou non.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use futures_util::stream::{self, StreamExt};
use merja_protocol::projects::Worktree;

use super::copies::is_ours;
use super::exec::Repo;
use super::{open, parse};
use crate::error::ApiResult;
use crate::legacy::Former;
use crate::util::to_ms;

/// Worktrees lus en même temps.
const PARALLEL: usize = 4;
/// Fichiers modifiés dont la date est regardée.
const MAX_DATED: usize = 200;

#[derive(Debug, Clone)]
pub struct Tree {
    pub worktree: Worktree,
    /// Chemin réel.
    pub folder: PathBuf,
    pub ours: bool,
    pub locked: bool,
    pub missing: bool,
    pub changes: Option<u32>,
    pub last_activity_ms: Option<i64>,
}

pub async fn list(project: &Path, former: Option<&Former>) -> ApiResult<Vec<Tree>> {
    let repo = open(project).await?;
    let output = repo.read(&["worktree", "list", "--porcelain", "-z"]).await?;
    let locked = parse::locked(&output);
    let trees = parse::worktrees(&output).into_iter().map(|worktree| {
        let (repo, locked) = (&repo, locked.contains(&worktree.path));
        read(repo, worktree, locked, former)
    });
    Ok(stream::iter(trees).buffered(PARALLEL).collect().await)
}

/// Vrai si `folder`, chemin réel, est l'un des dossiers de travail du projet.
pub async fn knows(project: &Path, folder: &Path) -> ApiResult<bool> {
    let trees = open(project).await?.worktrees().await;
    let same = |tree: &Worktree| {
        let path = Path::new(&tree.path);
        path.canonicalize().unwrap_or_else(|_| path.to_path_buf()) == folder
    };
    Ok(trees.iter().any(same))
}

async fn read(main: &Repo, worktree: Worktree, locked: bool, former: Option<&Former>) -> Tree {
    let path = PathBuf::from(&worktree.path);
    let missing = !path.is_dir();
    let folder = path.canonicalize().unwrap_or(path);
    let ours = match &worktree.branch {
        Some(branch) => is_ours(main, branch, former).await,
        None => false,
    };
    let mut tree =
        Tree { worktree, folder, ours, locked, missing, changes: None, last_activity_ms: None };
    if let Some(head) = &tree.worktree.head {
        tree.last_activity_ms = committed_at(main, head).await;
    }
    if !missing {
        worked_on(&mut tree).await;
    }
    tree
}

async fn committed_at(repo: &Repo, head: &str) -> Option<i64> {
    let args = ["log", "-1", "--no-show-signature", "--format=%ct", head, "--"];
    let seconds = repo.read(&args).await.ok()?;
    String::from_utf8_lossy(&seconds).trim().parse::<i64>().ok()?.checked_mul(1000)
}

/// Fichiers à enregistrer, et dernière trace de travail dans le dossier.
async fn worked_on(tree: &mut Tree) {
    let Ok(repo) = Repo::open(&tree.folder).await else { return };
    let mut dated = Vec::new();
    if let Some(status) = repo.status().await {
        // Un fichier indexé puis modifié y figure deux fois.
        let mut paths: Vec<&str> = status.files.iter().map(|file| file.path.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        tree.changes = u32::try_from(paths.len()).ok();
        dated.extend(paths.iter().take(MAX_DATED).map(|path| tree.folder.join(path)));
    }
    if let Ok(git) = repo.read(&["rev-parse", "--absolute-git-dir"]).await {
        let git = PathBuf::from(String::from_utf8_lossy(&git).trim_end());
        dated.extend([git.join("index"), git.join("logs/HEAD")]);
    }
    let changed = dated.iter().filter_map(|path| {
        let time = std::fs::symlink_metadata(path).ok()?.modified().ok()?;
        (time > UNIX_EPOCH).then(|| to_ms(time))
    });
    tree.last_activity_ms = changed.chain(tree.last_activity_ms).max();
}
