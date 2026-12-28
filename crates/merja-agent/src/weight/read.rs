//! Ce que chaque outil dit de son départ, rangé par parties.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use merja_protocol::weight::{
    FirstReply, WeightAdvice, WeightAmount, WeightItem, WeightKind, WeightPart, WeightSource,
};
use serde_json::Value;

use super::journal::called;
use crate::team;
use crate::usage::{known, locate};
use crate::util::to_ms;

/// Octets par token, faute de mieux. **Mesuré** sur le départ de Codex.
const BYTES_PER_TOKEN: usize = 4;
/// **Mesuré** avec Vibe 3.2.9.
const VIBE_CHARS_PER_10_TOKENS: u64 = 42;
const MAX_BYTES: u64 = 16 << 20;
/// Sessions de Vibe examinées pour trouver la dernière du projet.
const MAX_SESSIONS: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub total: Option<WeightAmount>,
    pub parts: Vec<WeightPart>,
    /// Seulement pour un outil dont le départ se lit dans une session passée.
    pub first: Option<FirstReply>,
    /// Date de cette session.
    pub at_ms: Option<i64>,
}

pub(super) fn measured(tokens: u64) -> WeightAmount {
    WeightAmount { tokens, source: WeightSource::Measured }
}

pub(super) fn estimated(tokens: u64) -> WeightAmount {
    WeightAmount { tokens, source: WeightSource::Estimated }
}

fn by_length(bytes: usize) -> WeightAmount {
    estimated((bytes / BYTES_PER_TOKEN) as u64)
}

pub(super) fn item(name: &str, amount: Option<WeightAmount>) -> WeightItem {
    WeightItem {
        name: name.to_owned(),
        amount,
        path: None,
        off: false,
        can_cut: false,
        used: None,
        advice: None,
    }
}

fn sum(items: &[WeightItem]) -> Option<WeightAmount> {
    let amounts: Vec<WeightAmount> = items.iter().filter_map(|item| item.amount).collect();
    let tokens = amounts.iter().map(|amount| amount.tokens).sum();
    let guessed = amounts.iter().any(|amount| amount.source == WeightSource::Estimated);
    (!amounts.is_empty()).then(|| if guessed { estimated(tokens) } else { measured(tokens) })
}

fn part(kind: WeightKind, amount: Option<WeightAmount>, items: Vec<WeightItem>) -> WeightPart {
    WeightPart { kind, amount, items }
}

/// `usage` : réponse de Claude Code à `get_context_usage`. `listed` : ses serveurs, et s'ils sont
/// encore à connecter.
pub fn claude(usage: &Value, listed: &[(String, bool)]) -> Option<Reading> {
    let total = usage["totalTokens"].as_u64()?;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    // Un connecteur paraît tantôt sous son nom, tantôt sous celui que portent ses outils. Seul le
    // premier permet de le couper.
    let named = |value: &Value| {
        let name = value["serverName"].as_str()?;
        let own = listed.iter().find(|(own, _)| own == name || called(own) == called(name));
        Some(own.map_or(name, |(own, _)| own).to_owned())
    };
    let of = |ids: &[&str]| -> u64 {
        let all = usage["categories"].as_array().into_iter().flatten();
        let own = all.filter(|one| one["kind"] == "used");
        let named = own.filter(|one| one["id"].as_str().is_some_and(|id| ids.contains(&id)));
        named.filter_map(|one| one["tokens"].as_u64()).sum()
    };

    // Un outil différé ne pèse que son nom, compté par Claude Code avec les messages.
    let mut servers: BTreeMap<String, (u64, usize)> = BTreeMap::new();
    for tool in list(&usage["mcpTools"]) {
        let Some(server) = named(&tool) else { continue };
        let entry = servers.entry(server).or_default();
        if tool["isLoaded"] == true {
            entry.0 += tool["tokens"].as_u64().unwrap_or(0);
        } else {
            entry.1 += tool["name"].as_str().map_or(0, |name| name.len() + 1);
        }
    }
    for one in list(&usage["mcpInstructions"]) {
        let Some(server) = named(&one) else { continue };
        servers.entry(server).or_default().0 += one["tokens"].as_u64().unwrap_or(0);
    }
    let names: usize = servers.values().map(|(_, names)| names).sum();
    let mut mcp: Vec<WeightItem> = servers
        .into_iter()
        .map(|(name, (tokens, names))| {
            let amount = match names {
                0 => measured(tokens),
                _ => estimated(tokens + by_length(names).tokens),
            };
            let can_cut = name != team::SERVER;
            WeightItem { can_cut, ..item(&name, Some(amount)) }
        })
        .collect();
    let late = listed.iter().filter(|(_, pending)| *pending).map(|(name, _)| name);
    let late = late.filter(|name| mcp.iter().all(|one| one.name != **name));
    let late: Vec<WeightItem> =
        late.map(|name| WeightItem { can_cut: true, ..item(name, None) }).collect();
    mcp.extend(late);

    let files = list(&usage["memoryFiles"]).into_iter().filter_map(|file| {
        let path = text(&file["path"])?;
        let name = Path::new(&path).file_name()?.to_string_lossy().into_owned();
        let amount = file["tokens"].as_u64().map(measured);
        Some(WeightItem { path: Some(path), ..item(&name, amount) })
    });
    let files: Vec<WeightItem> = files.collect();
    let skills = list(&usage["skills"]["skillFrontmatter"]).into_iter().filter_map(|skill| {
        // Les skills d'un plugin suivent leur plugin.
        let own = matches!(
            skill["source"].as_str(),
            Some("userSettings" | "projectSettings" | "built-in" | "syncedSkills")
        );
        let amount = skill["tokens"].as_u64().map(measured);
        let path = text(&skill["path"]).filter(|path| !path.is_empty());
        Some(WeightItem { path, can_cut: own, ..item(skill["name"].as_str()?, amount) })
    });
    let skills: Vec<WeightItem> = skills.collect();

    let told = of(&["system_prompt", "system_tools", "memory_files", "skills"]);
    let own_mcp = of(&["mcp_tools", "mcp_instructions"]);
    let rest = total.saturating_sub(told + own_mcp + by_length(names).tokens);
    let parts = vec![
        part(WeightKind::System, Some(measured(of(&["system_prompt"]))), Vec::new()),
        part(WeightKind::Tools, Some(measured(of(&["system_tools"]))), Vec::new()),
        part(WeightKind::Instructions, Some(measured(of(&["memory_files"]))), files),
        part(WeightKind::Skills, Some(measured(of(&["skills"]))), skills),
        part(WeightKind::Mcp, sum(&mcp), mcp),
        part(WeightKind::Other, Some(measured(rest)), Vec::new()),
    ];
    Some(Reading { total: Some(measured(total)), parts, ..Reading::default() })
}

/// `- nom: suite`
fn listed(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("- ")?.split_once(": ").filter(|(name, _)| !name.contains([' ', '`']))
}

/// Les skills du texte de départ de Codex. Une même skill y paraît une fois par dossier.
fn codex_skills(text: &str) -> Vec<WeightItem> {
    let roots: BTreeMap<&str, &str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("- `")?.strip_suffix('`')?.split_once("` = `"))
        .collect();
    let mut found: Vec<WeightItem> = Vec::new();
    let mut lengths: Vec<usize> = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = listed(line) else { continue };
        let Some((_, file)) = rest.rsplit_once("(file: ") else { continue };
        let file = file.trim_end_matches(')');
        let path = file
            .split_once('/')
            .and_then(|(root, end)| Some(format!("{}/{end}", roots.get(root)?)))
            .unwrap_or_else(|| file.to_owned());
        if let Some(at) = found.iter().position(|one| one.name == name) {
            lengths[at] += line.len() + 1;
            found[at].advice = Some(WeightAdvice::Duplicate);
            continue;
        }
        lengths.push(line.len() + 1);
        found.push(WeightItem { path: Some(path), can_cut: true, ..item(name, None) });
    }
    for (one, length) in found.iter_mut().zip(lengths) {
        one.amount = Some(by_length(length));
    }
    found
}

/// Texte de départ rendu par `codex debug prompt-input`. `declared` : serveurs qui peuvent être coupés.
pub fn codex(prompt: &Value, declared: &BTreeSet<String>) -> Option<Reading> {
    let messages = prompt.as_array()?;
    let (mut system, mut other, mut skills_length, mut instructions) = (0, 0, 0, 0);
    let (mut tools, mut skills) = (Vec::new(), Vec::new());
    let mut servers: BTreeMap<String, usize> = BTreeMap::new();
    let server = |name: &str| {
        let name = name.strip_prefix("mcp__")?.split("__").next()?;
        (!name.is_empty()).then(|| name.to_owned())
    };
    for message in messages {
        for tool in message["tools"].as_array().into_iter().flatten() {
            let (name, length) = (tool["name"].as_str().unwrap_or("?"), tool.to_string().len());
            match server(name) {
                Some(server) => *servers.entry(server).or_default() += length,
                None => tools.push(item(name, Some(by_length(length)))),
            }
        }
        for content in message["content"].as_array().into_iter().flatten() {
            let text = content["text"].as_str().unwrap_or_default();
            if text.starts_with("<skills_instructions>") {
                skills_length += text.len();
                skills.extend(codex_skills(text));
            } else if text.starts_with("<tools>") {
                for line in text.lines() {
                    match listed(line).and_then(|(name, _)| server(name)) {
                        Some(server) => *servers.entry(server).or_default() += line.len() + 1,
                        None => system += line.len() + 1,
                    }
                }
            } else if text.contains("AGENTS.md instructions") {
                instructions += text.len();
            } else if message["role"] == "user" {
                other += text.len();
            } else {
                system += text.len();
            }
        }
    }
    let mcp: Vec<WeightItem> = servers
        .into_iter()
        .map(|(name, length)| {
            let can_cut = declared.contains(&name);
            WeightItem { can_cut, ..item(&name, Some(by_length(length))) }
        })
        .collect();
    let parts = vec![
        part(WeightKind::System, Some(by_length(system)), Vec::new()),
        part(WeightKind::Tools, sum(&tools), tools),
        part(WeightKind::Instructions, Some(by_length(instructions)), Vec::new()),
        part(WeightKind::Skills, Some(by_length(skills_length)), skills),
        part(WeightKind::Mcp, sum(&mcp).or(Some(estimated(0))), mcp),
        part(WeightKind::Other, Some(by_length(other)), Vec::new()),
    ];
    let total = parts.iter().filter_map(|part| part.amount).map(|amount| amount.tokens).sum();
    Some(Reading { total: Some(estimated(total)), parts, ..Reading::default() })
}

fn small_json(path: &Path) -> Option<Value> {
    let data = std::fs::metadata(path).ok().filter(|data| data.len() <= MAX_BYTES)?;
    data.is_file().then(|| serde_json::from_slice(&std::fs::read(path).ok()?).ok())?
}

/// La dernière session de Vibe dans ce projet : il ne dit rien de son départ avant d'avoir répondu.
pub fn vibe(home: &Path, project: &Path) -> Option<Reading> {
    let root = home.join("logs/session/unified");
    let changed = |path: &Path| path.metadata().and_then(|data| data.modified()).ok();
    let mut recent: Vec<_> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|entry| Some((changed(&entry.path().join("meta.json"))?, entry.path())))
        .collect();
    recent.sort_by(|a, b| b.cmp(a));
    let projects = [project.to_path_buf()];
    let known = known(&projects);
    recent.into_iter().take(MAX_SESSIONS).find_map(|(at, dir)| {
        let meta = small_json(&dir.join("meta.json"))?;
        let cwd = PathBuf::from(meta["environment"]["working_directory"].as_str()?);
        locate(&known, &cwd)?;
        let lengths = small_json(&dir.join("context-breakdown.json"))?;
        let of = |key: &str| lengths[key].as_u64().unwrap_or(0);
        let (system, tools) = (of("system"), of("tools"));
        let all = system + tools + of("skills") + of("conversation");
        // Le contexte compté par Vibe donne la valeur d'un caractère. Il ne l'écrit qu'après coup.
        let counted = meta["context_tokens"].as_u64().filter(|tokens| *tokens > 0);
        let context = counted.unwrap_or(all * 10 / VIBE_CHARS_PER_10_TOKENS);
        if all == 0 || system == 0 {
            return None;
        }
        let worth = |length: u64| estimated(length.saturating_mul(context) / all);
        let skills = vibe_skills(&dir).into_iter().map(|(name, path, length)| WeightItem {
            path: Some(path),
            can_cut: true,
            ..item(&name, Some(worth(length)))
        });
        let skills: Vec<WeightItem> = skills.collect();
        let in_skills = sum(&skills).map_or(0, |amount| amount.tokens) + worth(of("skills")).tokens;
        let system = worth(system).tokens;
        let parts = vec![
            part(WeightKind::System, Some(estimated(system.saturating_sub(in_skills))), Vec::new()),
            part(WeightKind::Tools, Some(worth(tools)), Vec::new()),
            part(WeightKind::Skills, Some(estimated(in_skills)), skills),
        ];
        let total = system + worth(tools).tokens + worth(of("skills")).tokens;
        // Une seule demande : son entrée est le contexte de la première réponse.
        let once = meta["token_usage"]["input_tokens"].as_u64();
        let once = once.filter(|input| *input > 0 && *input <= context);
        let first = once.map(|tokens| FirstReply { tokens, at_ms: to_ms(at) });
        Some(Reading { total: Some(estimated(total)), parts, first, at_ms: Some(to_ms(at)) })
    })
}

/// Nom, chemin et longueur de chaque skill du catalogue donné au modèle.
fn vibe_skills(dir: &Path) -> Vec<(String, String, u64)> {
    let chunks = std::fs::read_dir(dir.join("chunks")).into_iter().flatten().flatten();
    let catalog = chunks.filter_map(|entry| small_json(&entry.path())).find_map(|chunk| {
        let skills = chunk.get(0)?.get("skills")?.as_array()?;
        let read = skills.iter().filter_map(|skill| {
            let text = |key: &str| skill[key].as_str().unwrap_or_default().to_owned();
            let (name, path) = (text("name"), text("path"));
            let length = name.len() + path.len() + text("description").chars().count();
            (!name.is_empty()).then_some((name, path, length as u64))
        });
        Some(read.collect())
    });
    catalog.unwrap_or_default()
}
