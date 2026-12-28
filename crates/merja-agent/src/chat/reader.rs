//! Journaux de Mistral Vibe et de Gemini, traduits en fil.
//!
//! Chacun a son format ; tout ce qui n'est pas reconnu est ignoré.

use super::unnoted;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use merja_protocol::chat::{ChatContent, ChatTool, NoticeKind, ToolAction, ToolState};
use serde_json::Value;

use super::claude::requests::questions;
use super::claude::tail::Tail;
use super::claude::tools::{OUTPUT_LIMIT, call_as, clipped, plain};
use super::thread::Thread;
use crate::util::cut;

const TEXT_LIMIT: usize = 100_000;

/// Ce que l'outil attend, d'après son journal.
#[derive(Debug, Clone, PartialEq)]
pub enum Asking {
    Approval { tool: Box<ChatTool>, reason: Option<String> },
    Questions(Vec<merja_protocol::chat::ChatQuestion>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Open {
    pub id: String,
    pub at_ms: i64,
    pub asking: Asking,
}

#[derive(Debug)]
pub enum Reader {
    Vibe(Vibe),
    Gemini(Gemini),
}

impl Reader {
    pub fn read(&mut self, thread: &mut Thread, cwd: &Path) {
        match self {
            Self::Vibe(vibe) => vibe.read(thread, cwd),
            Self::Gemini(gemini) => gemini.read(thread, cwd),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Vibe(vibe) => &vibe.folder,
            Self::Gemini(gemini) => gemini.tail.path(),
        }
    }

    /// L'outil travaille, s'il le note.
    pub fn busy(&self) -> Option<bool> {
        match self {
            Self::Vibe(vibe) => vibe.busy,
            Self::Gemini(_) => None,
        }
    }

    pub fn open(&self) -> Option<&Open> {
        match self {
            Self::Vibe(vibe) => vibe.asked.first().or(vibe.question.as_ref()),
            Self::Gemini(_) => None,
        }
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

fn action(name: &str) -> ToolAction {
    // Vibe range ses outils par famille : `file_system.bash`.
    let short = name.rsplit('.').next().unwrap_or(name);
    match short {
        "bash" | "run_shell_command" | "shell" => ToolAction::Command,
        "read_file" | "read" | "read_many_files" | "list_directory" | "ls" => ToolAction::Read,
        "write_file" | "edit" | "replace" | "search_replace" | "apply_patch" | "write" => {
            ToolAction::Edit
        }
        "grep" | "glob" | "grep_search" | "search_file_content" => ToolAction::Search,
        "web_fetch" | "web_search" | "google_web_search" | "fetch" => ToolAction::Web,
        "task" | "agent" | "subagent" | "spawn_agent" | "delegate_to_agent" => ToolAction::Agent,
        "todo" | "write_todos" | "update_plan" => ToolAction::Tasks,
        "ask_user_question" | "ask_user" => ToolAction::Question,
        "exit_plan_mode" | "enter_plan_mode" => ToolAction::Plan,
        _ if name.starts_with("mcp") => ToolAction::Mcp,
        _ => ToolAction::Other,
    }
}

fn output(tool: &mut ChatTool, text: &str) {
    let text = plain(text);
    let text = text.trim();
    if !text.is_empty() {
        let (text, truncated) = cut(text, OUTPUT_LIMIT);
        (tool.output, tool.output_truncated) = (Some(text), truncated);
    }
}

/// Conversation de Vibe : un dossier avec un état complet, et ce qui s'est passé depuis.
#[derive(Debug)]
pub struct Vibe {
    folder: PathBuf,
    /// État complet déjà lu.
    generation: String,
    segments: Vec<Tail>,
    /// Premier segment écrit après cet état.
    first: Option<PathBuf>,
    known: HashSet<String>,
    busy: Option<bool>,
    asked: Vec<Open>,
    question: Option<Open>,
}

impl Vibe {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            generation: String::new(),
            segments: Vec::new(),
            first: None,
            known: HashSet::new(),
            busy: None,
            asked: Vec::new(),
            question: None,
        }
    }

    fn json(&self, path: &str) -> Option<Value> {
        serde_json::from_slice(&std::fs::read(self.folder.join(path)).ok()?).ok()
    }

    fn read(&mut self, thread: &mut Thread, cwd: &Path) {
        let current = self.json("CURRENT").and_then(|current| {
            let name = current["generation"].as_str()?;
            name.bytes().all(|byte| byte.is_ascii_digit()).then(|| name.to_owned())
        });
        if let Some(generation) = current.filter(|generation| *generation != self.generation)
            && self.snapshot(&generation, thread, cwd).is_some()
        {
            self.generation = generation;
        }
        self.follow(thread, cwd);
    }

    /// Relit la conversation entière, telle que Vibe vient de l'enregistrer.
    fn snapshot(&mut self, generation: &str, thread: &mut Thread, cwd: &Path) -> Option<()> {
        let manifest = self.json(&format!("generations/{generation}/manifest.json"))?;
        let mut kept = HashSet::new();
        for chunk in manifest["projection_state"]["chunks"].as_array()? {
            let name =
                chunk.as_str().filter(|name| name.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
            let entries = self.json(&format!("chunks/{name}.json"))?;
            for entry in entries.as_array().into_iter().flatten() {
                if let Some(id) = entry["id"].as_str() {
                    kept.insert(id.to_owned());
                }
                self.entry(entry, thread, cwd);
            }
        }
        // Un retour en arrière a retiré la fin.
        for gone in self.known.difference(&kept) {
            thread.remove(gone);
        }
        self.known = kept;
        // Tout ce que disait l'ancien segment est dans cet état : la lecture reprend après lui.
        self.segments.clear();
        self.first = manifest["recovery_journal_segment"]["path"]
            .as_str()
            .and_then(|path| Path::new(path).file_name())
            .map(|name| self.folder.join("journal").join(name));
        self.asked.clear();
        self.question = None;
        let state = self.json(&format!("generations/{generation}/projection-state.json"));
        let state = state.map(|mut state| state["snapshot"].take()).unwrap_or_default();
        if let Some(status) = state["session"]["status"]["type"].as_str() {
            self.busy = Some(status == "running");
        }
        for callback in state["activeCallbacks"].as_array().into_iter().flatten() {
            if let Some(id) = callback["callbackId"].as_str() {
                self.ask(id, callback, cwd);
            }
        }
        Some(())
    }

    fn ask(&mut self, id: &str, routing: &Value, cwd: &Path) {
        let detail = &routing["detail"];
        if detail["kind"].as_str().is_some_and(|kind| kind != "approval") {
            return;
        }
        self.asked.push(Open {
            id: id.to_owned(),
            at_ms: routing["createdAt"].as_i64().unwrap_or(0),
            asking: Asking::Approval {
                tool: Box::new(effect(&detail["effect"], cwd)),
                reason: detail["reason"].as_str().map(str::to_owned),
            },
        });
    }

    fn follow(&mut self, thread: &mut Thread, cwd: &Path) {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(self.folder.join("journal"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "jsonl"))
            // Les noms sont des numéros complétés par des zéros.
            .filter(|path| self.first.as_ref().is_none_or(|first| path >= first))
            .collect();
        paths.sort();
        self.segments.retain(|segment| paths.iter().any(|path| segment.path() == path));
        for path in paths {
            if !self.segments.iter().any(|segment| segment.path() == path) {
                self.segments.push(Tail::new(path));
            }
        }
        let mut lines = Vec::new();
        for segment in &mut self.segments {
            lines.extend(segment.read());
        }
        for line in lines {
            self.line(&line, thread, cwd);
        }
    }

    fn line(&mut self, line: &Value, thread: &mut Thread, cwd: &Path) {
        let payload = &line["payload"];
        match line["type"].as_str() {
            Some("projection_delta") => {
                for delta in payload["delta"].as_array().into_iter().flatten() {
                    if delta["entry"].is_object() {
                        self.entry(&delta["entry"], thread, cwd);
                    }
                    let status = delta["state"]["session"]["status"]["type"].as_str();
                    if let Some(status) = status {
                        self.busy = Some(status == "running");
                    }
                    if status.is_some_and(|status| status != "running") {
                        self.asked.clear();
                        self.question = None;
                    }
                }
            }
            Some("callback_registered") => {
                let Some(id) = payload["callback_id"].as_str() else { return };
                if payload["kind"] == "approval" {
                    self.ask(id, &payload["routing"], cwd);
                }
            }
            Some("callback_resolved") => {
                self.asked.retain(|one| payload["callback_id"] != one.id.as_str());
            }
            _ => {}
        }
    }

    fn entry(&mut self, entry: &Value, thread: &mut Thread, cwd: &Path) {
        let Some(id) = entry["id"].as_str() else { return };
        let at = entry["createdAt"].as_i64();
        let content = match entry["type"].as_str() {
            Some("message") => {
                let text = cut(text_of(&entry["content"]).trim(), TEXT_LIMIT).0;
                let parts = entry["content"].as_array().map(Vec::as_slice).unwrap_or_default();
                let images = parts.iter().filter(|part| part["type"] != "text").count();
                if text.is_empty() && images == 0 {
                    return;
                }
                match entry["role"].as_str() {
                    Some("user") => ChatContent::User {
                        text: unnoted(&text).to_owned(),
                        images: u32::try_from(images).unwrap_or(u32::MAX),
                    },
                    Some("assistant") => ChatContent::Assistant {
                        text,
                        streaming: entry["generationStatus"] == "in_progress",
                    },
                    _ => return,
                }
            }
            Some("reasoning") => {
                let text = entry["text"].as_str().unwrap_or_default().trim();
                if text.is_empty() {
                    return;
                }
                ChatContent::Reasoning { text: cut(text, TEXT_LIMIT).0 }
            }
            Some("effect") => {
                let mut tool = effect(&entry["detail"], cwd);
                let state = &entry["state"];
                tool.state = effect_state(state);
                output(&mut tool, state["outputText"].as_str().unwrap_or_default());
                if tool.action == ToolAction::Command {
                    vibe_command(&mut tool, &entry["detail"]["input"], state);
                }
                let running = tool.state == ToolState::Running;
                if !running && let (Some(from), Some(to)) = (at, entry["updatedAt"].as_i64()) {
                    tool.duration_ms = u64::try_from(to - from).ok();
                }
                if tool.action == ToolAction::Question {
                    let asked = questions(&entry["detail"]["input"]);
                    if running && !asked.is_empty() {
                        self.question = Some(Open {
                            id: id.to_owned(),
                            at_ms: at.unwrap_or(0),
                            asking: Asking::Questions(asked),
                        });
                    } else if self.question.as_ref().is_some_and(|open| open.id == id) {
                        self.question = None;
                    }
                }
                ChatContent::Tool(tool)
            }
            _ => return,
        };
        self.known.insert(id.to_owned());
        thread.put(id, at, content);
    }
}

fn effect(detail: &Value, cwd: &Path) -> ChatTool {
    let name = detail["toolName"].as_str().unwrap_or("tool");
    let short = name.rsplit('.').next().unwrap_or(name);
    call_as(short, action(name), &detail["input"], cwd)
}

/// Vibe note « completed » même pour un code non nul : le code est dans le résultat. **Constaté.**
/// Une session de son shell expérimental encore ouverte n'en a pas.
fn vibe_command(tool: &mut ChatTool, input: &Value, state: &Value) {
    let result = &state["output"]["structured_content"];
    if tool.output.is_none() {
        let part = |key: &str| result[key].as_str().unwrap_or_default();
        let text = format!("{}{}{}", part("output"), part("stdout"), part("stderr"));
        output(tool, &text);
    }
    tool.output_truncated |= result["was_truncated"] == true || result["truncated"] == true;
    tool.cwd = input["cwd"].as_str().map(str::to_owned);
    let ended = matches!(tool.state, ToolState::Done | ToolState::Failed)
        && input["background"] != true
        && result["background"] != true
        && result["timed_out"] != true
        && result["status"].as_str().is_none_or(|status| status == "completed");
    if !ended || clipped(input) {
        return;
    }
    let code = match result.get("exit_code") {
        Some(code) => code.as_i64(),
        None if result.get("session_id").is_none() => result["returncode"].as_i64(),
        None => None,
    };
    tool.exit_code = code.and_then(|code| i32::try_from(code).ok()).filter(|code| *code >= 0);
}

/// Gemini note « success » même pour un code non nul : la fin de ce qu'il a rendu au modèle le dit.
/// À prouver sur un vrai journal : lu dans la source de la version 0.74.1.
fn gemini_exit(answer: &str) -> Option<i32> {
    let mut lines = answer.lines().rev();
    let mut line = lines.next()?;
    // Sans groupe de processus, la forme n'est pas celle d'une commande finie au premier plan.
    if !line.starts_with("Process Group PGID: ") || !answer.starts_with("Output: ") {
        return None;
    }
    line = lines.next()?;
    if line.starts_with("Background PIDs: ") {
        return None;
    }
    if line.starts_with("Signal: ") {
        return None;
    }
    match line.strip_prefix("Exit Code: ") {
        Some(code) => code.trim().parse().ok().filter(|code| *code >= 0),
        None => Some(0),
    }
}

fn effect_state(state: &Value) -> ToolState {
    let denied = state["decision"]["type"].as_str().is_some_and(|kind| kind.starts_with("deny"));
    match state["status"].as_str() {
        _ if denied => ToolState::Denied,
        Some("running" | "pending" | "in_progress") => ToolState::Running,
        Some("completed" | "succeeded" | "success" | "done") => ToolState::Done,
        Some("denied" | "rejected") => ToolState::Denied,
        Some("cancelled" | "canceled" | "interrupted" | "abandoned") => ToolState::Stopped,
        _ => ToolState::Failed,
    }
}

/// Conversation de Gemini : un message par ligne, réécrite en entier quand il change.
#[derive(Debug)]
pub struct Gemini {
    tail: Tail,
    /// Messages dans l'ordre, avec ce que chacun a mis dans le fil.
    messages: Vec<(String, Vec<String>)>,
}

impl Gemini {
    pub fn new(path: PathBuf) -> Self {
        Self { tail: Tail::new(path), messages: Vec::new() }
    }

    fn read(&mut self, thread: &mut Thread, cwd: &Path) {
        for line in self.tail.read() {
            if let Some(id) = line["$rewindTo"].as_str() {
                self.rewind(id, thread);
            } else if let Some(messages) = line["$set"]["messages"].as_array() {
                // La liste entière remplace ce qui était connu.
                for (_, items) in std::mem::take(&mut self.messages) {
                    items.iter().for_each(|item| thread.remove(item));
                }
                messages.iter().for_each(|message| self.message(message, thread, cwd));
            } else {
                self.message(&line, thread, cwd);
            }
        }
    }

    /// Retire ce message et tout ce qui le suit.
    fn rewind(&mut self, id: &str, thread: &mut Thread) {
        let Some(at) = self.messages.iter().position(|(known, _)| known == id) else { return };
        for (_, items) in self.messages.drain(at..) {
            items.iter().for_each(|item| thread.remove(item));
        }
    }

    fn message(&mut self, message: &Value, thread: &mut Thread, cwd: &Path) {
        let (Some(id), Some(kind)) = (message["id"].as_str(), message["type"].as_str()) else {
            return;
        };
        let at = message["timestamp"]
            .as_str()
            .and_then(|text| Some(text.parse::<jiff::Timestamp>().ok()?.as_millisecond()));
        let shown = &message["displayContent"];
        let content = if shown.is_null() { &message["content"] } else { shown };
        let text = cut(text_of(content).trim(), TEXT_LIMIT).0;
        let mut items: Vec<(String, ChatContent)> = Vec::new();
        match kind {
            "user" => {
                let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
                let images = parts.iter().filter(|part| part["inlineData"].is_object()).count();
                let images = u32::try_from(images).unwrap_or(u32::MAX);
                // Contexte que l'outil ajoute de lui-même.
                let own = text.starts_with("<session_context>");
                let text = unnoted(&text).to_owned();
                if !own && (!text.is_empty() || images > 0) {
                    items.push((id.to_owned(), ChatContent::User { text, images }));
                }
            }
            "gemini" => {
                let thought = |one: &Value| {
                    let part = |key: &str| one[key].as_str().unwrap_or_default().trim().to_owned();
                    let (subject, more) = (part("subject"), part("description"));
                    let whole = [subject, more];
                    whole.into_iter().filter(|one| !one.is_empty()).collect::<Vec<_>>().join("\n")
                };
                let thoughts = message["thoughts"].as_array().into_iter().flatten().map(thought);
                let thoughts = thoughts.collect::<Vec<_>>().join("\n\n");
                if !thoughts.is_empty() {
                    let text = cut(&thoughts, TEXT_LIMIT).0;
                    items.push((format!("{id}:t"), ChatContent::Reasoning { text }));
                }
                if !text.is_empty() {
                    let content = ChatContent::Assistant { text, streaming: false };
                    items.push((id.to_owned(), content));
                }
                for call in message["toolCalls"].as_array().into_iter().flatten() {
                    if let Some(own) = call["id"].as_str() {
                        items.push((
                            format!("{id}:{own}"),
                            ChatContent::Tool(gemini_call(call, cwd)),
                        ));
                    }
                }
            }
            "error" => {
                let text = (!text.is_empty()).then_some(text);
                items.push((id.to_owned(), ChatContent::Notice { kind: NoticeKind::Error, text }));
            }
            _ => {}
        }
        let names: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
        for (name, content) in items {
            thread.put(&name, at, content);
        }
        match self.messages.iter_mut().find(|(known, _)| known == id) {
            Some((_, before)) => {
                before.iter().filter(|name| !names.contains(name)).for_each(|name| {
                    thread.remove(name);
                });
                *before = names;
            }
            None => self.messages.push((id.to_owned(), names)),
        }
    }
}

fn gemini_call(call: &Value, cwd: &Path) -> ChatTool {
    let name = call["name"].as_str().unwrap_or("tool");
    let mut tool = call_as(name, action(name), &call["args"], cwd);
    tool.state = match call["status"].as_str() {
        Some("success") => ToolState::Done,
        Some("error") => ToolState::Failed,
        Some("cancelled") => ToolState::Stopped,
        _ => ToolState::Running,
    };
    let shown = &call["resultDisplay"];
    let answer = &call["result"][0]["functionResponse"]["response"];
    let text = shown
        .as_str()
        .or_else(|| answer["output"].as_str())
        .or_else(|| answer["error"].as_str())
        .unwrap_or_default();
    output(&mut tool, text);
    if tool.action == ToolAction::Command {
        tool.cwd = call["args"]["dir_path"].as_str().map(str::to_owned);
        let ended = tool.state == ToolState::Done
            && call["args"]["is_background"] != true
            && !clipped(&call["args"]);
        if ended {
            tool.exit_code = answer["output"].as_str().and_then(gemini_exit);
        }
    }
    tool
}

#[cfg(test)]
mod tests {
    use merja_protocol::chat::Chat;

    use super::*;
    use crate::chat::Position;

    fn page(thread: &Thread) -> Chat {
        thread.page(&Position::default())
    }

    fn write(folder: &Path, name: &str, lines: &[Value]) {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(path, text.join("\n") + "\n").unwrap();
    }

    fn entry(id: &str, kind: &str, more: Value) -> Value {
        let mut entry =
            serde_json::json!({ "id": id, "type": kind, "createdAt": 1, "updatedAt": 5 });
        entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        entry
    }

    fn delta(deltas: Value) -> Value {
        serde_json::json!({ "type": "projection_delta", "payload": { "delta": deltas } })
    }

    #[test]
    fn vibe_keeps_its_history_across_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let user = entry(
            "u",
            "message",
            serde_json::json!({
                "role": "user", "content": [{ "type": "text", "text": "bonjour" }],
            }),
        );
        let running = serde_json::json!({ "detail": {
            "toolName": "file_system.bash", "input": { "command": "ls" },
        }, "state": { "status": "running" } });
        let asked = serde_json::json!({ "type": "callback_registered", "payload": {
            "callback_id": "a1", "kind": "approval", "routing": { "createdAt": 7, "detail": {
                "effect": { "toolName": "file_system.bash", "input": { "command": "ls" } },
            } },
        } });
        let status = |kind: &str| {
            serde_json::json!({
                "op": "set_envelope", "state": { "session": { "status": { "type": kind } } },
            })
        };
        write(
            dir.path(),
            "journal/1.jsonl",
            &[
                delta(
                    serde_json::json!([{ "op": "append_entry", "entry": user }, status("running")]),
                ),
                delta(
                    serde_json::json!([{ "op": "append_entry", "entry": entry("e", "effect", running) }]),
                ),
                asked,
            ],
        );
        let (mut reader, mut thread) =
            (Reader::Vibe(Vibe::new(dir.path().into())), Thread::default());
        reader.read(&mut thread, Path::new("/p"));
        assert_eq!(reader.busy(), Some(true));
        let open = reader.open().unwrap();
        assert_eq!((open.id.as_str(), open.at_ms), ("a1", 7));
        let Asking::Approval { tool, .. } = &open.asking else { panic!("{open:?}") };
        assert_eq!((tool.name.as_str(), tool.subject.as_deref()), ("bash", Some("ls")));

        // Vibe enregistre tout, efface l'ancien segment et en commence un autre.
        let done = serde_json::json!({ "detail": {
            "toolName": "file_system.bash", "input": { "command": "ls" },
        }, "state": { "status": "completed", "outputText": "a.txt" } });
        let entries = Value::Array(vec![user, entry("e", "effect", done)]);
        write(dir.path(), "chunks/ab.json", &[entries]);
        write(
            dir.path(),
            "generations/03/manifest.json",
            &[serde_json::json!({
                "projection_state": { "chunks": ["ab"] },
                "recovery_journal_segment": { "path": "journal/4.jsonl" },
            })],
        );
        write(dir.path(), "CURRENT", &[serde_json::json!({ "generation": "03" })]);
        std::fs::remove_file(dir.path().join("journal/1.jsonl")).unwrap();
        write(
            dir.path(),
            "journal/4.jsonl",
            &[
                serde_json::json!({ "type": "callback_resolved", "payload": { "callback_id": "a1" } }),
                delta(serde_json::json!([status("idle")])),
            ],
        );
        reader.read(&mut thread, Path::new("/p"));
        assert_eq!((reader.busy(), reader.open()), (Some(false), None));
        let chat = page(&thread);
        assert_eq!(chat.items.len(), 2);
        let ChatContent::Tool(tool) = &chat.items[1].content else { panic!() };
        assert_eq!((tool.state, tool.output.as_deref()), (ToolState::Done, Some("a.txt")));

        // Ouverte plus tard, la même conversation est entière.
        let (mut late, mut other) = (Reader::Vibe(Vibe::new(dir.path().into())), Thread::default());
        late.read(&mut other, Path::new("/p"));
        assert_eq!(page(&other).items.len(), 2);
    }

    #[test]
    fn a_question_to_vibe_lasts_as_long_as_its_call() {
        let dir = tempfile::tempdir().unwrap();
        let call = |status: &str| {
            entry(
                "q",
                "effect",
                serde_json::json!({ "detail": {
                "toolName": "ui.ask_user_question",
                "input": { "questions": [{ "question": "Thé ?", "options": [{ "label": "Oui" }] }] },
            }, "state": { "status": status } }),
            )
        };
        let path = "journal/1.jsonl";
        let first = delta(serde_json::json!([{ "op": "append_entry", "entry": call("running") }]));
        write(dir.path(), path, std::slice::from_ref(&first));
        let (mut reader, mut thread) =
            (Reader::Vibe(Vibe::new(dir.path().into())), Thread::default());
        reader.read(&mut thread, Path::new("/p"));
        assert!(matches!(&reader.open().unwrap().asking, Asking::Questions(all) if all.len() == 1));
        let then =
            delta(serde_json::json!([{ "op": "replace_entry", "entry": call("completed") }]));
        write(dir.path(), path, &[first, then]);
        reader.read(&mut thread, Path::new("/p"));
        assert_eq!(reader.open(), None);
    }

    #[test]
    fn gemini_rewrites_and_rewinds_its_messages() {
        let dir = tempfile::tempdir().unwrap();
        let message = |id: &str, kind: &str, text: &str| {
            serde_json::json!({ "id": id, "type": kind, "content": text,
                "timestamp": "2026-12-27T10:00:00.000Z" })
        };
        let mut answer = message("g", "gemini", "voilà");
        answer["toolCalls"] = serde_json::json!([{ "id": "c", "name": "run_shell_command",
            "args": { "command": "ls" }, "status": "success", "resultDisplay": "a.txt" }]);
        let mut lines = vec![
            serde_json::json!({ "sessionId": "s", "kind": "main" }),
            serde_json::json!({ "$set": { "messages": [
                message("ctx", "user", "<session_context>dossier</session_context>"),
            ] } }),
            message("u", "user", "liste"),
            message("g", "gemini", "un instant"),
            answer,
            message("x", "error", "quota"),
        ];
        write(dir.path(), "s.jsonl", &lines);
        let path = dir.path().join("s.jsonl");
        let (mut reader, mut thread) = (Reader::Gemini(Gemini::new(path)), Thread::default());
        reader.read(&mut thread, Path::new("/p"));
        let chat = page(&thread);
        let ids: Vec<&str> = chat.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["u", "g", "g:c", "x"]);
        assert_eq!(
            chat.items[1].content,
            ChatContent::Assistant { text: "voilà".into(), streaming: false }
        );
        lines.push(serde_json::json!({ "$rewindTo": "g" }));
        write(dir.path(), "s.jsonl", &lines);
        reader.read(&mut thread, Path::new("/p"));
        assert_eq!(page(&thread).items.len(), 1);
    }
}
