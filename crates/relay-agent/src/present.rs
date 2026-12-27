//! Agent IA au premier plan d'un terminal, quelle que soit la façon dont il a été lancé.
//!
//! Tout vient de `/proc` et de ce que chaque outil note lui-même. Un lien entre un processus et une
//! conversation n'est rendu que s'il est certain : entre deux conversations possibles, l'agent le dit
//! et n'en choisit aucune.

use std::collections::{HashMap, HashSet};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use relay_protocol::sessions::{ChatAccess, SessionKind, WaitingKind};
use serde_json::Value;

use crate::assistants;
use crate::util::now_ms;

pub const GEMINI: &str = "gemini";
pub const VIBE: &str = "vibe";

/// Outil reconnu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Claude,
    Codex,
    /// Identifiant dans le catalogue.
    Assistant(&'static str),
}

impl Tool {
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Assistant(id) => id,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Assistant(id) => assistants::entry(id).map_or(id, |entry| entry.name.as_str()),
        }
    }

    /// Outil d'une session ouverte par Relay.
    #[must_use]
    pub fn of(kind: SessionKind, assistant: Option<&str>) -> Option<Self> {
        match kind {
            SessionKind::Shell => None,
            SessionKind::Claude => Some(Self::Claude),
            SessionKind::Codex => Some(Self::Codex),
            SessionKind::Assistant => {
                Some(Self::Assistant(assistants::entry(assistant?)?.id.as_str()))
            }
        }
    }

    /// Relay sait-il lire son journal ?
    #[must_use]
    pub fn has_journal(self) -> bool {
        matches!(self, Self::Claude | Self::Codex | Self::Assistant(GEMINI | VIBE))
    }
}

/// Ce que l'outil dit de lui-même, sans hook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doing {
    pub busy: Option<bool>,
    pub waiting: Option<WaitingKind>,
    pub since_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Present {
    pub pid: u32,
    /// Départ du processus : un numéro peut être réutilisé.
    pub start: u64,
    pub tool: Tool,
    pub config_dir: Option<PathBuf>,
    pub cwd: PathBuf,
    pub conversation: Option<String>,
    pub journal: Option<PathBuf>,
    pub chat: ChatAccess,
    pub doing: Doing,
    pub started_ms: i64,
    /// Départ des autres processus du même outil dans ce dossier, quand le lien en dépend.
    pub others_ms: Vec<i64>,
    /// Conversation que la ligne de commande demande de reprendre.
    pub asked: Option<String>,
}

impl Present {
    /// Même processus ?
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        (self.pid, self.start) == (other.pid, other.start)
    }
}

#[derive(Debug, Clone, Copy)]
struct Process {
    parent: u32,
    group: u32,
    /// Groupe au premier plan de son terminal.
    foreground: i64,
    start: u64,
}

/// Les processus à un instant, lus une fois pour toutes les sessions.
#[derive(Debug, Default)]
pub struct Table {
    processes: HashMap<u32, Process>,
    children: HashMap<u32, Vec<u32>>,
}

impl Table {
    #[must_use]
    pub fn read() -> Self {
        let mut table = Self::default();
        let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        for pid in entries.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()) {
            if let Some(process) = process(pid) {
                table.children.entry(process.parent).or_default().push(pid);
                table.processes.insert(pid, process);
            }
        }
        table
    }

    /// `root` et ses descendants, du plus proche au plus lointain.
    fn under(&self, root: u32) -> Vec<u32> {
        let (mut found, mut seen) = (vec![root], HashSet::from([root]));
        let mut index = 0;
        while let Some(pid) = found.get(index) {
            let mut next = self.children.get(pid).cloned().unwrap_or_default();
            next.sort_unstable();
            found.extend(next.into_iter().filter(|child| seen.insert(*child)));
            index += 1;
        }
        found
    }

    /// Tous les outils ouverts par l'utilisateur dont le lien dépend du voisinage. Un programme qui se
    /// relance lui-même ne compte qu'une fois.
    fn crowd(&self) -> Vec<(u32, u64, Tool, PathBuf)> {
        let tool = |pid: u32| {
            let words = words(pid)?;
            // Sans conversation à l'écran, `gemini -p` écrit quand même un journal dans ce dossier.
            let found = recognized(&words).or_else(|| {
                launched(&words).filter(|(tool, rest)| headless(*tool, rest)).map(|(tool, _)| tool)
            });
            found.filter(|tool| matches!(tool, Tool::Codex | Tool::Assistant(GEMINI)))
        };
        let mut found = Vec::new();
        for (pid, process) in &self.processes {
            let Some(own) = tool(*pid).filter(|own| tool(process.parent) != Some(*own)) else {
                continue;
            };
            if let Ok(cwd) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                found.push((*pid, process.start, own, cwd));
            }
        }
        found
    }

    /// Le processus qui tient le terminal parti de `root`, si c'est un outil reconnu.
    #[must_use]
    pub fn holder(&self, root: u32) -> Option<(u32, u64)> {
        self.front(root).map(|(pid, process, ..)| (pid, process.start))
    }

    /// Outil au premier plan du terminal parti de `root`.
    fn front(&self, root: u32) -> Option<(u32, Process, Tool, Vec<Vec<u8>>)> {
        let front = self.processes.get(&root)?.foreground;
        self.under(root).into_iter().find_map(|pid| {
            let process = *self.processes.get(&pid)?;
            // Suspendu ou lancé à l'arrière-plan, il ne reçoit pas ce qui est tapé.
            if i64::from(process.group) != front {
                return None;
            }
            let words = words(pid)?;
            Some((pid, process, recognized(&words)?, words))
        })
    }
}

fn process(pid: u32) -> Option<Process> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Le nom du programme est entre parenthèses et peut lui-même en contenir.
    let fields: Vec<&str> = stat.rsplit_once(") ")?.1.split(' ').collect();
    Some(Process {
        parent: fields.get(1)?.parse().ok()?,
        group: fields.get(2)?.parse().ok()?,
        foreground: fields.get(5)?.parse().ok()?,
        start: fields.get(19)?.parse().ok()?,
    })
}

fn words(pid: u32) -> Option<Vec<Vec<u8>>> {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let line = line.strip_suffix(b"\0").unwrap_or(&line);
    Some(line.split(|byte| *byte == 0).map(<[u8]>::to_vec).collect())
}

/// Le temps que Vibe met à revenir à la conversation demandée.
const RESUMING_MS: i64 = 20_000;
/// Commandes d'un outil qui n'ouvrent pas de conversation : connexion, réglages, services.
const ERRANDS: [&str; 34] = [
    "agents",
    "app-server",
    "apply",
    "auth",
    "cloud",
    "completion",
    "config",
    "debug",
    "doctor",
    "exec",
    "exec-server",
    "execpolicy",
    "extensions",
    "features",
    "gemma",
    "help",
    "hooks",
    "install",
    "login",
    "logout",
    "mcp",
    "mcp-server",
    "plugin",
    "plugins",
    "project",
    "remote-control",
    "review",
    "sandbox",
    "setup",
    "setup-token",
    "skills",
    "uninstall",
    "update",
    "upgrade",
];

/// L'outil que lance cette ligne de commande, et ses arguments.
fn launched(words: &[Vec<u8>]) -> Option<(Tool, Vec<&str>)> {
    // Un outil écrit en JavaScript ou en Python se présente derrière son interpréteur.
    let name = |word: &[u8]| {
        let name = word.rsplit(|byte| *byte == b'/').next().unwrap_or(word);
        String::from_utf8_lossy(name).into_owned()
    };
    let known = |name: &str| match name {
        "claude" => Some(Tool::Claude),
        "codex" => Some(Tool::Codex),
        _ => {
            let mut catalog = assistants::catalog().iter();
            let entry = catalog.find(|entry| entry.program == name)?;
            Some(Tool::Assistant(entry.id.as_str()))
        }
    };
    let first = name(words.first()?);
    let (tool, rest) = if let Some(tool) = known(&first) {
        (tool, &words[1..])
    } else {
        let interpreters = ["node", "nodejs", "bun", "deno", "python", "python3", "uv"];
        let interpreted = interpreters.contains(&first.as_str()) || first.starts_with("python3.");
        if !interpreted {
            return None;
        }
        let script = words.iter().skip(1).position(|word| !word.starts_with(b"-"))? + 1;
        (known(name(&words[script]).trim_end_matches(".js"))?, &words[script + 1..])
    };
    let rest = rest.iter().filter_map(|word| std::str::from_utf8(word).ok()).collect();
    Some((tool, rest))
}

/// Gemini lancé pour une seule réponse, sans écran.
fn headless(tool: Tool, rest: &[&str]) -> bool {
    let mut options = rest.iter().take_while(|word| **word != "--");
    tool == Tool::Assistant(GEMINI)
        && options.any(|word| matches!(*word, "-p" | "--prompt") || word.starts_with("--prompt="))
}

/// L'outil que lance cette ligne de commande, s'il y tient une conversation.
fn recognized(words: &[Vec<u8>]) -> Option<Tool> {
    let (tool, rest) = launched(words)?;
    let options = || rest.iter().take_while(|word| **word != "--");
    let brief = options().any(|word| {
        matches!(*word, "--version" | "--help" | "-h" | "--print")
            // Ailleurs, `-p` a un autre sens.
            || (*word == "-p" && tool != Tool::Codex)
            || (matches!(*word, "-v" | "-V"))
    });
    let errand =
        options().filter(|word| !word.starts_with('-')).take(3).any(|word| ERRANDS.contains(word));
    (!brief && !errand && !headless(tool, &rest)).then_some(tool)
}

/// Variables d'un processus. Les autres peuvent être secrètes : elles ne sont ni gardées ni montrées.
fn environment<const N: usize>(pid: u32, names: [&str; N]) -> [Option<PathBuf>; N] {
    let all = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    names.map(|name| {
        all.split(|byte| *byte == 0).find_map(|variable| {
            let value = variable.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?;
            let value = std::ffi::OsString::from_vec(value.to_vec());
            (!value.is_empty()).then(|| PathBuf::from(value))
        })
    })
}

/// Heure de départ d'un processus. `None` si l'horloge du système ne se lit pas.
fn started_at(start: u64) -> Option<SystemTime> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let boot = stat.lines().find_map(|line| line.strip_prefix("btime "))?.parse().ok()?;
    // Unité fixe de `/proc` : le centième de seconde, sur tous les Linux que Relay prend en charge.
    Some(UNIX_EPOCH + Duration::from_secs(boot) + Duration::from_millis(start * 10))
}

/// Ce que l'observation précédente a appris, pour suivre un changement de conversation.
#[derive(Debug, Default)]
pub struct Memory {
    /// Processus Gemini, avec sa conversation et celles qui existaient déjà quand il a été lié.
    gemini: HashMap<(u32, u64), Option<PathBuf>>,
}

/// Regarde qui tient chaque terminal. `roots` : session et processus de départ.
pub fn look(
    table: &Table,
    roots: &[(String, u32)],
    home: &Path,
    memory: &mut Memory,
) -> HashMap<String, Present> {
    let mut found = HashMap::new();
    // Coûteux : lu seulement si un outil en a besoin, et une fois pour toutes les sessions.
    let mut crowd = None;
    for (session, root) in roots {
        let Some((pid, process, tool, words)) = table.front(*root) else { continue };
        // Disparu entre-temps.
        let Ok(cwd) = std::fs::read_link(format!("/proc/{pid}/cwd")) else { continue };
        let mut present = Present {
            pid,
            start: process.start,
            tool,
            config_dir: None,
            cwd,
            conversation: None,
            journal: None,
            chat: if tool.has_journal() { ChatAccess::Pending } else { ChatAccess::Unsupported },
            doing: Doing::default(),
            started_ms: started_at(process.start).map_or(0, millis),
            others_ms: Vec::new(),
            asked: None,
        };
        if matches!(tool, Tool::Codex | Tool::Assistant(GEMINI)) {
            let crowd = crowd.get_or_insert_with(|| table.crowd());
            present.others_ms = crowd
                .iter()
                .filter(|one| one.0 != pid && one.2 == tool && one.3 == present.cwd)
                .map(|one| started_at(one.1).map_or(0, millis))
                .collect();
        }
        match tool {
            Tool::Claude => {
                if !claude(&mut present, home) {
                    continue;
                }
            }
            Tool::Codex => codex(&mut present, home, &table.under(pid), &words),
            Tool::Assistant(VIBE) => vibe(&mut present, home, &table.under(pid), &words),
            Tool::Assistant(GEMINI) => gemini(&mut present, home, &words, memory),
            Tool::Assistant(_) => {}
        }
        found.insert(session.clone(), present);
    }
    let alive = |(pid, start): &(u32, u64)| {
        table.processes.get(pid).is_some_and(|process| process.start == *start)
    };
    memory.gemini.retain(|process, _| alive(process));
    found
}

fn home_of(pid: u32, home: &Path) -> PathBuf {
    let [own] = environment(pid, ["HOME"]);
    own.unwrap_or_else(|| home.to_path_buf())
}

/// Claude Code tient un fichier par processus : conversation, activité, attente. Faux si ce processus
/// n'est pas une conversation dans un terminal.
fn claude(present: &mut Present, home: &Path) -> bool {
    let [dir] = environment(present.pid, ["CLAUDE_CONFIG_DIR"]);
    let dir = dir.unwrap_or_else(|| home_of(present.pid, home).join(".claude"));
    let file = dir.join("sessions").join(format!("{}.json", present.pid));
    present.config_dir = Some(dir.clone());
    let Some(state) = std::fs::read(file).ok().and_then(|text| read_claude(&text, present.start))
    else {
        // Absent tant que le dossier n'est pas approuvé.
        return true;
    };
    if state["entrypoint"].as_str().is_some_and(|entry| entry != "cli") {
        return false;
    }
    let Some(id) = state["sessionId"].as_str().filter(|id| plain(id)) else { return true };
    present.conversation = Some(id.to_owned());
    present.journal = crate::chat::claude::transcript(&dir, id);
    present.chat = ChatAccess::Available;
    let status = state["status"].as_str();
    present.doing = Doing {
        busy: status.map(|status| matches!(status, "busy" | "waiting")),
        waiting: (status == Some("waiting")).then(|| match state["waitingFor"].as_str() {
            Some(reason) if reason.contains("permission") || reason.contains("approve") => {
                WaitingKind::Permission
            }
            _ => WaitingKind::Question,
        }),
        since_ms: state["statusUpdatedAt"].as_i64(),
    };
    true
}

/// Un fichier laissé par un ancien processus du même numéro ne vaut rien.
fn read_claude(text: &[u8], start: u64) -> Option<Value> {
    let state: Value = serde_json::from_slice(text).ok()?;
    let noted = &state["procStart"];
    let noted = noted.as_u64().or_else(|| noted.as_str()?.parse().ok());
    noted.is_none_or(|noted| noted == start).then_some(state)
}

/// Un identifiant entre dans un chemin : ni barre, ni point.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Fichiers ouverts par ces processus, dans un dossier.
fn opened(pids: &[u32], folder: &Path) -> Vec<PathBuf> {
    let Ok(folder) = folder.canonicalize() else { return Vec::new() };
    let mut found: Vec<PathBuf> = pids
        .iter()
        .filter_map(|pid| std::fs::read_dir(format!("/proc/{pid}/fd")).ok())
        .flat_map(Iterator::flatten)
        .filter_map(|file| std::fs::read_link(file.path()).ok())
        .filter(|target| target.starts_with(&folder))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Codex hors de Relay. Seul, il garde son journal ouvert ; derrière son service, c'est celui-ci qui
/// sait, et [`crate::chat::codex::loaded`] le lui demande.
fn codex(present: &mut Present, home: &Path, under: &[u32], words: &[Vec<u8>]) {
    let [dir] = environment(present.pid, ["CODEX_HOME"]);
    let dir = dir.unwrap_or_else(|| home_of(present.pid, home).join(".codex"));
    let journals = opened(under, &dir.join("sessions"));
    let id = |path: &PathBuf| crate::process::rollout_id(path);
    match journals.as_slice() {
        [journal] => {
            present.conversation = id(journal);
            present.journal = Some(journal.clone());
        }
        [] => {}
        // Un sous-agent a le sien : rien ne dit lequel est la conversation principale.
        _ => {
            let asked = words.iter().filter_map(|word| std::str::from_utf8(word).ok());
            let asked = asked.skip_while(|word| *word != "resume").nth(1);
            let named =
                journals.iter().find(|path| asked.is_some() && id(path).as_deref() == asked);
            present.conversation = named.and_then(id);
            present.journal = named.cloned();
            present.chat = ChatAccess::Ambiguous;
        }
    }
    if present.conversation.is_some() {
        present.chat = ChatAccess::Available;
    }
    let mut asked = words.iter().filter_map(|word| std::str::from_utf8(word).ok());
    present.asked = asked
        .by_ref()
        .any(|word| word == "resume")
        .then(|| asked.next())
        .flatten()
        .map(str::to_owned);
    present.config_dir = Some(dir);
}

/// Vibe verrouille la conversation affichée : `logs/session/active/<id>.lock`.
fn vibe(present: &mut Present, home: &Path, under: &[u32], words: &[Vec<u8>]) {
    let [dir] = environment(present.pid, ["VIBE_HOME"]);
    let dir = dir.unwrap_or_else(|| home_of(present.pid, home).join(".vibe"));
    let logs = dir.join("logs/session");
    let locks = opened(under, &logs.join("active"));
    let ids: Vec<&str> = locks
        .iter()
        .filter(|path| path.extension().is_some_and(|kind| kind == "lock"))
        .filter_map(|path| path.file_stem()?.to_str())
        .filter(|id| plain(id))
        .collect();
    present.config_dir = Some(dir);
    match ids.as_slice() {
        [] => {}
        // Vibe en ouvre une neuve avant de revenir à celle qu'on lui demande.
        [id] if words.iter().skip_while(|word| *word != b"--resume").nth(1).is_some_and(
            |asked| asked != id.as_bytes() && now_ms() - present.started_ms < RESUMING_MS,
        ) => {}
        [id] => {
            present.conversation = Some((*id).to_owned());
            present.journal = Some(logs.join("unified").join(id));
            present.chat = ChatAccess::Available;
        }
        _ => present.chat = ChatAccess::Ambiguous,
    }
}

/// Gemini ne garde rien d'ouvert. Son journal est celui de ce dossier écrit depuis qu'il tourne, si
/// lui seul a pu l'écrire.
fn gemini(present: &mut Present, home: &Path, words: &[Vec<u8>], memory: &mut Memory) {
    let [own] = environment(present.pid, ["GEMINI_CLI_HOME"]);
    let dir = own.unwrap_or_else(|| home_of(present.pid, home)).join(".gemini");
    present.config_dir = Some(dir.clone());
    let Some(since) = started_at(present.start) else { return };
    let Some(chats) = gemini_chats(&dir, &present.cwd) else { return };
    let mut journals = gemini_journals(&chats, since);
    let key = (present.pid, present.start);
    let alone = present.others_ms.is_empty();
    let mut linked = memory.gemini.get(&key).cloned();
    if linked.is_none() {
        // Relay choisit l'identifiant des siennes : le lien est donné par la ligne de commande.
        let mut words = words.iter().filter_map(|word| std::str::from_utf8(word).ok());
        let named = words.by_ref().any(|word| matches!(word, "--session-id" | "--resume" | "-r"));
        let named = words.next().filter(|_| named);
        let own =
            journals.iter().find(|path| named.is_some() && gemini_id(path).as_deref() == named);
        linked = own.map(|path| Some(path.clone()));
    }
    let chosen = match (alone, linked) {
        // Un autre Gemini dans ce dossier : le lien déjà fait tient, sauf si un journal est né depuis.
        (false, Some(Some(kept))) if journals.first() == Some(&kept) => Some(kept),
        (false, _) => {
            if !journals.is_empty() {
                present.chat = ChatAccess::Ambiguous;
            }
            memory.gemini.insert(key, None);
            return;
        }
        // Seul depuis le début : le plus récent est le sien, même après `/clear`.
        (true, Some(Some(_))) => (!journals.is_empty()).then(|| journals.remove(0)),
        (true, None | Some(None)) => match journals.as_slice() {
            [] => None,
            [_] => Some(journals.remove(0)),
            _ => {
                present.chat = ChatAccess::Ambiguous;
                memory.gemini.insert(key, None);
                return;
            }
        },
    };
    let Some(journal) = chosen else { return };
    memory.gemini.insert(key, Some(journal.clone()));
    present.conversation = gemini_id(&journal);
    if present.conversation.is_some() {
        present.chat = ChatAccess::Available;
        present.journal = Some(journal);
    }
}

/// Journal d'une conversation déjà enregistrée par un outil du catalogue.
#[must_use]
pub fn kept(tool: Tool, id: &str, cwd: &Path, home: &Path) -> Option<PathBuf> {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if !plain(id) {
        return None;
    }
    match tool {
        Tool::Assistant(VIBE) => {
            let dir = variable("VIBE_HOME").unwrap_or_else(|| home.join(".vibe"));
            Some(dir.join("logs/session/unified").join(id)).filter(|path| path.is_dir())
        }
        Tool::Assistant(GEMINI) => {
            let dir = variable("GEMINI_CLI_HOME").unwrap_or_else(|| home.to_path_buf());
            let chats = gemini_chats(&dir.join(".gemini"), cwd)?;
            let journals = gemini_journals(&chats, UNIX_EPOCH);
            // Le nom finit par le début de l'identifiant ; l'en-tête le donne en entier.
            journals.into_iter().find(|path| gemini_id(path).as_deref() == Some(id))
        }
        _ => None,
    }
}

/// Dossier des journaux d'un projet, d'après la table que Gemini tient.
fn gemini_chats(dir: &Path, cwd: &Path) -> Option<PathBuf> {
    let projects = std::fs::read(dir.join("projects.json")).ok()?;
    let projects: Value = serde_json::from_slice(&projects).ok()?;
    let name = projects["projects"][&*cwd.to_string_lossy()].as_str()?;
    let safe = !name.is_empty() && !name.contains('/') && !name.starts_with('.');
    safe.then(|| dir.join("tmp").join(name).join("chats"))
}

/// Journaux touchés depuis `since`, le plus récent en tête.
fn gemini_journals(folder: &Path, since: SystemTime) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("session-") && name.ends_with(".jsonl")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .filter(|(modified, _)| *modified >= since)
        .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found.into_iter().map(|(_, path)| path).collect()
}

fn gemini_id(journal: &Path) -> Option<String> {
    use std::io::{BufRead, BufReader, Read};
    let file = std::fs::File::open(journal).ok()?;
    let mut line = String::new();
    BufReader::new(file.take(1 << 16)).read_line(&mut line).ok()?;
    let header: Value = serde_json::from_str(&line).ok()?;
    header["sessionId"].as_str().filter(|id| plain(id)).map(str::to_owned)
}

fn millis(at: SystemTime) -> i64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Vec<Vec<u8>> {
        text.split(' ').map(|word| word.as_bytes().to_vec()).collect()
    }

    #[test]
    fn tools_are_recognized_however_they_were_started() {
        for (command, tool) in [
            ("claude", Some(Tool::Claude)),
            (
                "/home/u/.local/bin/claude --dangerously-skip-permissions bonjour",
                Some(Tool::Claude),
            ),
            ("node --no-warnings /usr/lib/node_modules/.bin/codex", Some(Tool::Codex)),
            ("codex -p travail resume 019a", Some(Tool::Codex)),
            (
                "/usr/bin/node --max-old-space-size=8192 /opt/bin/gemini",
                Some(Tool::Assistant(GEMINI)),
            ),
            ("vibe --approval-policy ask", Some(Tool::Assistant(VIBE))),
            // Ni connexion, ni service, ni réponse unique : aucune conversation à montrer.
            ("claude auth login", None),
            ("claude -p résume", None),
            ("codex app-server --listen", None),
            ("codex -m gpt exec corrige", None),
            ("vim claude", None),
            ("node serveur.js", None),
        ] {
            assert_eq!(recognized(&line(command)), tool, "{command}");
        }
        // Après `--`, les mots sont ceux de la demande.
        assert_eq!(recognized(&line("claude -- update")), Some(Tool::Claude));
        // Sans écran, Gemini ne tient pas de conversation, mais il écrit dans le même dossier.
        for (command, expected) in
            [("gemini -p bonjour", true), ("gemini --prompt=a", true), ("gemini", false)]
        {
            let words = line(command);
            let (tool, rest) = launched(&words).unwrap();
            assert_eq!(headless(tool, &rest), expected, "{command}");
            assert_eq!(recognized(&words).is_none(), expected, "{command}");
        }
    }

    #[test]
    fn a_file_left_by_another_process_is_ignored() {
        let text = br#"{"sessionId":"a","procStart":"42","status":"idle"}"#;
        assert!(read_claude(text, 42).is_some());
        assert!(read_claude(text, 43).is_none());
        assert!(read_claude(br#"{"sessionId":"a"}"#, 43).is_some());
    }

    #[test]
    fn an_identifier_never_leaves_its_folder() {
        assert!(plain("019a1b2c-3d4e"));
        assert!(!plain("../autre") && !plain("") && !plain("a/b"));
    }

    #[test]
    fn only_journals_written_since_the_start_count() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["session-2026-12-01T10-00-a.jsonl", "session-2026-12-02T10-00-b.jsonl"] {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        let old = std::fs::File::open(dir.path().join("session-2026-12-01T10-00-a.jsonl")).unwrap();
        old.set_modified(UNIX_EPOCH).unwrap();
        let since = SystemTime::now() - Duration::from_secs(60);
        let found = gemini_journals(dir.path(), since);
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("session-2026-12-02T10-00-b.jsonl"));
    }

    #[test]
    fn a_table_sees_this_process() {
        let table = Table::read();
        let pid = std::process::id();
        let parent = table.processes[&pid].parent;
        assert!(table.under(parent).contains(&pid));
    }
}
