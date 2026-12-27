//! Noms, notes et couleurs choisis, dans `projects.json`, rangés par chemin réel. Le fichier est relu
//! à chaque fois : illisible, il n'est jamais remplacé, et reprend effet dès qu'il est réparé.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use relay_protocol::projects::WorktreeLabel;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::paths::Paths;
use crate::util::{read_json, write_json};

const MAX_NAME: usize = 80;
const MAX_NOTE: usize = 2000;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    colors: BTreeMap<PathBuf, String>,
    worktrees: BTreeMap<PathBuf, WorktreeLabel>,
}

#[derive(Debug)]
pub struct Labels {
    file: PathBuf,
    writing: Mutex<()>,
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl Labels {
    #[must_use]
    pub fn new(paths: &Paths) -> Self {
        Self { file: paths.config().join("projects.json"), writing: Mutex::default() }
    }

    fn read(&self) -> std::io::Result<Saved> {
        Ok(read_json(&self.file)?.unwrap_or_default())
    }

    fn shown(&self) -> Saved {
        self.read().unwrap_or_else(|error| {
            tracing::warn!(%error, "names and colors are not readable");
            Saved::default()
        })
    }

    #[must_use]
    pub fn colors(&self) -> BTreeMap<PathBuf, String> {
        self.shown().colors
    }

    /// Par chemin réel de worktree.
    #[must_use]
    pub fn worktrees(&self) -> BTreeMap<PathBuf, WorktreeLabel> {
        self.shown().worktrees
    }

    /// Écrit seulement ce qui change, et jamais par-dessus un fichier illisible.
    fn change(&self, with: impl FnOnce(&mut Saved) -> bool) -> ApiResult<()> {
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut saved = self.read().map_err(|error| {
            tracing::warn!(%error, "names and colors are not readable");
            ApiError::conflict("labels_unreadable", "projects.json cannot be read")
        })?;
        if with(&mut saved) {
            write_json(&self.file, &saved)
                .map_err(|error| ApiError::internal("not saved", error))?;
        }
        Ok(())
    }

    pub fn set_color(&self, project: &Path, color: Option<&str>) -> ApiResult<()> {
        let valid = |color: &str| {
            color.strip_prefix('#').is_some_and(|hexadecimal| {
                hexadecimal.len() == 6 && hexadecimal.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        };
        if color.is_some_and(|color| !valid(color)) {
            return Err(ApiError::invalid("invalid_color", "a color is written #rrggbb"));
        }
        let project = real(project);
        self.change(|saved| match color {
            Some(color) => {
                saved.colors.insert(project, color.to_ascii_lowercase());
                true
            }
            None => saved.colors.remove(&project).is_some(),
        })
    }

    pub fn set_worktree(&self, worktree: &Path, label: WorktreeLabel) -> ApiResult<()> {
        let label = checked(label)?;
        let worktree = real(worktree);
        self.change(|saved| {
            if label.name.is_none() && label.note.is_none() {
                return saved.worktrees.remove(&worktree).is_some();
            }
            saved.worktrees.insert(worktree, label);
            true
        })
    }

    /// Oublie le nom et la note d'un worktree qui n'existe plus. Un échec ne doit rien arrêter.
    pub fn forget(&self, worktree: &Path) {
        let worktree = real(worktree);
        if let Err(error) = self.change(|saved| saved.worktrees.remove(&worktree).is_some()) {
            tracing::warn!(code = error.code, "the name of a removed copy was kept");
        }
    }
}

/// Le nom tient sur une ligne ; la note garde les siennes.
fn checked(label: WorktreeLabel) -> ApiResult<WorktreeLabel> {
    let clean = |text: Option<String>, lines: bool, limit: usize| {
        let kept = |one: &char| !one.is_control() || (lines && matches!(one, '\n' | '\t'));
        let text: String = text.unwrap_or_default().chars().filter(kept).collect();
        let text = text.trim();
        if text.chars().count() > limit {
            return Err(ApiError::invalid("invalid_label", "this name or note is too long"));
        }
        Ok((!text.is_empty()).then(|| text.to_owned()))
    };
    Ok(WorktreeLabel {
        name: clean(label.name, false, MAX_NAME)?,
        note: clean(label.note, true, MAX_NOTE)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(name: &str, note: &str) -> WorktreeLabel {
        WorktreeLabel { name: Some(name.to_owned()), note: Some(note.to_owned()) }
    }

    #[test]
    fn choices_survive_a_reload_and_an_unreadable_file_is_left_alone() {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::at(home.path());
        let (project, copy) = (home.path().join("p"), home.path().join("c"));
        let labels = Labels::new(&paths);
        labels.set_color(&project, Some("#A1b2C3")).unwrap();
        labels.set_worktree(&copy, label(" Accueil\n\u{7}neuf ", "un\ndeux\u{1b}")).unwrap();

        let labels = Labels::new(&paths);
        assert_eq!(labels.colors()[&project], "#a1b2c3");
        assert_eq!(labels.worktrees()[&copy].name.as_deref(), Some("Accueilneuf"));
        assert_eq!(labels.worktrees()[&copy].note.as_deref(), Some("un\ndeux"));
        for color in ["red", "#12345", "#12345g", "123456"] {
            let refused = labels.set_color(&project, Some(color)).unwrap_err();
            assert_eq!(refused.code, "invalid_color", "{color}");
        }
        for long in [label(&"é".repeat(81), ""), label("", &"é".repeat(2001))] {
            assert_eq!(labels.set_worktree(&copy, long).unwrap_err().code, "invalid_label");
        }
        labels.set_worktree(&copy, label(&"é".repeat(80), "")).unwrap();
        labels.forget(&copy);
        labels.set_color(&project, None).unwrap();
        assert!(labels.worktrees().is_empty() && labels.colors().is_empty());

        let file = paths.config().join("projects.json");
        std::fs::write(&file, "{abîmé").unwrap();
        assert!(labels.colors().is_empty());
        let refused = labels.set_color(&project, Some("#000000")).unwrap_err();
        assert_eq!(refused.code, "labels_unreadable");
        labels.forget(&copy);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{abîmé");
    }
}
