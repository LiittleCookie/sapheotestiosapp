//! Conversation d'un Codex que Relay n'a pas lancé.
//!
//! Son terminal ne garde aucun journal ouvert : il passe par le service du compte, qui sait quelles
//! conversations sont chargées, mais pas quel terminal montre laquelle. Le lien n'est fait que lorsque
//! une seule réponse est possible ; sinon la session est dite ambiguë.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use relay_protocol::sessions::ChatAccess;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::{Link, SOCKET, str_of};
use crate::present::Present;

const EVERY: Duration = Duration::from_secs(2);
const LIMIT: Duration = Duration::from_secs(3);
/// Un terminal crée sa première conversation dans ce délai, sauf si un dossier est à approuver.
const OPENING_MS: i64 = 15_000;
/// L'heure de départ d'un processus est arrondie à la seconde.
const ROUNDED_MS: i64 = 1_500;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Thread {
    id: String,
    cwd: PathBuf,
    /// Conversation principale, ouverte par un terminal.
    main: bool,
    created_ms: i64,
}

/// Ce qui est connu d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tie {
    To(String),
    /// Deux conversations possibles, tant qu'un autre Codex partage le dossier.
    Lost,
}

#[derive(Debug, Default)]
struct Account {
    asked: Option<Instant>,
    /// Lues une fois : ce qu'on en garde ne change pas.
    threads: HashMap<String, Thread>,
    loaded: Vec<String>,
    /// Arrivées à la dernière lecture.
    arrived: HashSet<String>,
}

#[derive(Debug, Default)]
pub struct Loaded {
    accounts: HashMap<PathBuf, Account>,
    ties: HashMap<(u32, u64), Tie>,
}

/// Heure écrite dans un identifiant UUID de version 7.
fn created_ms(id: &str) -> Option<i64> {
    let digits: String = id.chars().filter(char::is_ascii_hexdigit).collect();
    let recent = digits.len() == 32 && digits.as_bytes()[12] == b'7';
    recent.then(|| i64::from_str_radix(&digits[..12], 16).ok())?
}

fn thread(id: &str, answer: &Value) -> Option<Thread> {
    let thread = answer.get("thread")?;
    let own = thread.get("parentThreadId").is_none_or(Value::is_null)
        && thread.get("ephemeral") != Some(&Value::Bool(true));
    let terminal = str_of(thread, "originator").is_none_or(|name| name.contains("tui"));
    Some(Thread {
        id: id.to_owned(),
        cwd: PathBuf::from(str_of(thread, "cwd")?),
        main: own && terminal,
        created_ms: created_ms(id)?,
    })
}

impl Account {
    async fn refresh(&mut self, config_dir: &Path) {
        if self.asked.is_some_and(|at| at.elapsed() < EVERY) {
            self.arrived.clear();
            return;
        }
        let first = self.asked.replace(Instant::now()).is_none();
        let Ok(Some(ids)) = timeout(LIMIT, self.read(config_dir)).await else { return };
        let before: HashSet<String> = std::mem::take(&mut self.loaded).into_iter().collect();
        self.arrived = ids.iter().filter(|id| !first && !before.contains(*id)).cloned().collect();
        self.loaded = ids;
    }

    async fn read(&mut self, config_dir: &Path) -> Option<Vec<String>> {
        let mut link = Link::open(&config_dir.join(SOCKET)).await?;
        link.greet().await.ok()?;
        let mut ids = Vec::new();
        let mut cursor = Value::Null;
        loop {
            let page = link.call("thread/loaded/list", json!({ "cursor": cursor })).await.ok()?;
            let data = page.get("data").and_then(Value::as_array).into_iter().flatten();
            ids.extend(data.filter_map(Value::as_str).map(str::to_owned));
            match page.get("nextCursor") {
                Some(next) if next.is_string() => cursor = next.clone(),
                _ => break,
            }
        }
        for id in &ids {
            if self.threads.contains_key(id) {
                continue;
            }
            let asked = json!({ "threadId": id, "includeTurns": false });
            if let Ok(answer) = link.call("thread/read", asked).await
                && let Some(thread) = thread(id, &answer)
            {
                self.threads.insert(id.clone(), thread);
            }
        }
        Some(ids)
    }
}

/// Le terminal, tel que la décision en a besoin.
struct Terminal<'a> {
    cwd: &'a Path,
    started_ms: i64,
    /// Départ des autres Codex du même dossier.
    others_ms: &'a [i64],
    /// Conversation nommée dans la ligne de commande.
    asked: Option<&'a str>,
}

/// `free` : conversations de ce dossier que rien d'autre ne tient. `arrived` : celles qui viennent
/// d'être chargées.
fn choose(
    terminal: &Terminal<'_>,
    tie: Option<&Tie>,
    free: &[&Thread],
    arrived: &HashSet<String>,
) -> Option<Tie> {
    let alone = terminal.others_ms.is_empty();
    let since = terminal.started_ms - ROUNDED_MS;
    let near = |at: i64, from: i64| (from - ROUNDED_MS..=from + OPENING_MS).contains(&at);
    match tie {
        Some(Tie::To(current)) => {
            let mut fresh: Vec<&&Thread> = free
                .iter()
                .filter(|one| arrived.contains(&one.id) && one.id != *current)
                // La première conversation d'un voisin qui démarre est la sienne.
                .filter(|one| !terminal.others_ms.iter().any(|at| near(one.created_ms, *at)))
                .collect();
            fresh.sort_by_key(|one| one.created_ms);
            match fresh.last() {
                None => Some(Tie::To(current.clone())),
                Some(last) if alone => Some(Tie::To(last.id.clone())),
                Some(_) => Some(Tie::Lost),
            }
        }
        Some(Tie::Lost) if !alone => Some(Tie::Lost),
        _ => {
            if let Some(asked) = terminal.asked
                && free.iter().any(|one| one.id == asked)
                && !free.iter().any(|one| one.created_ms >= since)
            {
                return Some(Tie::To(asked.to_owned()));
            }
            let opened: Vec<&&Thread> =
                free.iter().filter(|one| near(one.created_ms, terminal.started_ms)).collect();
            let crowded = terminal
                .others_ms
                .iter()
                .any(|at| (at - terminal.started_ms).abs() <= OPENING_MS + ROUNDED_MS);
            if let ([one], false, false) = (opened.as_slice(), crowded, alone) {
                return Some(Tie::To(one.id.clone()));
            }
            let mine: Vec<&&Thread> = free
                .iter()
                .filter(|one| one.created_ms >= since || arrived.contains(&one.id))
                .collect();
            match (mine.as_slice(), alone) {
                ([], _) => None,
                ([one], true) => Some(Tie::To(one.id.clone())),
                _ => Some(Tie::Lost),
            }
        }
    }
}

/// Complète les terminaux dont la conversation n'est pas connue. `taken` : conversations des sessions
/// que Relay a lancées.
pub async fn link(memory: &mut Loaded, terminals: &mut [&mut Present], taken: &[String]) {
    let alive: HashSet<(u32, u64)> = terminals.iter().map(|one| (one.pid, one.start)).collect();
    memory.ties.retain(|process, _| alive.contains(process));
    let mut asked = HashSet::new();
    for terminal in terminals.iter_mut() {
        let Some(dir) = terminal.config_dir.clone() else { continue };
        let account = memory.accounts.entry(dir.clone()).or_default();
        if asked.insert(dir) {
            account.refresh(terminal.config_dir.as_deref().unwrap_or(Path::new(""))).await;
        }
        let process = (terminal.pid, terminal.start);
        let held: HashSet<&String> = memory
            .ties
            .iter()
            .filter(|(other, _)| **other != process)
            .filter_map(|(_, tie)| if let Tie::To(id) = tie { Some(id) } else { None })
            .chain(taken)
            .collect();
        let free: Vec<&Thread> = account
            .loaded
            .iter()
            .filter_map(|id| account.threads.get(id))
            .filter(|one| one.main && one.cwd == terminal.cwd && !held.contains(&one.id))
            .collect();
        let known = Terminal {
            cwd: &terminal.cwd,
            started_ms: terminal.started_ms,
            others_ms: &terminal.others_ms,
            asked: terminal.asked.as_deref(),
        };
        debug_assert!(free.iter().all(|one| one.cwd == known.cwd));
        let tie = choose(&known, memory.ties.get(&process), &free, &account.arrived);
        match tie {
            Some(Tie::To(id)) => {
                terminal.conversation = Some(id.clone());
                terminal.chat = ChatAccess::Available;
                memory.ties.insert(process, Tie::To(id));
            }
            Some(Tie::Lost) => {
                terminal.chat = ChatAccess::Ambiguous;
                memory.ties.insert(process, Tie::Lost);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000_000;

    fn thread(id: &str, after_ms: i64) -> Thread {
        Thread { id: id.into(), cwd: "/p".into(), main: true, created_ms: START + after_ms }
    }

    fn terminal<'a>(others_ms: &'a [i64], asked: Option<&'a str>) -> Terminal<'a> {
        Terminal { cwd: Path::new("/p"), started_ms: START, others_ms, asked }
    }

    fn arrived(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn to(id: &str) -> Option<Tie> {
        Some(Tie::To(id.into()))
    }

    #[test]
    fn alone_it_can_only_be_the_one_it_opened() {
        let (old, own) = (thread("vieille", -90_000), thread("sienne", 2_000));
        let none = HashSet::new();
        assert_eq!(choose(&terminal(&[], None), None, &[&old], &none), None);
        assert_eq!(choose(&terminal(&[], None), None, &[&old, &own], &none), to("sienne"));
        // `/new` : l'ancienne reste chargée, la nouvelle vient d'arriver.
        let next = thread("suivante", 60_000);
        let tie = to("sienne");
        let after =
            choose(&terminal(&[], None), tie.as_ref(), &[&own, &next], &arrived(&["suivante"]));
        assert_eq!(after, to("suivante"));
        assert_eq!(choose(&terminal(&[], None), tie.as_ref(), &[&own, &next], &none), to("sienne"));
        // Vue seulement après coup, rien ne dit laquelle est affichée.
        assert_eq!(choose(&terminal(&[], None), None, &[&own, &next], &none), Some(Tie::Lost));
    }

    #[test]
    fn neighbours_are_told_apart_by_their_opening_only() {
        let hour = 3_600_000;
        let (mine, theirs) = (thread("a", 2_000), thread("b", hour + 2_000));
        let others = [START + hour];
        let none = HashSet::new();
        assert_eq!(choose(&terminal(&others, None), None, &[&mine, &theirs], &none), to("a"));
        // Le voisin ouvre la sienne : la mienne ne change pas.
        let tie = to("a");
        let seen =
            choose(&terminal(&others, None), tie.as_ref(), &[&mine, &theirs], &arrived(&["b"]));
        assert_eq!(seen, to("a"));
        // Une de plus, sans savoir de qui : aucune n'est choisie.
        let third = thread("c", 2 * hour);
        let free = [&mine, &theirs, &third];
        let seen = choose(&terminal(&others, None), tie.as_ref(), &free, &arrived(&["c"]));
        assert_eq!(seen, Some(Tie::Lost));
        // Partis au même moment, ils ne se distinguent pas.
        let close = [START + 3_000];
        let pair = [&mine, &thread("d", 4_000)];
        assert_eq!(choose(&terminal(&close, None), None, &pair, &none), Some(Tie::Lost));
    }

    #[test]
    fn a_named_conversation_is_taken_at_its_word() {
        let old = thread("vieille", -90_000);
        let none = HashSet::new();
        let named = terminal(&[], Some("vieille"));
        assert_eq!(choose(&named, None, &[&old], &none), to("vieille"));
        assert_eq!(choose(&terminal(&[], Some("absente")), None, &[&old], &none), None);
    }

    #[test]
    fn an_identifier_tells_when_it_was_made() {
        assert_eq!(created_ms("01a2b7c8-7bff-77d1-acfa-a53a23d1f92b"), Some(0x01a2_b7c8_7bff));
        assert_eq!(created_ms("ea1cec58-e162-42e4-297d-888b4b453aac"), None);
        assert_eq!(created_ms("é"), None);
    }
}
