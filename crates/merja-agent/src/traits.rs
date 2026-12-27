//! Mode de permission, modèle et effort réels d'une conversation, relus dans la fin de son journal.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use merja_protocol::sessions::PermissionMode;
use serde_json::Value;

use crate::present::{GEMINI, Tool, VIBE};

/// Une réponse longue écrit beaucoup : la fin suffit presque toujours, et ce qui était déjà connu
/// reste vrai quand elle ne dit rien.
const TAIL: u64 = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    pub mode: Option<PermissionMode>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Traits {
    fn full(&self) -> bool {
        self.mode.is_some() && self.model.is_some() && self.effort.is_some()
    }

    /// Garde ce que l'autre ne dit pas.
    fn over(self, before: &Self) -> Self {
        Self {
            mode: self.mode.or(before.mode),
            model: self.model.or_else(|| before.model.clone()),
            effort: self.effort.or_else(|| before.effort.clone()),
        }
    }
}

/// Dernière lecture d'un journal.
#[derive(Debug, Clone, Default)]
pub struct Known {
    path: PathBuf,
    stamp: Option<(u64, SystemTime)>,
    pub traits: Traits,
}

impl Known {
    /// Le journal déjà lu, s'il est celui de cette conversation.
    #[must_use]
    pub fn of(&self, conversation: &str) -> Option<PathBuf> {
        let name = self.path.file_name()?.to_str()?;
        name.contains(conversation).then(|| self.path.clone())
    }

    /// Relit le journal s'il a changé.
    #[must_use]
    pub fn refreshed(self, tool: Tool, journal: &Path) -> Self {
        let path = if tool == Tool::Assistant(VIBE) {
            journal.join("meta.json")
        } else {
            journal.to_path_buf()
        };
        let Ok(data) = std::fs::metadata(&path) else { return self };
        let stamp = data.modified().ok().map(|modified| (data.len(), modified));
        let before = if self.path == path { self.traits } else { Traits::default() };
        if self.path == path && stamp.is_some() && stamp == self.stamp {
            return Self { path, stamp, traits: before };
        }
        let traits = read(tool, &path, data.len()).unwrap_or_default().over(&before);
        Self { path, stamp, traits }
    }
}

fn read(tool: Tool, path: &Path, length: u64) -> Option<Traits> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL))).ok()?;
    let mut text = Vec::new();
    file.take(TAIL).read_to_end(&mut text).ok()?;
    let text = String::from_utf8_lossy(&text);
    if tool == Tool::Assistant(VIBE) {
        let meta: Value = serde_json::from_str(&text).ok()?;
        let model = meta["config"]["active_model"].as_str().map(str::to_owned);
        return Some(Traits { model, ..Traits::default() });
    }
    let mut found = Traits::default();
    // La première ligne peut être coupée : illisible, elle est passée.
    for line in text.lines().rev() {
        let Ok(line) = serde_json::from_str::<Value>(line) else { continue };
        let said = match tool {
            Tool::Claude => claude(&line),
            Tool::Codex => codex(&line),
            Tool::Assistant(GEMINI) => gemini(&line),
            Tool::Assistant(_) => return None,
        };
        found = found.over(&said);
        if found.full() {
            break;
        }
    }
    Some(found)
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

fn claude(line: &Value) -> Traits {
    // Un sous-agent a son modèle à lui.
    if line["isSidechain"] == true {
        return Traits::default();
    }
    let mode = match line["type"].as_str() {
        Some("permission-mode") => claude_mode(&line["permissionMode"]),
        _ => None,
    };
    let answer = line["type"] == "assistant";
    // `<synthetic>` : réponse fabriquée par la CLI.
    let model = text(&line["message"]["model"]).filter(|name| answer && !name.starts_with('<'));
    let effort = text(&line["effort"]).filter(|_| answer);
    Traits { mode, model, effort }
}

fn claude_mode(mode: &Value) -> Option<PermissionMode> {
    Some(match mode.as_str()? {
        "default" | "manual" => PermissionMode::Default,
        "acceptEdits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        "plan" => PermissionMode::Plan,
        "bypassPermissions" => PermissionMode::Bypass,
        _ => return None,
    })
}

fn codex(line: &Value) -> Traits {
    if line["type"] != "turn_context" {
        return Traits::default();
    }
    let turn = &line["payload"];
    let reviewed = turn["approvals_reviewer"].as_str().is_some_and(|who| who != "user");
    let mode = match (turn["approval_policy"].as_str(), turn["sandbox_policy"]["type"].as_str()) {
        (Some("never"), Some("danger-full-access")) => Some(PermissionMode::Bypass),
        (Some("on-request"), _) if reviewed => Some(PermissionMode::Auto),
        (Some("on-request" | "untrusted"), _) => Some(PermissionMode::Default),
        // Une politique sur mesure n'a pas de mot ici.
        _ => None,
    };
    Traits { mode, model: text(&turn["model"]), effort: text(&turn["effort"]) }
}

fn gemini(line: &Value) -> Traits {
    let model = text(&line["model"]).filter(|_| line["type"] == "gemini");
    Traits { model, ..Traits::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_word_wins_and_silence_keeps_what_was_known() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"permission-mode","permissionMode":"auto"}"#,
                "\n",
                r#"{"type":"assistant","message":{"model":"claude-a"},"effort":"high"}"#,
                "\n",
                r#"{"type":"assistant","isSidechain":true,"message":{"model":"claude-b"}}"#,
                "\n",
                r#"{"type":"permission-mode","permissionMode":"bypassPermissions"}"#,
                "\n",
                r#"{"type":"assistant","message":{"model":"<synthetic>"}}"#,
                "\n",
            ),
        )
        .unwrap();
        let known = Known::default().refreshed(Tool::Claude, &path);
        assert_eq!(known.traits.mode, Some(PermissionMode::Bypass));
        assert_eq!(known.traits.model.as_deref(), Some("claude-a"));
        assert_eq!(known.traits.effort.as_deref(), Some("high"));
        std::fs::write(&path, r#"{"type":"permission-mode","permissionMode":"plan"}"#).unwrap();
        let known = known.refreshed(Tool::Claude, &path);
        assert_eq!(known.traits.mode, Some(PermissionMode::Plan));
        assert_eq!(known.traits.model.as_deref(), Some("claude-a"));
        // Un autre journal repart de rien.
        let other = dir.path().join("b.jsonl");
        std::fs::write(&other, "{}").unwrap();
        assert_eq!(known.refreshed(Tool::Claude, &other).traits, Traits::default());
    }

    #[test]
    fn codex_policies_are_translated_only_when_they_match() {
        let turn = |policy: &str, sandbox: &str| {
            codex(&serde_json::json!({ "type": "turn_context", "payload": {
                "approval_policy": policy, "sandbox_policy": { "type": sandbox },
                "model": "gpt", "effort": "high",
            } }))
        };
        assert_eq!(turn("never", "danger-full-access").mode, Some(PermissionMode::Bypass));
        assert_eq!(turn("on-request", "workspace-write").mode, Some(PermissionMode::Default));
        assert_eq!(turn("never", "read-only").mode, None);
        assert_eq!(turn("never", "read-only").model.as_deref(), Some("gpt"));
    }
}
