//! Poids de départ : ce qu'une session pèse avant tout travail, par outil et par projet, et ce qu'on
//! lui retire. Mesuré à la demande, sans appel à un modèle.

pub mod cuts;
pub mod journal;
pub mod read;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use merja_protocol::sessions::SessionKind;
use merja_protocol::system::Topic;
use merja_protocol::tools::ToolId;
use merja_protocol::weight::{
    SetCuts, Weight, WeightAdvice, WeightItem, WeightKind, WeightPart, WeightState,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use self::cuts::Cut;
use self::journal::Past;
use self::read::Reading;
use crate::accounts::{AccountRef, default_dir};
use crate::app::App;
use crate::chat::claude::commands;
use crate::error::{ApiError, ApiResult};
use crate::paths::Paths;
use crate::present::VIBE;
use crate::util::{create_private_dir, now_ms, read_json, write_json};
use crate::{launch, run, tools, upkeep};

const LIMIT: Duration = Duration::from_secs(20);
/// En dessous, dire qu'un serveur ne sert jamais serait hâtif.
const ENOUGH_SESSIONS: u32 = 5;
/// En dessous, le couper ne change rien.
const WORTH_TOKENS: u64 = 300;
const MAX_NAMES: usize = 200;
const MAX_NAME: usize = 200;

/// Les mesures gardées, par projet, outil et compte.
#[derive(Debug, Default)]
pub struct Weights {
    kept: Mutex<BTreeMap<String, Kept>>,
    busy: Mutex<HashSet<String>>,
    /// Une coupure à la fois : chacune réécrit le même fichier.
    cutting: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    weight: Weight,
    /// Ce que les vraies sessions ont en plus de la mesure : lancé sans terminal, un outil ne charge
    /// pas tout ce qu'il charge dedans. **Constaté** : un quart du départ de Claude Code.
    gap: Option<u64>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn file(paths: &Paths) -> PathBuf {
    paths.state().join("weights.json")
}

/// Les outils dont le départ se lit.
pub fn known(tool: &str) -> bool {
    matches!(tool, "claude" | "codex" | VIBE)
}

/// L'outil demandé, dans ce projet.
#[derive(Debug, Clone)]
struct Asked {
    project: PathBuf,
    tool: String,
    account: Option<AccountRef>,
}

impl Weights {
    /// Un fichier illisible fait seulement mesurer de nouveau.
    pub fn load(paths: &Paths) -> Self {
        let kept = read_json(&file(paths)).ok().flatten().unwrap_or_default();
        Self { kept: Mutex::new(kept), ..Self::default() }
    }

    fn keep(&self, paths: &Paths, key: String, one: Kept) {
        let mut kept = lock(&self.kept);
        kept.insert(key, one);
        let saved = create_private_dir(&paths.state());
        if let Err(error) = saved.and_then(|()| write_json(&file(paths), &*kept)) {
            tracing::warn!(%error, "the starting weights could not be saved");
        }
    }
}

impl Asked {
    async fn new(app: &App, project: &str, tool: &str, account: Option<&str>) -> ApiResult<Self> {
        let project = app.project_path(project).await?;
        let kind = match tool {
            "claude" => SessionKind::Claude,
            "codex" => SessionKind::Codex,
            id if crate::assistants::entry(id).is_some() => SessionKind::Assistant,
            _ => return Err(ApiError::invalid("unknown_tool", "unknown tool")),
        };
        let account = app.session_account(kind, account)?;
        Ok(Self { project, tool: tool.to_owned(), account })
    }

    fn key(&self) -> String {
        let account = self.account.as_ref().map_or("", |account| &account.id);
        format!("{}|{}|{account}", self.project.display(), self.tool)
    }

    fn empty(&self, state: WeightState) -> Weight {
        Weight {
            tool: self.tool.clone(),
            account_id: self.account.as_ref().map(|account| account.id.clone()),
            state,
            total: None,
            first: None,
            sessions: None,
            measured_at_ms: None,
            parts: Vec::new(),
        }
    }

    fn read(&self, app: &App) -> Weight {
        if !known(&self.tool) {
            return self.empty(WeightState::Unavailable);
        }
        let key = self.key();
        let kept = lock(&app.weights.kept).get(&key).map(|kept| kept.weight.clone());
        let mut weight = kept.unwrap_or_else(|| self.empty(WeightState::Missing));
        let cut = cuts::of_project(&app.paths, &self.project, &self.tool);
        apply(&mut weight, &cut, None);
        if weight.measured_at_ms.is_some_and(|at| at < cut.changed_at_ms) {
            // Une coupure a changé depuis : le détail reste juste, la somme ne l'est plus.
            weight.total = None;
            weight.state = WeightState::Missing;
        }
        if lock(&app.weights.busy).contains(&key) {
            weight.state = WeightState::Measuring;
        }
        weight
    }

    /// Lance l'outil sans lui écrire, avec ce que Merja lui passe à l'ouverture d'une session.
    async fn reading(&self, app: &App, cut: &Cut) -> Option<Reading> {
        let environment = self.account.as_ref().and_then(AccountRef::environment);
        match self.tool.as_str() {
            "claude" => {
                upkeep::ready(app, SessionKind::Claude, None).ok()?;
                let program = tools::find(ToolId::Claude, &app.paths.home)?.path;
                let mut settings = json!({});
                cut.claude(&mut settings);
                let team = crate::team::server(&app.paths, "").for_claude();
                let args = ["--settings", &settings.to_string(), "--mcp-config", &team];
                let (usage, servers) =
                    commands::context(&program, &self.project, environment, &args).await?;
                read::claude(&usage, &servers)
            }
            "codex" => {
                upkeep::ready(app, SessionKind::Codex, None).ok()?;
                let program = tools::find(ToolId::Codex, &app.paths.home)?.path;
                let mut args = vec!["debug".to_owned(), "prompt-input".to_owned()];
                args.extend(crate::team::server(&app.paths, "").for_codex());
                let home = self.config_dir(&app.paths);
                args.extend(cut.codex(&home));
                let line = launch::program(&launch::login_shell(), &program, &args);
                let (first, rest) = line.split_first()?;
                let mut command = run::command(first);
                command.args(rest).current_dir(&self.project).envs(environment);
                run::forget_ai_session(&mut command);
                let output = run::capture(&mut command, LIMIT).await.ok()?;
                // Le shell de connexion a pu écrire avant.
                let start = output.stdout.iter().position(|byte| *byte == b'[')?;
                let prompt: Value = serde_json::from_slice(&output.stdout[start..]).ok()?;
                read::codex(&prompt, &cuts::codex_servers(&home))
            }
            VIBE => {
                let (home, project) =
                    (crate::effort::vibe_dir(&app.paths.home), self.project.clone());
                tokio::task::spawn_blocking(move || read::vibe(&home, &project)).await.ok()?
            }
            _ => None,
        }
    }

    fn config_dir(&self, paths: &Paths) -> PathBuf {
        let own = self.account.as_ref().map(|account| account.config_dir.clone());
        own.unwrap_or_else(|| default_dir(ToolId::Codex, &paths.home))
    }

    async fn past(&self, since_ms: i64) -> Option<Past> {
        let (account, project) = (self.account.clone()?, self.project.clone());
        tokio::task::spawn_blocking(move || journal::past(&account, &project, since_ms)).await.ok()
    }

    async fn measure(&self, app: &App) {
        let cut = cuts::of_project(&app.paths, &self.project, &self.tool);
        let (reading, past) = tokio::join!(self.reading(app, &cut), self.past(cut.changed_at_ms));
        let key = self.key();
        let Some(reading) = reading else {
            // Ce qui était connu reste, sauf si rien ne l'était.
            let missing =
                if self.tool == VIBE { WeightState::NeedsSession } else { WeightState::Missing };
            let known = lock(&app.weights.kept).contains_key(&key);
            if !known {
                let first = past.as_ref().and_then(|past| past.first);
                let weight = Weight { first, ..self.empty(missing) };
                app.weights.keep(&app.paths, key, Kept { weight, gap: None });
            }
            return;
        };
        let (before, usual) = {
            let kept = lock(&app.weights.kept);
            let before = kept.get(&key).cloned();
            // À défaut d'une session dans ce projet, l'écart constaté dans un autre.
            let end = key.rsplit_once('|').map_or("", |(start, _)| start);
            let end = &key[end.rfind('|').unwrap_or(0)..];
            let other =
                kept.iter().filter(|(one, _)| one.ends_with(end)).find_map(|(_, one)| one.gap);
            (before.clone().map(|one| one.weight), before.and_then(|one| one.gap).or(other))
        };
        let mut reading = reading;
        let least = past.as_ref().and_then(|past| past.least);
        let gap = settle(&mut reading, least, usual, &cut);
        let mut weight = Weight {
            total: reading.total,
            first: past.as_ref().and_then(|past| past.first).or(reading.first),
            sessions: past.as_ref().map(|past| past.sessions),
            measured_at_ms: Some(now_ms()),
            parts: reading.parts,
            ..self.empty(WeightState::Ready)
        };
        if let Some(past) = &past {
            judge(&mut weight.parts, past);
        }
        apply(&mut weight, &cut, before.as_ref());
        app.weights.keep(&app.paths, key, Kept { weight, gap });
    }
}

/// Cale la mesure sur le départ des vraies sessions. `least` : leur première réponse, sans autre
/// coupure depuis ; `usual` : l'écart déjà constaté. Rend l'écart à retenir.
fn settle(reading: &mut Reading, least: Option<u64>, usual: Option<u64>, cut: &Cut) -> Option<u64> {
    let read = reading.total?.tokens;
    if let Some(at) = reading.at_ms {
        // Lu dans une session passée : ce qui a été coupé depuis y pesait encore.
        if at < cut.changed_at_ms {
            let skills = reading.parts.iter().filter(|part| part.kind == WeightKind::Skills);
            let off =
                skills.flat_map(|part| &part.items).filter(|one| cut.skills.contains(&one.name));
            let tokens = off.filter_map(|one| one.amount).map(|amount| amount.tokens).sum();
            reading.total = Some(read::estimated(read.saturating_sub(tokens)));
            for part in reading.parts.iter_mut().filter(|part| part.kind == WeightKind::Skills) {
                let left = part.amount.map(|amount| amount.tokens.saturating_sub(tokens));
                part.amount = left.map(read::estimated);
            }
        }
        return None;
    }
    // Au-delà du double, c'est le premier message qui était long, pas le départ.
    let seen = least.and_then(|least| least.checked_sub(read)).filter(|gap| *gap <= read);
    let gap = seen.or(usual);
    let more = gap.unwrap_or(0);
    let amount = if seen.is_some() { read::measured } else { read::estimated };
    reading.total = Some(amount(read + more));
    if more > 0 {
        for part in reading.parts.iter_mut().filter(|part| part.kind == WeightKind::Other) {
            let tokens = part.amount.map_or(0, |amount| amount.tokens);
            part.amount = Some(read::estimated(tokens + more));
        }
    }
    gap
}

/// Combien de sessions s'en sont servies, et le conseil qui en découle.
fn judge(parts: &mut [WeightPart], past: &Past) {
    for part in parts {
        for item in &mut part.items {
            let used = match part.kind {
                WeightKind::Mcp => past.servers.get(&journal::called(&item.name)),
                WeightKind::Skills => past.skills.get(&item.name),
                _ => continue,
            };
            let used = used.copied().unwrap_or(0);
            item.used = (past.sessions > 0).then_some(used);
            let heavy = item.amount.is_some_and(|amount| amount.tokens >= WORTH_TOKENS);
            let enough = past.sessions >= ENOUGH_SESSIONS;
            if item.can_cut && item.advice.is_none() && used == 0 && enough && heavy {
                item.advice = Some(WeightAdvice::NeverUsed);
            }
        }
    }
}

/// Marque ce qui est coupé. Un élément coupé n'est plus dans la mesure : il y revient avec le poids
/// qu'il avait dans `before`.
fn apply(weight: &mut Weight, cut: &Cut, before: Option<&Weight>) {
    for (kind, names) in [(WeightKind::Mcp, &cut.mcp), (WeightKind::Skills, &cut.skills)] {
        if weight.parts.iter().all(|part| part.kind != kind) {
            if names.is_empty() {
                continue;
            }
            weight.parts.push(WeightPart { kind, amount: None, items: Vec::new() });
        }
        for part in weight.parts.iter_mut().filter(|part| part.kind == kind) {
            for item in &mut part.items {
                item.off = names.contains(&item.name);
            }
            let known: BTreeSet<String> = part.items.iter().map(|one| one.name.clone()).collect();
            for name in names.difference(&known) {
                let old = before
                    .into_iter()
                    .flat_map(|before| &before.parts)
                    .filter(|part| part.kind == kind)
                    .flat_map(|part| &part.items)
                    .find(|item| item.name == *name);
                let fresh = || WeightItem { can_cut: true, ..read::item(name, None) };
                let item = old.cloned().unwrap_or_else(fresh);
                part.items.push(WeightItem { off: true, advice: None, ..item });
            }
            let tokens = |item: &WeightItem| item.amount.map_or(0, |amount| amount.tokens);
            part.items.sort_by(|a, b| tokens(b).cmp(&tokens(a)).then(a.name.cmp(&b.name)));
        }
    }
}

pub async fn get(app: &App, id: &str, tool: &str, account: Option<&str>) -> ApiResult<Weight> {
    Ok(Asked::new(app, id, tool, account).await?.read(app))
}

/// Mesure en fond. L'événement `projects` en annonce la fin.
pub async fn measure(
    app: &Arc<App>,
    id: &str,
    tool: &str,
    account: Option<&str>,
) -> ApiResult<Weight> {
    let asked = Asked::new(app, id, tool, account).await?;
    start(app, id, &asked);
    Ok(asked.read(app))
}

fn start(app: &Arc<App>, id: &str, asked: &Asked) {
    let key = asked.key();
    if !known(&asked.tool) || !lock(&app.weights.busy).insert(key.clone()) {
        return;
    }
    let (app, asked, id) = (Arc::clone(app), asked.clone(), id.to_owned());
    tokio::spawn(async move {
        let changed = || cuts::of_project(&app.paths, &asked.project, &asked.tool).changed_at_ms;
        loop {
            let before = changed();
            asked.measure(&app).await;
            lock(&app.weights.busy).remove(&key);
            // Une coupure changée pendant la mesure n'y est pas.
            if changed() == before || !lock(&app.weights.busy).insert(key.clone()) {
                break;
            }
        }
        app.events.changed(Topic::Projects, Some(id));
    });
}

fn names(names: &[String]) -> ApiResult<BTreeSet<String>> {
    let good = |name: &String| {
        !name.trim().is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control)
    };
    if names.len() > MAX_NAMES || !names.iter().all(good) {
        return Err(ApiError::invalid("invalid_name", "a name is empty, too long or malformed"));
    }
    Ok(names.iter().cloned().collect())
}

/// Coupe, ou rétablit, puis mesure de nouveau.
pub async fn cut(app: &Arc<App>, id: &str, wanted: SetCuts) -> ApiResult<Weight> {
    let asked = Asked::new(app, id, &wanted.tool, wanted.account_id.as_deref()).await?;
    let (mut mcp, skills) = (names(&wanted.mcp)?, names(&wanted.skills)?);
    if asked.tool == "codex" {
        let declared = cuts::codex_servers(&asked.config_dir(&app.paths));
        mcp.retain(|name| declared.contains(name));
    }
    let cut = Cut { mcp, skills, changed_at_ms: now_ms() };
    let refused = !known(&asked.tool)
        || cut.mcp.contains(crate::team::SERVER)
        // Chez Vibe un serveur ne pèse que son nom : le couper ne ferait que priver l'outil.
        || (asked.tool == VIBE && !cut.mcp.is_empty());
    if refused {
        return Err(ApiError::invalid("cannot_cut", "this cannot be turned off for this tool"));
    }
    let _one = app.weights.cutting.lock().await;
    cuts::set(&app.paths, &asked.project, &asked.tool, cut)
        .map_err(|error| ApiError::internal("the choice could not be saved", error))?;
    start(app, id, &asked);
    Ok(asked.read(app))
}
