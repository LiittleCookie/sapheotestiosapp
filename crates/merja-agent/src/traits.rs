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
        let steps = (tool == Tool::Assistant(VIBE)).then(|| newest(journal)).flatten();
        // Le journal des échanges change sans que `meta.json` bouge.
        let stamp = data.modified().ok().map(|modified| {
            let steps = steps.as_ref().map_or((0, modified), |(_, size, at)| (*size, *at));
            (data.len() + steps.0, modified.max(steps.1))
        });
        let before = if self.path == path { self.traits } else { Traits::default() };
        if self.path == path && stamp.is_some() && stamp == self.stamp {
            return Self { path, stamp, traits: before };
        }
        let mut traits = read(tool, &path, data.len()).unwrap_or_default();
        if let Some((steps, size, _)) = steps {
            traits.effort = vibe_effort(&steps, size);
        }
        let traits = traits.over(&before);
        Self { path, stamp, traits }
    }
}

fn read(tool: Tool, path: &Path, length: u64) -> Option<Traits> {
    let text = tail(path, length)?;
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

/// Fichier d'échanges le plus récent d'une conversation Vibe, avec sa taille et sa date.
fn newest(conversation: &Path) -> Option<(PathBuf, u64, SystemTime)> {
    ["journal", "chunks"]
        .into_iter()
        .filter_map(|folder| std::fs::read_dir(conversation.join(folder)).ok())
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let data = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((entry.path(), data.len(), data.modified().ok()?))
        })
        .max_by(|left, right| (left.2, &left.0).cmp(&(right.2, &right.0)))
}

/// Dernier `reasoning_effort` écrit, où qu'il soit rangé dans la ligne.
fn vibe_effort(path: &Path, length: u64) -> Option<String> {
    let text = tail(path, length)?;
    let after =
        text.rsplit("\"reasoning_effort\"").next().filter(|after| after.len() < text.len())?;
    let value = after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let level = value.split('"').next()?;
    (!level.is_empty() && level.chars().all(|c| c.is_ascii_alphabetic())).then(|| level.to_owned())
}

fn tail(path: &Path, length: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL))).ok()?;
    let mut text = Vec::new();
    file.take(TAIL).read_to_end(&mut text).ok()?;
    Some(String::from_utf8_lossy(&text).into_owned())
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
    let effort = text(&line["effort"]).filter(|_| answer).or_else(|| effort_command(line));
    Traits { mode, model, effort }
}

/// Ce que `/effort` écrit au journal, avant toute réponse au nouveau niveau.
fn effort_command(line: &Value) -> Option<String> {
    let said = line["message"]["content"].as_str().filter(|_| line["type"] == "user")?;
    let after = said.strip_prefix("<local-command-stdout>Set effort level to ")?;
    let level: String = after.chars().take_while(char::is_ascii_alphabetic).collect();
    (!level.is_empty()).then_some(level)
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
    fn an_effort_change_is_read_before_any_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"assistant","message":{"model":"claude-a"},"effort":"high"}"#,
                "\n",
                r#"{"type":"user","message":{"content":"<local-command-stdout>Set effort level to low (this session only): x</local-command-stdout>"}}"#,
                "\n",
            ),
        )
        .unwrap();
        let known = Known::default().refreshed(Tool::Claude, &path);
        assert_eq!(known.traits.effort.as_deref(), Some("low"));
    }

    #[test]
    fn vibe_says_its_effort_in_its_exchanges() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("meta.json"), r#"{"config":{"active_model":"m"}}"#).unwrap();
        let vibe = Tool::Assistant(VIBE);
        let known = Known::default().refreshed(vibe, dir.path());
        assert_eq!(known.traits.effort, None);
        std::fs::create_dir(dir.path().join("journal")).unwrap();
        let lines = "{\"a\":{\"reasoning_effort\":\"low\"}}\n{\"reasoning_effort\": \"high\"}\n";
        std::fs::write(dir.path().join("journal/1.jsonl"), lines).unwrap();
        let known = known.refreshed(vibe, dir.path());
        assert_eq!(known.traits.effort.as_deref(), Some("high"));
        assert_eq!(known.traits.model.as_deref(), Some("m"));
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
