//! Ce que les sessions passées d'un projet disent : le contexte réel de la première réponse, et
//! combien se sont servies de chaque serveur ou de chaque skill.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use merja_protocol::tools::ToolId;
use merja_protocol::weight::FirstReply;
use serde_json::Value;

use crate::accounts::AccountRef;
use crate::usage::{journals, known, locate, next_line};
use crate::util::{now_ms, to_ms};

const DAYS_MS: i64 = 30 * 24 * 3_600_000;
/// Les plus récentes suffisent à juger.
const MAX_SESSIONS: usize = 100;
/// Au-delà, les consignes ont pu changer.
const RECENT: usize = 5;
/// Lignes lues pour connaître le dossier d'une session.
const HEAD: usize = 40;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Past {
    pub first: Option<FirstReply>,
    /// Le plus petit départ des dernières sessions : un long premier message n'est pas du départ.
    pub least: Option<u64>,
    pub sessions: u32,
    /// Sessions qui ont appelé ce serveur, sous le nom que porte l'outil appelé.
    pub servers: BTreeMap<String, u32>,
    pub skills: BTreeMap<String, u32>,
}

/// Le nom d'un serveur tel qu'il paraît dans `mcp__serveur__outil`.
pub fn called(server: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' };
    server.chars().map(plain).collect()
}

#[derive(Default)]
struct One {
    first: Option<FirstReply>,
    servers: BTreeSet<String>,
    skills: BTreeSet<String>,
}

fn lines(path: &Path, mut each: impl FnMut(&str) -> bool) {
    let Ok(file) = File::open(path) else { return };
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = Vec::new();
    while let Ok(Some((_, true))) = next_line(&mut reader, &mut line) {
        if std::str::from_utf8(&line).is_ok_and(|text| !each(text)) {
            return;
        }
    }
}

fn folder(path: &Path) -> Option<PathBuf> {
    let (mut found, mut seen) = (None, 0);
    lines(path, |text| {
        seen += 1;
        if text.contains("\"cwd\"")
            && let Ok(line) = serde_json::from_str::<Value>(text)
        {
            let cwd = line["cwd"].as_str().or_else(|| line["payload"]["cwd"].as_str());
            found = cwd.map(PathBuf::from);
        }
        found.is_none() && seen < HEAD
    });
    found
}

/// Les noms entre `start` et `end`, dans un texte où les guillemets peuvent être échappés.
fn between<'a>(text: &'a str, start: &'a str, end: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(start).skip(1).filter_map(move |rest| {
        let name = rest.split_once(end)?.0;
        (!name.is_empty() && name.len() <= 100 && !name.contains(['"', ' ', '\\'])).then_some(name)
    })
}

/// Une ligne de Claude Code.
fn claude(one: &mut One, text: &str) {
    if text.contains("\"tool_use\"") {
        one.servers.extend(between(text, "mcp__", "__").map(str::to_owned));
        if text.contains("\"Skill\"") {
            one.skills.extend(between(text, "\"skill\":\"", "\"").map(str::to_owned));
        }
    }
    // Une skill se lance aussi en tapant son nom.
    one.skills.extend(between(text, "<command-name>/", "</command-name>").map(str::to_owned));
    if one.first.is_some() || !text.contains("\"assistant\"") || !text.contains("\"usage\"") {
        return;
    }
    let Ok(line) = serde_json::from_str::<Value>(text) else { return };
    if line["type"] != "assistant" || line["isSidechain"] == true {
        return;
    }
    let usage = &line["message"]["usage"];
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    let tokens = count("input_tokens")
        + count("cache_read_input_tokens")
        + count("cache_creation_input_tokens");
    let at: Option<jiff::Timestamp> = line["timestamp"].as_str().and_then(|at| at.parse().ok());
    if let Some(at) = at.filter(|_| tokens > 0) {
        one.first = Some(FirstReply { tokens, at_ms: at.as_millisecond() });
    }
}

/// Une ligne de Codex.
fn codex(one: &mut One, text: &str) {
    if text.contains("_call") {
        one.servers.extend(between(text, "mcp__", "__").map(str::to_owned));
        one.servers.extend(between(text, "\"server\":\"", "\"").map(str::to_owned));
        // Se servir d'une skill, c'est lire son `SKILL.md`.
        for head in
            text.split("/SKILL.md").collect::<Vec<_>>().split_last().map_or(&[][..], |x| x.1)
        {
            let name = head.rsplit('/').next().unwrap_or_default();
            if !name.is_empty() && name.len() <= 100 {
                one.skills.insert(name.to_owned());
            }
        }
    }
    if one.first.is_some() || !text.contains("\"token_count\"") {
        return;
    }
    let Ok(line) = serde_json::from_str::<Value>(text) else { return };
    let tokens = line["payload"]["info"]["last_token_usage"]["input_tokens"].as_u64();
    let at: Option<jiff::Timestamp> = line["timestamp"].as_str().and_then(|at| at.parse().ok());
    if let Some((tokens, at)) = tokens.filter(|tokens| *tokens > 0).zip(at) {
        one.first = Some(FirstReply { tokens, at_ms: at.as_millisecond() });
    }
}

/// Les sessions de ce compte dans ce projet, sur 30 jours. `since_ms` : avant, leur départ n'était
/// pas le même. Synchrone et long : à part.
#[must_use]
pub fn past(account: &AccountRef, project: &Path, since_ms: i64) -> Past {
    let projects = [project.to_path_buf()];
    let known = known(&projects);
    let oldest = now_ms() - DAYS_MS;
    let changed = |path: &Path| path.metadata().and_then(|data| data.modified()).ok();
    let mut recent: Vec<(SystemTime, PathBuf)> = journals(account)
        .into_iter()
        // Les sous-agents ont leur propre départ.
        .filter(|path| !path.components().any(|part| part.as_os_str() == "subagents"))
        .filter_map(|path| Some((changed(&path)?, path)))
        .filter(|(at, _)| to_ms(*at) >= oldest)
        .collect();
    recent.sort_by(|a, b| b.cmp(a));
    let own = recent
        .into_iter()
        .filter(|(_, path)| folder(path).is_some_and(|cwd| locate(&known, &cwd).is_some()))
        .take(MAX_SESSIONS);
    let mut past = Past::default();
    let mut starts: Vec<FirstReply> = Vec::new();
    for (_, path) in own {
        let mut one = One::default();
        lines(&path, |text| {
            match account.tool {
                ToolId::Claude => claude(&mut one, text),
                ToolId::Codex => codex(&mut one, text),
            }
            true
        });
        let Some(first) = one.first else { continue };
        past.sessions += 1;
        starts.push(first);
        for name in one.servers {
            *past.servers.entry(name).or_default() += 1;
        }
        for name in one.skills {
            *past.skills.entry(name).or_default() += 1;
        }
    }
    starts.sort_by_key(|start| std::cmp::Reverse(start.at_ms));
    past.first = starts.first().copied();
    let same = starts.iter().take(RECENT).filter(|start| start.at_ms > since_ms);
    past.least = same.map(|start| start.tokens).min();
    past
}
