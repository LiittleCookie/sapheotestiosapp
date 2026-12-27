//! Mode de permission, modèle et effort demandés à l'ouverture, dans les mots de chaque outil.
//!
//! Un outil installé peut être plus ancien ou plus récent que cet agent : quand une option a changé
//! de nom, son aide dit laquelle il connaît.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use merja_protocol::sessions::PermissionMode;

use crate::error::{ApiError, ApiResult};
use crate::present::{GEMINI, Tool, VIBE};
use crate::run;

const HELP_LIMIT: Duration = Duration::from_secs(10);
const LENGTH: usize = 100;

/// Ce qui est demandé.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub mode: Option<PermissionMode>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

fn unavailable(what: &str) -> ApiError {
    let code = match what {
        "model" => "model_unavailable",
        "effort" => "effort_unavailable",
        _ => "permission_mode_unavailable",
    };
    ApiError::invalid(code, format!("this tool does not support this {what} setting"))
}

/// Un nom de modèle ou d'effort devient un argument : jamais une option, jamais un texte libre.
pub fn word(value: Option<&str>, what: &str) -> ApiResult<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._-:/@[]".contains(c);
    if value.len() > LENGTH || value.starts_with('-') || !value.chars().all(allowed) {
        return Err(ApiError::invalid("invalid_name", format!("invalid {what}")));
    }
    Ok(Some(value.to_owned()))
}

/// Refuse avant d'ouvrir quoi que ce soit ce que l'outil ne sait pas faire.
pub fn check(tool: Option<Tool>, wanted: &Wanted) -> ApiResult<()> {
    let known =
        |tool: Tool| matches!(tool, Tool::Claude | Tool::Codex | Tool::Assistant(GEMINI | VIBE));
    let tool = tool.filter(|tool| known(*tool));
    if wanted.mode.is_some() && tool.is_none() {
        return Err(unavailable("permission mode"));
    }
    let refused = match wanted.mode {
        Some(PermissionMode::AcceptEdits) => tool == Some(Tool::Codex),
        Some(PermissionMode::Plan) => {
            matches!(tool, Some(Tool::Codex | Tool::Assistant(VIBE)))
        }
        _ => false,
    };
    if refused {
        return Err(unavailable("permission mode"));
    }
    if wanted.model.is_some() && tool.is_none() {
        return Err(unavailable("model"));
    }
    if wanted.effort.is_some() && tool.is_none_or(|tool| tool == Tool::Assistant(GEMINI)) {
        return Err(unavailable("effort"));
    }
    Ok(())
}

/// Arguments à ajouter à la commande de l'outil.
pub async fn arguments(tool: Tool, program: &Path, wanted: &Wanted) -> Vec<String> {
    use PermissionMode::{AcceptEdits, Auto, Bypass, Default, Plan};
    let mut args: Vec<&str> = Vec::new();
    match (tool, wanted.mode) {
        (_, None) => {}
        (Tool::Claude, Some(Bypass)) => args.push("--dangerously-skip-permissions"),
        (Tool::Claude, Some(mode)) => {
            args.push("--permission-mode");
            args.push(match mode {
                // Appelé aussi `manual` par les versions récentes, qui gardent l'ancien nom.
                Default | Bypass => "default",
                AcceptEdits => "acceptEdits",
                Auto => "auto",
                Plan => "plan",
            });
        }
        (Tool::Codex, Some(Bypass)) => args.push("--dangerously-bypass-approvals-and-sandbox"),
        (Tool::Codex, Some(Auto)) if accepts(program, "--approve-for-me").await => {
            args.push("--approve-for-me");
        }
        (Tool::Codex, Some(_)) => {
            args.extend(["--ask-for-approval", "on-request", "--sandbox", "workspace-write"]);
        }
        (Tool::Assistant(GEMINI), Some(mode)) => {
            args.push("--approval-mode");
            args.push(match mode {
                Bypass => "yolo",
                // Ce qui s'en approche le plus : les modifications passent, le reste se demande.
                Auto | AcceptEdits => "auto_edit",
                Plan => "plan",
                Default => "default",
            });
        }
        (Tool::Assistant(VIBE), Some(mode)) => {
            // Avant la version 3, ces politiques étaient des agents.
            let recent = accepts(program, "--approval-policy").await;
            args.push(if recent { "--approval-policy" } else { "--agent" });
            args.push(match mode {
                Bypass => "auto-approve",
                Auto if recent => "smart-approve",
                Auto | AcceptEdits | Plan => "accept-edits",
                Default if recent => "ask",
                Default => "default",
            });
        }
        (Tool::Assistant(_), Some(_)) => {}
    }
    let mut args: Vec<String> = args.into_iter().map(str::to_owned).collect();
    if let Some(model) = &wanted.model {
        args.extend(["--model".to_owned(), model.clone()]);
    }
    if let Some(effort) = &wanted.effort {
        match tool {
            Tool::Codex => {
                // Valeur TOML : `word` n'a laissé passer aucun guillemet.
                args.extend(["-c".to_owned(), format!("model_reasoning_effort=\"{effort}\"")]);
            }
            Tool::Assistant(_) => args.extend(["--thinking".to_owned(), effort.clone()]),
            Tool::Claude => args.extend(["--effort".to_owned(), effort.clone()]),
        }
    }
    args
}

type Helps = HashMap<PathBuf, (Option<SystemTime>, String)>;

/// L'aide de ce programme cite-t-elle cette option ? Relue quand le programme change.
pub async fn accepts(program: &Path, option: &str) -> bool {
    static HELPS: OnceLock<Mutex<Helps>> = OnceLock::new();
    let helps = HELPS.get_or_init(Mutex::default);
    let changed = std::fs::metadata(program).and_then(|data| data.modified()).ok();
    let cites = |help: &str| {
        help.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).any(|word| word == option)
    };
    {
        let known = helps.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, help)) = known.get(program).filter(|(at, _)| *at == changed) {
            return cites(help);
        }
    }
    let mut command = run::command(program);
    run::forget_ai_session(&mut command);
    let Ok(output) = run::capture(command.arg("--help"), HELP_LIMIT).await else { return false };
    let help = format!("{}\n{}", output.text(), output.stderr);
    let answer = cites(&help);
    let mut known = helps.lock().unwrap_or_else(PoisonError::into_inner);
    known.insert(program.to_path_buf(), (changed, help));
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(mode: PermissionMode) -> Wanted {
        Wanted { mode: Some(mode), ..Wanted::default() }
    }

    fn fake(dir: &Path, name: &str, help: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\necho '{help}'\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[tokio::test]
    async fn each_tool_gets_its_own_words() {
        let none = Path::new("/absent");
        let bypass = wanted(PermissionMode::Bypass);
        assert_eq!(
            arguments(Tool::Claude, none, &bypass).await,
            ["--dangerously-skip-permissions"]
        );
        assert_eq!(
            arguments(Tool::Codex, none, &bypass).await,
            ["--dangerously-bypass-approvals-and-sandbox"]
        );
        let gemini = Tool::Assistant(GEMINI);
        assert_eq!(arguments(gemini, none, &bypass).await, ["--approval-mode", "yolo"]);
        assert!(arguments(Tool::Claude, none, &Wanted::default()).await.is_empty());
    }

    #[tokio::test]
    async fn a_renamed_option_follows_the_installed_version() {
        let dir = tempfile::tempdir().unwrap();
        let vibe = Tool::Assistant(VIBE);
        let bypass = wanted(PermissionMode::Bypass);
        let recent = fake(dir.path(), "recent", "  --agent NAME\n  --approval-policy <NAME>");
        let old = fake(dir.path(), "old", "  --agent NAME");
        assert_eq!(arguments(vibe, &recent, &bypass).await, ["--approval-policy", "auto-approve"]);
        assert_eq!(arguments(vibe, &old, &bypass).await, ["--agent", "auto-approve"]);
    }

    #[test]
    fn what_a_tool_cannot_do_is_refused_before_anything_opens() {
        let code = |tool, wanted: &Wanted| check(tool, wanted).unwrap_err().code;
        let bypass = wanted(PermissionMode::Bypass);
        assert_eq!(code(None, &bypass), "permission_mode_unavailable");
        assert_eq!(code(Some(Tool::Assistant("amp")), &bypass), "permission_mode_unavailable");
        let effort = Wanted { effort: Some("high".into()), ..Wanted::default() };
        assert_eq!(code(Some(Tool::Assistant(GEMINI)), &effort), "effort_unavailable");
        assert!(check(Some(Tool::Codex), &effort).is_ok());
        assert!(check(None, &Wanted::default()).is_ok());
    }

    #[test]
    fn a_name_is_never_an_option_nor_free_text() {
        assert_eq!(word(Some(" opus[1m] "), "model").unwrap().as_deref(), Some("opus[1m]"));
        assert_eq!(word(Some(""), "model").unwrap(), None);
        for hostile in ["--yolo", "a b", "x\"; y", "é"] {
            assert!(word(Some(hostile), "model").is_err(), "{hostile}");
        }
    }
}
