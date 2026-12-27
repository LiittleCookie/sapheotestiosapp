//! Copies de travail : un worktree par agent, chacun sur sa branche, pour que plusieurs agents d'un
//! même projet n'écrivent pas dans les mêmes fichiers.
//!
//! Rien ne se perd ici : une copie qui contient du travail non enregistré n'est jamais retirée, et sa
//! branche ne disparaît que si Merja l'a créée et que ses commits sont déjà ailleurs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use merja_protocol::sessions::NewCopy;

use super::exec::{Repo, failure};
use super::{in_main_worktree, open, top};
use crate::error::{ApiError, ApiResult};
use crate::legacy::Former;

/// Sortir tous les fichiers d'un gros dépôt prend du temps.
const LIMIT: Duration = Duration::from_secs(120);
/// `branch.<nom>.merjacopy` : Git l'efface avec la branche.
const MARK: &str = "merjacopy";
const MAX_NAME: usize = 60;

#[derive(Debug)]
pub struct Copy {
    /// Dépôt d'où elle vient.
    source: PathBuf,
    top: PathBuf,
    /// Où travailler : le même sous-dossier que dans le projet, s'il existe dans la copie.
    pub folder: PathBuf,
    pub branch: String,
    /// La branche n'existait pas.
    pub created: bool,
}

impl Copy {
    /// Racine de la copie.
    #[must_use]
    pub fn top(&self) -> &Path {
        &self.top
    }

    /// Retire une copie dont personne ne s'est encore servi.
    pub async fn undo(self) {
        if let Err(error) = remove(&self.source, &self.top, None).await {
            tracing::warn!(%error, copy = %self.top.display(), "unused copy not removed");
        }
    }
}

/// Dossier qui reçoit les copies de tous les projets.
fn shelf(home: &Path) -> PathBuf {
    home.join("worktrees")
}

/// D'où part une branche neuve, réseau compris : préparé hors du verrou des copies.
#[derive(Debug, Clone)]
pub struct Start {
    /// Commit entier.
    commit: String,
    /// Branches du dépôt distant que sa lecture a montrées et qui empêcheraient la création.
    taken: Vec<String>,
}

/// Copie du dépôt qui contient `folder`, à partir de son dernier commit.
pub async fn add(folder: &Path, name: Option<&str>, home: &Path) -> ApiResult<Copy> {
    create(folder, name, None, home).await
}

/// Pour `fresh` ou `base` : lit le dépôt distant et rend le commit de départ. `None` sinon. Un échec
/// du réseau n'est jamais remplacé par une version plus ancienne.
pub async fn prepare(folder: &Path, wanted: &NewCopy, home: &Path) -> ApiResult<Option<Start>> {
    let base = wanted.base.as_deref().map(str::trim).filter(|base| !base.is_empty());
    if !wanted.fresh && base.is_none() {
        return Ok(None);
    }
    let repo = Repo::open(source(folder)?).await?;
    if let Some(base) = base {
        validate(&repo, base).await?;
        if let Some(commit) = resolve(&repo, &format!("refs/heads/{base}")).await {
            return Ok(Some(Start { commit, taken: Vec::new() }));
        }
    }
    let remotes = lines(&repo.read(&["remote"]).await?);
    let main = local_main(&repo).await;
    if remotes.is_empty() {
        let commit = match (base, main) {
            (None, Some(main)) => resolve(&repo, &format!("refs/heads/{main}")).await,
            _ => None,
        };
        let commit = commit.ok_or_else(base_not_found)?;
        return Ok(Some(Start { commit, taken: Vec::new() }));
    }
    // `origin/x` désigne la branche `x` de ce dépôt distant.
    let named = base.and_then(|base| {
        remotes.iter().find_map(|remote| {
            Some((remote, base.strip_prefix(remote.as_str())?.strip_prefix('/')?))
        })
    });
    let (remote, base) = match named {
        Some((remote, branch)) => (remote.clone(), Some(branch)),
        None => (chosen(&repo, &remotes, main.as_deref()).await?, base),
    };
    // Une adresse de remplacement du programme distant, écrite dans le dépôt, ne doit rien lancer.
    let pack = "--upload-pack=git-upload-pack";
    let mut args = vec!["ls-remote", pack, "--symref", &remote, "HEAD"];
    let wished = wanted.name.as_deref().and_then(branch_name);
    let same = format!("refs/heads/{}", wished.as_deref().unwrap_or("merja-*"));
    args.push(&same);
    let asked = base.map(|base| format!("refs/heads/{base}"));
    args.extend(asked.as_deref());
    let listed = lines(&network(&repo, &args, home).await?);
    let heads: Vec<&str> =
        listed.iter().filter_map(|line| line.split_once("\trefs/heads/")).map(|(_, b)| b).collect();
    let branch = match base {
        Some(base) => heads.contains(&base).then(|| base.to_owned()),
        None => listed.iter().find_map(|line| {
            let target = line.strip_prefix("ref: refs/heads/")?.strip_suffix("\tHEAD")?;
            Some(target.to_owned())
        }),
    };
    let branch = branch.ok_or_else(base_not_found)?;
    // Le nom vient du serveur distant.
    validate(&repo, &branch).await?;
    let tracking = format!("refs/remotes/{remote}/{branch}");
    let refspec = format!("+refs/heads/{branch}:{tracking}");
    let fetch = [
        "fetch",
        "-q",
        pack,
        "--no-tags",
        "--no-recurse-submodules",
        "--no-prune",
        // Les correspondances déclarées par le dépôt écriraient d'autres branches.
        "--refmap=",
        &remote,
        &refspec,
    ];
    network(&repo, &fetch, home).await?;
    let commit = resolve(&repo, &tracking).await.ok_or_else(base_not_found)?;
    let taken = heads
        .iter()
        .filter(|head| wished.as_deref() == Some(**head) || head.starts_with("merja-"))
        .map(|head| (*head).to_owned())
        .collect();
    Ok(Some(Start { commit, taken }))
}

/// Crée la copie. `start` vient de [`prepare`] : la branche est alors neuve.
pub async fn create(
    folder: &Path,
    name: Option<&str>,
    start: Option<&Start>,
    home: &Path,
) -> ApiResult<Copy> {
    let source = source(folder)?;
    let repo = Repo::open(source).await?;
    if start.is_none() && repo.head().await.is_none() {
        return Err(ApiError::conflict("no_commit", "this repository has no commit yet"));
    }
    let main = in_main_worktree(source).unwrap_or_else(|| source.to_path_buf());
    let project = main.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let place = |branch: &str| shelf(home).join(format!("{project}-{}", branch.replace('/', "-")));
    let taken = |place: &Path| place.symlink_metadata().is_ok();

    let known = repo.read(&["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"]).await?;
    let known = lines(&known);
    let exists = |branch: &str| known.iter().any(|name| name == branch);
    // Pour une branche neuve, celles des dépôts distants comptent aussi.
    let remote = match start {
        Some(start) => {
            let mut remote = remote_branches(&repo).await?;
            remote.extend(start.taken.iter().cloned());
            remote
        }
        None => Vec::new(),
    };
    let used = |branch: &str| exists(branch) || remote.iter().any(|name| name == branch);
    let wanted = name.map(str::trim).filter(|name| !name.is_empty());
    let invalid = || ApiError::invalid("invalid_copy_name", "this name has no letter or digit");
    let branch = match wanted {
        None => {
            let mut numbered = (1..).map(|number| format!("merja-{number}"));
            numbered.find(|name| !used(name) && !taken(&place(name))).unwrap_or_default()
        }
        Some(name) if start.is_none() && exists(name) && !name.starts_with('-') => name.to_owned(),
        Some(name) => {
            let branch = branch_name(name).ok_or_else(invalid)?;
            if start.is_some() {
                if used(name) || used(&branch) {
                    return Err(ApiError::conflict("branch_exists", "this branch already exists"));
                }
                if taken(&place(&branch)) {
                    return Err(ApiError::conflict("folder_exists", "its folder already exists"));
                }
            }
            branch
        }
    };
    let created = !exists(&branch);
    let elsewhere =
        |tree: &merja_protocol::projects::Worktree| tree.branch.as_ref() == Some(&branch);
    if repo.worktrees().await.iter().any(elsewhere) {
        return Err(ApiError::conflict("branch_in_use", "this branch is open in another folder"));
    }

    let failed = |error| ApiError::internal("the copy could not be created", error);
    std::fs::create_dir_all(shelf(home)).map_err(failed)?;
    let free = place(&branch);
    let numbered = (2..).map(|number| {
        let mut name = free.clone().into_os_string();
        name.push(format!("-{number}"));
        PathBuf::from(name)
    });
    let mut places = std::iter::once(free.clone()).chain(numbered);
    let top = places.find(|place| !taken(place)).unwrap_or(free);
    let target = text(&top)?;
    let mut args = vec!["worktree", "add", "-q"];
    if created {
        let from = start.map_or("HEAD", |start| &start.commit);
        args.extend(["--no-track", "-b", &branch, target, from]);
    } else {
        args.extend([target, &branch]);
    }
    let output = repo.run_within(&args, LIMIT).await.map_err(failure)?;
    if !output.success {
        // La branche demandée neuve ne doit pas rester d'un essai manqué.
        if let Some(start) = start
            && resolve(&repo, &format!("refs/heads/{branch}")).await.as_ref() == Some(&start.commit)
        {
            repo.succeeds(&["branch", "-q", "-D", &branch]).await;
        }
        return Err(refused(&output.stderr));
    }
    if created {
        repo.succeeds(&["config", &mark(&branch, MARK), "true"]).await;
    }
    let top = top.canonicalize().map_err(failed)?;
    let inside = folder.strip_prefix(source).ok().filter(|inside| top.join(inside).is_dir());
    let folder =
        inside.map_or_else(|| top.clone(), |inside| top.join(inside).components().collect());
    Ok(Copy { source: source.to_path_buf(), top, folder, branch, created })
}

fn source(folder: &Path) -> ApiResult<&Path> {
    top(folder).ok_or_else(|| {
        ApiError::conflict("not_a_git_repository", "this folder has no git repository")
    })
}

fn base_not_found() -> ApiError {
    ApiError::not_found("base_not_found", "this starting branch does not exist")
}

/// Un nom venu d'ailleurs ne doit être ni une option ni une expression que Git interprète.
async fn validate(repo: &Repo, branch: &str) -> ApiResult<()> {
    let plain = !branch.starts_with('-') && !branch.contains("@{");
    if plain && repo.succeeds(&["check-ref-format", "--branch", branch]).await {
        Ok(())
    } else {
        Err(ApiError::invalid("invalid_base", "this is not a branch name"))
    }
}

/// Commit que désigne une référence complète.
async fn resolve(repo: &Repo, reference: &str) -> Option<String> {
    let commit = format!("{reference}^{{commit}}");
    let hash = repo.read(&["rev-parse", "-q", "--verify", &commit]).await.ok()?;
    Some(String::from_utf8_lossy(&hash).trim_end().to_owned())
}

/// `main`, `master`, sinon la branche du worktree principal.
async fn local_main(repo: &Repo) -> Option<String> {
    for name in ["main", "master"] {
        if resolve(repo, &format!("refs/heads/{name}")).await.is_some() {
            return Some(name.to_owned());
        }
    }
    repo.worktrees().await.into_iter().find(|tree| tree.main)?.branch
}

/// Celui que suit la branche principale, sinon `origin`, sinon le seul.
async fn chosen(repo: &Repo, remotes: &[String], main: Option<&str>) -> ApiResult<String> {
    if let Some(main) = main {
        let key = format!("branch.{main}.remote");
        if let Ok(followed) = repo.read(&["config", "--get", &key]).await {
            let followed = String::from_utf8_lossy(&followed).trim_end().to_owned();
            if remotes.contains(&followed) && !followed.starts_with('-') {
                return Ok(followed);
            }
        }
    }
    let origin = remotes.iter().find(|remote| *remote == "origin");
    let only = remotes.first().filter(|_| remotes.len() == 1);
    let found = origin.or(only).filter(|remote| !remote.starts_with('-'));
    found.cloned().ok_or_else(|| {
        ApiError::conflict("fetch_failed", "several remotes, none of them is origin")
    })
}

async fn network(repo: &Repo, args: &[&str], home: &Path) -> ApiResult<Vec<u8>> {
    let failed = |reason: String| {
        tracing::warn!(reason, "the remote repository was not read");
        ApiError::conflict("fetch_failed", reason)
    };
    let output = repo.network(args, home).await.map_err(|error| failed(error.to_string()))?;
    if output.success { Ok(output.stdout) } else { Err(failed(reason(&output.stderr))) }
}

/// La raison donnée par Git, courte et sans adresse : elle peut porter un identifiant.
fn reason(stderr: &str) -> String {
    let said = stderr.lines().find(|line| line.starts_with("fatal:") || line.starts_with("error:"));
    let said = said.or_else(|| stderr.lines().rfind(|line| !line.trim().is_empty()));
    let words = said.unwrap_or("git failed").split_whitespace();
    let words = words.map(|word| if word.contains("://") { "<remote>" } else { word });
    words.collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// Branches des dépôts distants, sans le nom de ceux-ci.
async fn remote_branches(repo: &Repo) -> ApiResult<Vec<String>> {
    let remotes = lines(&repo.read(&["remote"]).await?);
    let refs = repo.read(&["for-each-ref", "--format=%(refname:strip=2)", "refs/remotes"]).await?;
    let branch = |name: &String| {
        let under = |remote: &String| name.strip_prefix(&format!("{remote}/")).map(str::to_owned);
        remotes.iter().find_map(under)
    };
    Ok(lines(&refs).iter().filter_map(branch).collect())
}

fn lines(output: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(output).lines().map(str::to_owned).collect()
}

/// Vrai si `folder` est un worktree lié du projet.
pub async fn is_copy(project: &Path, folder: &Path) -> bool {
    let Ok(repo) = open(project).await else { return false };
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let folder = real(folder);
    let trees = repo.worktrees().await;
    trees.iter().any(|tree| !tree.main && real(Path::new(&tree.path)) == folder)
}

/// Retire une copie du projet. Rend sa branche si elle est gardée.
pub async fn remove(
    project: &Path,
    copy: &Path,
    former: Option<&Former>,
) -> ApiResult<Option<String>> {
    let repo = open(project).await?;
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let copy = real(copy);
    let mut trees = repo.worktrees().await.into_iter();
    let tree =
        trees.find(|tree| !tree.main && real(Path::new(&tree.path)) == copy).ok_or_else(|| {
            ApiError::not_found("copy_not_found", "this is not a copy of the project")
        })?;
    // Le dossier a pu être effacé à la main : il ne reste alors qu'à l'oublier.
    if copy.is_dir() {
        let changes = unsaved(&copy).await?;
        if changes > 0 {
            return Err(ApiError::conflict(
                "copy_has_changes",
                format!("{changes} file(s) of this copy are not committed"),
            ));
        }
        if tree.branch.is_none() {
            let head = open(&copy).await?.head().await.unwrap_or_default();
            let holders = ["for-each-ref", "--count=1", "--contains", &head];
            if repo.read(&holders).await?.is_empty() {
                return Err(ApiError::conflict(
                    "copy_has_commits",
                    "commits of this copy are on no branch",
                ));
            }
        }
    }
    let output = repo.run_within(&["worktree", "remove", &tree.path], LIMIT).await;
    let output = output.map_err(failure)?;
    if !output.success {
        return Err(refused(&output.stderr));
    }
    let Some(branch) = tree.branch else { return Ok(None) };
    let ours = is_ours(&repo, &branch, former).await;
    // `-d` refuse de lui-même une branche dont les commits ne sont pas ailleurs.
    let gone = ours && repo.succeeds(&["branch", "-q", "-d", &branch]).await;
    Ok((!gone).then_some(branch))
}

/// Fichiers d'un dossier de travail qui ne sont dans aucun commit.
pub async fn unsaved(top: &Path) -> ApiResult<usize> {
    let status = open(top).await?.status().await;
    let status = status.ok_or_else(|| ApiError::internal("git status failed", top.display()))?;
    Ok(status.files.len())
}

/// Commits de `branch` qui ne sont pas encore dans la branche ouverte en `top`.
pub async fn ahead(top: &Path, branch: &str) -> Option<u32> {
    let range = format!("HEAD..refs/heads/{branch}");
    let count = open(top).await.ok()?.read(&["rev-list", "--count", &range, "--"]).await.ok()?;
    String::from_utf8_lossy(&count).trim().parse().ok()
}

/// Vrai si Merja a créé cette branche, même sous un ancien nom.
pub(super) async fn is_ours(repo: &Repo, branch: &str, former: Option<&Former>) -> bool {
    for name in [Some(MARK.to_owned()), former.map(Former::branch_mark)].into_iter().flatten() {
        if repo.succeeds(&["config", "--get", &mark(branch, &name)]).await {
            return true;
        }
    }
    false
}

fn mark(branch: &str, name: &str) -> String {
    format!("branch.{branch}.{name}")
}

fn text(path: &Path) -> ApiResult<&str> {
    path.to_str().ok_or_else(|| ApiError::internal("this path is not text", path.display()))
}

fn refused(reason: &str) -> ApiError {
    let reason = reason.trim();
    tracing::warn!(reason, "git refused the copy");
    ApiError::conflict("copy_failed", reason)
}

/// « Page d'accueil (été) » devient `page-d-accueil-ete`. Les `/` qui rangent les branches restent.
fn branch_name(name: &str) -> Option<String> {
    let mut plain = String::new();
    for character in name.chars().flat_map(char::to_lowercase) {
        match character {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => plain.push('a'),
            'ç' => plain.push('c'),
            'è' | 'é' | 'ê' | 'ë' => plain.push('e'),
            'ì' | 'í' | 'î' | 'ï' => plain.push('i'),
            'ñ' => plain.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => plain.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => plain.push('u'),
            'ÿ' | 'ý' => plain.push('y'),
            'œ' => plain.push_str("oe"),
            'æ' => plain.push_str("ae"),
            '/' | '_' => plain.push(character),
            other if other.is_alphanumeric() => plain.push(other),
            _ => plain.push('-'),
        }
    }
    let plain: String = plain.chars().take(MAX_NAME).collect();
    // Git refuse aussi les points au bord, `..` et la fin `.lock`.
    let parts = plain.split('/').map(|part| {
        let words = part.split('-').filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join("-")
    });
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::branch_name;

    #[test]
    fn a_name_becomes_a_branch() {
        for (name, branch) in [
            ("Page d’accueil (été)", "page-d-accueil-ete"),
            ("  Feature/Login  ", "feature/login"),
            ("version 1.2.lock", "version-1-2-lock"),
            ("../../etc", "etc"),
            ("-rf", "rf"),
            ("Œuvre", "oeuvre"),
        ] {
            assert_eq!(branch_name(name).as_deref(), Some(branch), "{name}");
        }
        assert_eq!(branch_name(" /.-/ "), None);
        assert!(branch_name(&"a".repeat(200)).unwrap().len() <= 60);
    }
}
