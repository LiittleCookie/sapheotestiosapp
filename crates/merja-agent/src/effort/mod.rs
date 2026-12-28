//! Effort de raisonnement : ce que propose une ouverture de session, et ce qui se change dans une
//! session en cours.

pub mod advice;
pub mod read;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use merja_protocol::launch::{
    AdviceReason, CacheEffect, ChosenFrom, EffortAdvice, EffortChoice, EffortLevel, EffortScope,
    EffortStep, LaunchEffort, LaunchOptions, LaunchRequest, SessionEffort, SetEffort,
};
use merja_protocol::sessions::{Session, SessionKind};
use merja_protocol::tools::ToolId;

use self::read::Reading;
use crate::accounts::AccountRef;
use crate::app::App;
use crate::error::{ApiError, ApiResult};
use crate::present::{GEMINI, Tool, VIBE};
use crate::{assistants, options, tools, upkeep};

const KEPT: Duration = Duration::from_secs(300);
/// Un échec est retenu moins longtemps : il est souvent passager.
const KEPT_FAILED: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    tool: String,
    account: Option<PathBuf>,
    cwd: PathBuf,
    model: Option<String>,
    /// Dates du programme et des réglages : un changement fait relire.
    stamps: Vec<Option<SystemTime>>,
}

type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Option<Reading>)>>>;

/// Lectures récentes des outils. La frappe d'une demande ne doit pas les relancer.
#[derive(Debug, Default)]
pub struct Readings(Mutex<HashMap<Key, Slot>>);

impl Readings {
    /// Une seule lecture à la fois pour une même clé : les suivantes attendent son résultat.
    async fn get(&self, key: Key, read: impl Future<Output = Option<Reading>>) -> Option<Reading> {
        let slot = {
            let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            slots.retain(|_, slot| {
                slot.try_lock()
                    .map_or(true, |kept| kept.as_ref().is_none_or(|(at, _)| at.elapsed() < KEPT))
            });
            Arc::clone(slots.entry(key).or_default())
        };
        let mut kept = slot.lock().await;
        if let Some((at, reading)) = kept.as_ref() {
            let limit = if reading.is_some() { KEPT } else { KEPT_FAILED };
            if at.elapsed() < limit {
                return reading.clone();
            }
        }
        let reading = read.await;
        *kept = Some((Instant::now(), reading.clone()));
        reading
    }
}

pub(crate) fn vibe_dir(home: &Path) -> PathBuf {
    std::env::var_os("VIBE_HOME").map_or_else(|| home.join(".vibe"), PathBuf::from)
}

/// Ce que l'outil dit de ses modèles et de son effort. `None` : on n'en sait rien.
async fn reading(
    app: &App,
    tool: Tool,
    account: Option<&AccountRef>,
    cwd: &Path,
    model: Option<&str>,
) -> Option<Reading> {
    let home = app.paths.home.clone();
    let (kind, assistant, program) = match tool {
        Tool::Claude => (SessionKind::Claude, None, tools::find(ToolId::Claude, &home)?.path),
        Tool::Codex => (SessionKind::Codex, None, tools::find(ToolId::Codex, &home)?.path),
        Tool::Assistant(id @ (GEMINI | VIBE)) => {
            let found = assistants::entry(id)?.find(&home)?;
            (SessionKind::Assistant, Some(id), found.path)
        }
        Tool::Assistant(_) => return None,
    };
    // En cours de mise à jour, il n'est pas lancé.
    upkeep::ready(app, kind, assistant).ok()?;
    let dir = account.map(|account| account.config_dir.clone());
    let mut files = vec![program.clone()];
    match tool {
        Tool::Claude => {
            let own = dir.clone().unwrap_or_else(|| home.join(".claude"));
            files.extend([own.join("settings.json"), own.join(".claude.json")]);
            files.push(home.join(".claude.json"));
            files.push(cwd.join(".claude/settings.json"));
            files.push(cwd.join(".claude/settings.local.json"));
        }
        Tool::Codex => {
            files.push(dir.clone().unwrap_or_else(|| home.join(".codex")).join("config.toml"));
        }
        Tool::Assistant(VIBE) => {
            files.push(vibe_dir(&home).join("config.toml"));
            files.push(cwd.join(".vibe/config.toml"));
        }
        Tool::Assistant(_) => files.push(home.join(".gemini/settings.json")),
    }
    let changed = |path: &PathBuf| std::fs::metadata(path).and_then(|data| data.modified()).ok();
    let key = Key {
        tool: tool.id().to_owned(),
        account: dir,
        cwd: cwd.to_path_buf(),
        model: model.map(str::to_owned),
        stamps: files.iter().map(changed).collect(),
    };
    let environment = account.and_then(AccountRef::environment);
    let read = async {
        match tool {
            Tool::Claude => read::claude(&program, cwd, environment, model).await,
            Tool::Codex => read::codex(&program, cwd, environment, model).await,
            Tool::Assistant(VIBE) => read::vibe(&vibe_dir(&home), cwd, model),
            Tool::Assistant(_) => read::gemini(&program, cwd, model).await,
        }
    };
    app.readings.get(key, read).await
}

fn step(level: &str) -> Option<EffortStep> {
    Some(match level {
        "off" | "none" => EffortStep::Off,
        "low" => EffortStep::Light,
        "medium" => EffortStep::Medium,
        "high" => EffortStep::Strong,
        "xhigh" => EffortStep::Stronger,
        "max" => EffortStep::Max,
        _ => return None,
    })
}

fn levels(names: &[String]) -> Vec<EffortLevel> {
    names.iter().map(|id| EffortLevel { id: id.clone(), step: step(id) }).collect()
}

/// Le niveau du modèle à cette place, sinon celui juste en dessous. `off` n'est jamais conseillé.
fn advised(levels: &[EffortLevel], advice: (EffortStep, AdviceReason)) -> Option<EffortAdvice> {
    let (wanted, reason) = advice;
    let fits = |level: &&EffortLevel| {
        level.step.is_some_and(|step| step > EffortStep::Off && step <= wanted)
    };
    let level = levels.iter().filter(fits).max_by_key(|level| level.step)?;
    Some(EffortAdvice { level: level.id.clone(), reason })
}

/// Ce que l'utilisateur a enregistré passe avant le conseil, qui reste montré à côté.
fn launch_effort(read: &Reading, text: Option<&str>) -> Option<LaunchEffort> {
    if read.levels.is_empty() {
        return None;
    }
    let levels = levels(&read.levels);
    let advice = text.and_then(advice::advise).and_then(|advice| advised(&levels, advice));
    let chosen = match (&read.saved, &advice) {
        (Some(saved), _) => EffortChoice { level: Some(saved.clone()), from: ChosenFrom::Saved },
        (None, Some(advice)) => {
            EffortChoice { level: Some(advice.level.clone()), from: ChosenFrom::Advice }
        }
        (None, None) => EffortChoice { level: read.current.clone(), from: ChosenFrom::Model },
    };
    Some(LaunchEffort {
        levels,
        current: read.current.clone(),
        saved: read.saved.clone(),
        advice,
        chosen,
    })
}

/// Ce que l'ouverture d'une session proposerait. Un outil muet ne bloque rien.
pub async fn launch_options(app: &App, request: LaunchRequest) -> ApiResult<LaunchOptions> {
    let model = options::word(request.model.as_deref(), "model")?;
    let account = app.session_account(request.kind, request.account_id.as_deref())?;
    let cwd = app.sessions.folder(request.cwd.as_deref())?;
    let tool = Tool::of(request.kind, request.assistant.as_deref());
    let read = match tool {
        Some(tool) => reading(app, tool, account.as_ref(), &cwd, model.as_deref()).await,
        None => None,
    };
    let read = read.unwrap_or_default();
    let effort = launch_effort(&read, request.text.as_deref());
    Ok(LaunchOptions { models: read.models, model: read.model.or(model), effort })
}

/// Niveau conseillé pour une demande, seulement si l'utilisateur n'en a enregistré aucun : sinon
/// l'outil applique le sien.
pub async fn advised_for(
    app: &App,
    kind: SessionKind,
    account_id: Option<String>,
    cwd: &str,
    text: &str,
) -> Option<String> {
    let request = LaunchRequest {
        kind,
        assistant: None,
        account_id,
        cwd: Some(cwd.to_owned()),
        model: None,
        text: Some(text.to_owned()),
    };
    let chosen = launch_options(app, request).await.ok()?.effort?.chosen;
    chosen.level.filter(|_| chosen.from == ChosenFrom::Advice)
}

/// Certains modèles gardent ce qu'ils ont lu quand l'effort change.
fn cache_effect(model: Option<&str>) -> CacheEffect {
    let parsed = model.and_then(|model| {
        let mut parts = model.split('[').next()?.strip_prefix("claude-")?.split('-');
        let family = parts.next()?;
        let major: u32 = parts.next()?.parse().ok()?;
        // Un nombre de huit chiffres est une date, pas une version mineure.
        let minor = parts.next().filter(|part| part.len() <= 2).and_then(|part| part.parse().ok());
        Some((family, (major, minor.unwrap_or(0_u32))))
    });
    let Some((family, version)) = parsed else { return CacheEffect::Unknown };
    let since = match family {
        "fable" => (5, 1),
        "opus" | "sonnet" | "haiku" => (5, 5),
        _ => return CacheEffect::Unknown,
    };
    if version >= since { CacheEffect::Kept } else { CacheEffect::Lost }
}

fn unavailable() -> ApiError {
    ApiError::conflict("effort_unavailable", "the effort of this session cannot be changed")
}

/// Session lancée par Merja, dont l'outil tient encore le terminal, et son effort.
struct Seated {
    session: Session,
    tool: ToolOf,
    effort: SessionEffort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolOf {
    Claude,
    Codex,
    Vibe,
}

async fn seated(app: &App, id: &str) -> ApiResult<Seated> {
    let session = app.sessions.get(id)?;
    let info = app.sessions.watched(id).ok_or_else(unavailable)?;
    if info.hub.is_none() {
        return Err(ApiError::conflict(
            "session_interrupted",
            "the session must be reopened first",
        ));
    }
    if info.quit {
        return Err(ApiError::conflict("tool_closed", "the tool has left the terminal"));
    }
    // Lancé hors de Merja : ni son compte ni ses réglages ne sont sûrs.
    let tool = info.tool.filter(|_| !info.visitor).ok_or_else(unavailable)?;
    let kind = match tool {
        Tool::Claude => ToolOf::Claude,
        Tool::Codex => ToolOf::Codex,
        Tool::Assistant(VIBE) => ToolOf::Vibe,
        Tool::Assistant(_) => return Err(unavailable()),
    };
    let mut account =
        app.session_account(session.kind, session.account_id.as_deref()).ok().flatten();
    // Le compte a pu être oublié : le dossier noté à l'ouverture fait foi.
    if let (Some(account), Some(dir)) = (&mut account, &info.config_dir) {
        account.config_dir.clone_from(dir);
    }
    let model = options::word(session.model.as_deref(), "model").ok().flatten();
    let read = reading(app, tool, account.as_ref(), &info.cwd, model.as_deref()).await;
    let read = read.filter(|read| !read.levels.is_empty()).ok_or_else(unavailable)?;
    if kind == ToolOf::Codex {
        app.chats.codex_serves(id).await.map_err(|_| unavailable())?;
    }
    let effort = SessionEffort {
        levels: levels(&read.levels),
        current: session.effort.clone().or(read.current),
        cache: match kind {
            // Sans réponse encore, la session n'a que le nom court demandé, ou rien.
            ToolOf::Claude => {
                let answered = session.model.as_deref().filter(|name| name.starts_with("claude-"));
                cache_effect(answered.or(read.resolved.as_deref()))
            }
            ToolOf::Codex | ToolOf::Vibe => CacheEffect::Unknown,
        },
        scope: if kind == ToolOf::Vibe { EffortScope::Default } else { EffortScope::Session },
    };
    Ok(Seated { session, tool: kind, effort })
}

pub async fn session_effort(app: &App, id: &str) -> ApiResult<SessionEffort> {
    seated(app, id).await.map(|seated| seated.effort)
}

pub async fn set_session_effort(app: &App, id: &str, wanted: SetEffort) -> ApiResult<()> {
    let Seated { session, tool, effort } = seated(app, id).await?;
    if !effort.levels.iter().any(|level| level.id == wanted.level) {
        return Err(ApiError::invalid("invalid_effort", "this tool does not have this level"));
    }
    if tool == ToolOf::Vibe && !wanted.as_default {
        return Err(ApiError::conflict(
            "effort_needs_default",
            "this tool can only change its default level",
        ));
    }
    if session.working == Some(true) || session.waiting {
        return Err(ApiError::conflict("session_busy", "the tool is still working"));
    }
    match tool {
        ToolOf::Claude => app.chats.claude_effort(id, &wanted.level).await?,
        // Rien à saisir : il partira avec le prochain message.
        ToolOf::Codex => {}
        ToolOf::Vibe => app.chats.vibe_effort(id, &wanted.level).await?,
    }
    app.sessions.set_effort(id, &wanted.level, tool == ToolOf::Codex);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(saved: Option<&str>) -> Reading {
        Reading {
            levels: ["low", "medium", "high"].map(str::to_owned).to_vec(),
            current: Some(saved.unwrap_or("medium").to_owned()),
            saved: saved.map(str::to_owned),
            ..Reading::default()
        }
    }

    #[test]
    fn a_saved_level_wins_over_the_advice_which_stays_shown() {
        let text = Some("Il y a un bug dans le panier");
        let chosen = |saved| {
            let effort = launch_effort(&read(saved), text).unwrap();
            assert_eq!(effort.advice.as_ref().unwrap().level, "high");
            (effort.chosen.level.unwrap(), effort.chosen.from)
        };
        assert_eq!(chosen(Some("low")), ("low".to_owned(), ChosenFrom::Saved));
        assert_eq!(chosen(None), ("high".to_owned(), ChosenFrom::Advice));
        let effort = launch_effort(&read(None), Some("Bonjour à toi")).unwrap();
        assert_eq!(effort.chosen.from, ChosenFrom::Model);
        assert_eq!(effort.chosen.level.as_deref(), Some("medium"));
        assert_eq!(launch_effort(&Reading::default(), text), None);
    }

    #[test]
    fn a_missing_level_gives_the_one_just_below() {
        let names = ["off", "low", "high", "max"].map(str::to_owned);
        let at = |step| advised(&levels(&names), (step, AdviceReason::Bug)).map(|a| a.level);
        assert_eq!(at(EffortStep::Stronger).as_deref(), Some("high"));
        assert_eq!(at(EffortStep::Medium).as_deref(), Some("low"));
        let above = ["off", "high"].map(str::to_owned);
        assert_eq!(advised(&levels(&above), (EffortStep::Light, AdviceReason::Draft)), None);
    }

    #[test]
    fn only_recent_models_keep_their_reading() {
        for (model, effect) in [
            ("claude-opus-5-5", CacheEffect::Kept),
            ("claude-sonnet-5-6[1m]", CacheEffect::Kept),
            ("claude-fable-5-1", CacheEffect::Kept),
            ("claude-haiku-4-5-20251001", CacheEffect::Lost),
            ("claude-sonnet-5", CacheEffect::Lost),
            ("claude-opus-5-20260101", CacheEffect::Lost),
            ("opus", CacheEffect::Unknown),
        ] {
            assert_eq!(cache_effect(Some(model)), effect, "{model}");
        }
    }
}
