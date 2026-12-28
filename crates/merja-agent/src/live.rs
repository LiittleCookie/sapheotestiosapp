//! Ce que font les agents, condensé pour un écran de téléphone, une île ou une notification.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use merja_protocol::chat::{
    Chat, ChatContent, ChatRequest, FileChange, RequestContent, TaskState, ToolState,
};
use merja_protocol::live::{
    Live, LiveAsk, LiveAskContent, LiveLine, LiveMood, LiveStep, LiveTasks,
};
use merja_protocol::projects::WorktreeLabel;
use merja_protocol::sessions::{Session, SessionKind, SessionState};

use crate::app::App;
use crate::chat::Position;
use crate::git;
use crate::system;
use crate::util::{cut, now_ms};

const LINES: usize = 4;
/// Une fin reste affichée le temps d'être remarquée.
const DONE_SHOWN_MS: i64 = 30 * 60_000;
const NAME_LIMIT: usize = 60;
const STEP_LIMIT: usize = 90;
/// Au-delà, la demande ne tient pas sur une île : on ne propose d'accepter que ce qui se lit en entier.
const ASK_LIMIT: usize = 140;
const ASK_LINES: usize = 3;
const OPTIONS: usize = 4;
const OPTION_LIMIT: usize = 40;

/// Ce qu'on sait d'une session d'une lecture à l'autre.
#[derive(Debug, Default)]
struct Memo {
    epoch: Option<String>,
    revision: Option<u64>,
    step: Option<(u64, LiveStep)>,
    tasks: Option<(u64, LiveTasks)>,
    /// Dernier message de l'utilisateur : position et heure.
    prompt: Option<(u64, Option<i64>)>,
    mood: Option<LiveMood>,
    since_ms: i64,
    /// Début du travail en cours, questions comprises.
    working_since_ms: Option<i64>,
    worked_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Reading {
    pub live: Live,
    /// Toutes les demandes en attente, de la plus ancienne à la plus récente.
    pub asks: Vec<LiveAsk>,
    /// Sessions menées par une autre : elles se montrent, mais ne font pas de bruit.
    pub led: HashSet<String>,
}

#[derive(Debug, Default)]
pub struct Board {
    memos: Mutex<HashMap<String, Memo>>,
    /// Deux lectures à la fois se voleraient la suite des fils.
    reading: tokio::sync::Mutex<()>,
}

fn works(session: &Session) -> bool {
    session.working == Some(true)
        // Entre deux demandes à la suite, rien n'est fini.
        || (session.queued > 0 && session.queue_hold.is_none())
        // Qui attend reprendra.
        || session.waits > 0
        || session.agents.iter().any(|agent| agent.state == ToolState::Running)
}

/// État d'une session d'après elle-même. `None` au repos.
fn mood(session: &Session) -> Option<LiveMood> {
    if session.state != SessionState::Running {
        None
    } else if session.waiting {
        Some(LiveMood::Asking)
    } else if works(session) {
        Some(LiveMood::Working)
    } else if session.topic {
        // La carte du changement de sujet attend un choix, sans demande à répondre.
        Some(LiveMood::Asking)
    } else if session.limited {
        Some(LiveMood::Limited)
    } else {
        None
    }
}

impl Memo {
    /// Range ce que le fil apporte de nouveau.
    fn learn(&mut self, chat: &Chat) {
        if chat.full {
            (self.step, self.tasks, self.prompt) = (None, None, None);
        }
        (self.epoch, self.revision) = (Some(chat.epoch.clone()), Some(chat.revision));
        for item in &chat.items {
            let newer = |known: Option<u64>| known.is_none_or(|order| item.order >= order);
            match &item.content {
                ChatContent::User { .. } if newer(self.prompt.map(|(order, _)| order)) => {
                    self.prompt = Some((item.order, item.at_ms));
                }
                ChatContent::Tool(tool) => {
                    if newer(self.step.as_ref().map(|(order, _)| *order)) {
                        let text = tool.title.as_deref().or(tool.subject.as_deref());
                        let text = text.and_then(first_line).map(|line| cut(line, STEP_LIMIT).0);
                        self.step = Some((item.order, LiveStep { action: tool.action, text }));
                    }
                    if !tool.tasks.is_empty() && newer(self.tasks.as_ref().map(|(order, _)| *order))
                    {
                        let done = tool.tasks.iter().filter(|task| task.state == TaskState::Done);
                        let current =
                            tool.tasks.iter().find(|task| task.state == TaskState::Active);
                        let tasks = LiveTasks {
                            done: count(done.count()),
                            total: count(tool.tasks.len()),
                            current: current.map(|task| cut(&task.label, STEP_LIMIT).0),
                        };
                        self.tasks = Some((item.order, tasks));
                    }
                }
                _ => {}
            }
        }
    }

    /// Une liste finie avant le dernier message ne dit plus rien du travail en cours.
    fn progress(&self) -> Option<LiveTasks> {
        let (order, tasks) = self.tasks.as_ref()?;
        let current = self.prompt.is_none_or(|(prompt, _)| *order > prompt);
        (current || tasks.done < tasks.total).then(|| tasks.clone())
    }

    fn settle(&mut self, now_mood: Option<LiveMood>, now: i64) -> Option<LiveMood> {
        let busy =
            |mood: Option<LiveMood>| matches!(mood, Some(LiveMood::Working | LiveMood::Asking));
        let before = self.mood;
        let mut mood = now_mood;
        if mood.is_none() && (busy(before) || before == Some(LiveMood::Done)) {
            // Au repos après un travail : c'est une fin.
            mood = Some(LiveMood::Done);
        }
        if busy(mood) && !busy(before) {
            let asked =
                self.prompt.and_then(|(_, at)| at).filter(|at| (0..60_000).contains(&(now - at)));
            self.working_since_ms = Some(asked.unwrap_or(now));
            self.worked_ms = None;
        }
        if mood != before {
            self.since_ms = match (mood, self.working_since_ms) {
                (Some(LiveMood::Working), Some(since)) => since,
                _ => now,
            };
            if !busy(mood)
                && let Some(since) = self.working_since_ms.take()
            {
                self.worked_ms = Some(now - since);
            }
        }
        if mood == Some(LiveMood::Done) && now - self.since_ms > DONE_SHOWN_MS {
            mood = None;
        }
        self.mood = mood;
        mood
    }
}

impl Board {
    pub async fn read(&self, app: &App) -> Reading {
        let _alone = self.reading.lock().await;
        let sessions = app.sessions.list();
        let mut asks = Vec::new();
        for session in &sessions {
            let wanted = matches!(mood(session), Some(LiveMood::Asking | LiveMood::Working));
            if !wanted {
                continue;
            }
            let position = {
                let mut memos = self.memos.lock().unwrap_or_else(PoisonError::into_inner);
                let memo = memos.entry(session.id.clone()).or_default();
                Position { epoch: memo.epoch.clone(), since: memo.revision, before: None }
            };
            // Un terminal ou un outil du catalogue n'a pas de fil : son état suffit.
            let Ok(chat) = app.chats.read(&session.id, &position).await else { continue };
            asks.extend(chat.requests.iter().map(|request| ask(session, request)));
            let mut memos = self.memos.lock().unwrap_or_else(PoisonError::into_inner);
            memos.entry(session.id.clone()).or_default().learn(&chat);
        }
        let mut memos = self.memos.lock().unwrap_or_else(PoisonError::into_inner);
        memos.retain(|id, _| sessions.iter().any(|session| session.id == *id));
        let names = chosen(&sessions, &app.labels.worktrees());
        assemble(&sessions, &mut memos, asks, &names, system::hostname(), now_ms())
    }
}

/// Nom choisi du dossier de travail de chaque session, par session.
fn chosen(
    sessions: &[Session],
    labels: &BTreeMap<PathBuf, WorktreeLabel>,
) -> HashMap<String, String> {
    if labels.is_empty() {
        return HashMap::new();
    }
    let name = |session: &Session| {
        let cwd = Path::new(&session.cwd).canonicalize().ok()?;
        let name = labels.get(git::top(&cwd)?)?.name.clone()?;
        Some((session.id.clone(), name))
    };
    sessions.iter().filter_map(name).collect()
}

fn assemble(
    sessions: &[Session],
    memos: &mut HashMap<String, Memo>,
    mut asks: Vec<LiveAsk>,
    names: &HashMap<String, String>,
    server: String,
    now: i64,
) -> Reading {
    let mut lines: Vec<LiveLine> = Vec::new();
    for session in sessions {
        let memo = memos.entry(session.id.clone()).or_default();
        let Some(mood) = memo.settle(mood(session), now) else { continue };
        let active = matches!(mood, LiveMood::Working | LiveMood::Asking);
        // Sans nom choisi, une copie de travail porte celui de son projet.
        let folder = names.get(&session.id).map(String::as_str).or_else(|| {
            let path = session.project_path.as_ref().unwrap_or(&session.cwd);
            path.rsplit('/').find(|part| !part.is_empty())
        });
        let running = session.agents.iter().filter(|agent| agent.state == ToolState::Running);
        // Lancé à la main dans un terminal, un agent se montre comme les autres.
        let (kind, assistant) = match session.agent.as_ref().map(|agent| agent.tool.as_str()) {
            Some("claude") => (SessionKind::Claude, None),
            Some("codex") => (SessionKind::Codex, None),
            Some(tool) => (SessionKind::Assistant, Some(tool.to_owned())),
            None => (session.kind, session.assistant.clone()),
        };
        lines.push(LiveLine {
            session: session.id.clone(),
            name: cut(session.title.as_deref().unwrap_or(&session.name), NAME_LIMIT).0,
            folder: folder.map(|folder| cut(folder, NAME_LIMIT).0),
            kind,
            assistant,
            mood,
            since_ms: memo.since_ms,
            step: memo.step.as_ref().filter(|_| active).map(|(_, step)| step.clone()),
            tasks: memo.progress().filter(|_| active),
            agents: count(running.count()),
            worked_ms: memo.worked_ms.filter(|_| !active),
        });
    }
    let of = |mood: LiveMood| count(lines.iter().filter(|line| line.mood == mood).count());
    let (working, waiting) = (of(LiveMood::Working), of(LiveMood::Asking));
    // La plus pressante d'abord ; à égalité, celle dont l'état a changé en dernier.
    lines
        .sort_by(|left, right| right.mood.cmp(&left.mood).then(right.since_ms.cmp(&left.since_ms)));
    let more = count(lines.len().saturating_sub(LINES));
    lines.truncate(LINES);
    asks.sort_by_key(|ask| ask.at_ms);
    let others = count(asks.len().saturating_sub(1));
    for ask in &mut asks {
        ask.others = others;
    }
    let live =
        Live { at_ms: now, server, working, waiting, lines, more, ask: asks.first().cloned() };
    let led = sessions.iter().filter(|session| session.lead.is_some());
    Reading { live, asks, led: led.map(|session| session.id.clone()).collect() }
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

/// Texte assez court pour être lu en entier, sinon son début. Vrai s'il a été coupé.
fn whole(text: &str) -> (String, bool) {
    let text = text.trim();
    let lines: Vec<&str> = text.lines().take(ASK_LINES).collect();
    let (shown, cut_short) = cut(&lines.join("\n"), ASK_LIMIT);
    (shown, cut_short || text.lines().count() > ASK_LINES)
}

fn ask(session: &Session, request: &ChatRequest) -> LiveAsk {
    let content = match &request.content {
        RequestContent::Approval { tool, choices, .. } => {
            let subject = tool.subject.as_deref().map(whole);
            let sum = |of: fn(&FileChange) -> u32| {
                (!tool.files.is_empty()).then(|| tool.files.iter().map(of).sum())
            };
            LiveAskContent::Approval {
                action: tool.action,
                tool: cut(&tool.name, NAME_LIMIT).0,
                title: tool
                    .title
                    .as_deref()
                    .and_then(first_line)
                    .map(|line| cut(line, STEP_LIMIT).0),
                // Sans objet affichable, rien ne dit ce qui serait accepté.
                partial: request.terminal || subject.as_ref().is_none_or(|(_, cut)| *cut),
                subject: subject.map(|(text, _)| text),
                added: sum(|file| file.added),
                removed: sum(|file| file.removed),
                choices: choices.clone(),
            }
        }
        RequestContent::Questions { questions } => {
            let first = questions.first();
            let (text, long) = first.map(|one| whole(&one.question)).unwrap_or_default();
            let options = first.map_or(&[][..], |one| one.options.as_slice());
            let shown: Vec<(String, bool)> =
                options.iter().take(OPTIONS).map(|one| cut(&one.label, OPTION_LIMIT)).collect();
            let simple = first.is_some_and(|one| !one.multiple && !one.secret);
            LiveAskContent::Question {
                id: first.map(|one| one.id.clone()).unwrap_or_default(),
                text,
                partial: request.terminal
                    || long
                    || !simple
                    || questions.len() != 1
                    || options.is_empty()
                    || options.len() > OPTIONS
                    // La réponse est le libellé exact de l'option : coupé, il ne répondrait à rien.
                    || shown.iter().any(|(_, cut)| *cut),
                options: shown.into_iter().map(|(label, _)| label).collect(),
            }
        }
        RequestContent::Folder { path, choices } => {
            LiveAskContent::Folder { path: path.clone(), choices: choices.clone() }
        }
        RequestContent::Plan { plan, choices } => {
            let (excerpt, partial) = whole(plan);
            LiveAskContent::Plan { excerpt, choices: choices.clone(), partial }
        }
    };
    LiveAsk {
        session: session.id.clone(),
        request: request.id.clone(),
        at_ms: request.at_ms,
        content,
        others: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use merja_protocol::chat::{ChatItem, ChatState, ChatTask, ChatTool, ToolAction};
    use merja_protocol::chat::{ChatQuestion, QuestionOption};
    use merja_protocol::sessions::{ChatAccess, LiveAgent};

    fn session(id: &str, working: bool, waiting: bool) -> Session {
        Session {
            id: id.into(),
            name: "Claude Code".into(),
            kind: SessionKind::Claude,
            assistant: None,
            agent: None,
            tool_left: false,
            permission_mode: None,
            model: None,
            effort: None,
            waiting_kind: None,
            waiting_since_ms: None,
            state: SessionState::Running,
            cwd: "/home/x/worktrees/boutique-tarifs".into(),
            project_path: Some("/home/x/projets/boutique".into()),
            lead: None,
            team: false,
            account_id: None,
            conversation_id: None,
            foreground: None,
            title: None,
            waiting,
            working: Some(working),
            limited: false,
            agents: Vec::new(),
            queued: 0,
            queue_hold: None,
            waits: 0,
            recap: false,
            topic: false,
            continues: None,
            cols: 80,
            rows: 24,
            viewers: 0,
            created_at_ms: 0,
            last_activity_ms: None,
        }
    }

    fn tool(subject: Option<&str>, tasks: Vec<ChatTask>) -> ChatTool {
        ChatTool {
            name: "Bash".into(),
            action: ToolAction::Command,
            state: ToolState::Running,
            title: None,
            subject: subject.map(str::to_owned),
            output: None,
            output_truncated: false,
            duration_ms: None,
            files: Vec::new(),
            agent_id: None,
            tasks,
            answers: Vec::new(),
            exit_code: None,
            cwd: None,
        }
    }

    fn chat(items: Vec<ChatItem>) -> Chat {
        Chat {
            state: ChatState::Ready,
            epoch: "e".into(),
            revision: 3,
            full: true,
            has_earlier: false,
            items,
            removed: Vec::new(),
            busy: true,
            requests: Vec::new(),
            agents: Vec::new(),
        }
    }

    fn item(order: u64, content: ChatContent) -> ChatItem {
        ChatItem { id: order.to_string(), order, at_ms: Some(1_000), content }
    }

    fn read(sessions: &[Session], memos: &mut HashMap<String, Memo>, now: i64) -> Live {
        assemble(sessions, memos, Vec::new(), &HashMap::new(), "vps".into(), now).live
    }

    #[test]
    fn a_chosen_name_replaces_the_folder_of_its_own_worktree_only() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let (project, nested) = (home.join("boutique"), home.join("boutique/.copies/essai"));
        for folder in [&project, &nested] {
            std::fs::create_dir_all(folder.join("src")).unwrap();
            std::fs::create_dir_all(folder.join(".git")).unwrap();
        }
        let at = |id: &str, folder: &Path| Session {
            cwd: folder.join("src").to_string_lossy().into_owned(),
            project_path: None,
            ..session(id, true, false)
        };
        let sessions = [at("a", &project), at("b", &nested)];
        let label = |name: Option<&str>| WorktreeLabel { name: name.map(Into::into), note: None };
        let labels = BTreeMap::from([(project, label(Some("En ligne"))), (nested, label(None))]);

        let names = chosen(&sessions, &labels);
        assert_eq!(names, HashMap::from([("a".to_owned(), "En ligne".to_owned())]));
        let live =
            assemble(&sessions, &mut HashMap::new(), Vec::new(), &names, "vps".into(), 10_000).live;
        let folder =
            |id: &str| live.lines.iter().find(|line| line.session == id).unwrap().folder.as_deref();
        assert_eq!((folder("a"), folder("b")), (Some("En ligne"), Some("src")));
    }

    #[test]
    fn a_question_comes_before_a_longer_work_and_an_end_is_noticed() {
        let mut memos = HashMap::new();
        let live = read(&[session("a", true, false), session("b", true, true)], &mut memos, 10_000);
        assert_eq!((live.working, live.waiting), (1, 1));
        assert_eq!(live.lines[0].session, "b");
        assert_eq!(live.lines[0].folder.as_deref(), Some("boutique"));

        let live = read(&[session("a", false, false)], &mut memos, 70_000);
        assert_eq!((live.lines[0].mood, live.lines[0].worked_ms), (LiveMood::Done, Some(60_000)));
        let live = read(&[session("a", false, false)], &mut memos, 71_000);
        assert_eq!(live.lines[0].since_ms, 70_000);
        let later = 70_000 + DONE_SHOWN_MS + 1;
        assert!(read(&[session("a", false, false)], &mut memos, later).lines.is_empty());

        // Lancé à la main dans un terminal, Vibe se montre comme Vibe.
        let mut shell = session("c", true, false);
        shell.kind = SessionKind::Shell;
        shell.agent = Some(LiveAgent {
            tool: "vibe".into(),
            name: "Mistral Vibe".into(),
            account_id: None,
            config_dir: None,
            conversation_id: None,
            chat: ChatAccess::Available,
        });
        let line = read(&[shell], &mut HashMap::new(), 1_000).lines.remove(0);
        assert_eq!((line.kind, line.assistant.as_deref()), (SessionKind::Assistant, Some("vibe")));
    }

    #[test]
    fn a_question_does_not_restart_the_clock_of_the_work() {
        let mut memos = HashMap::new();
        read(&[session("a", true, false)], &mut memos, 10_000);
        read(&[session("a", true, true)], &mut memos, 20_000);
        let live = read(&[session("a", true, false)], &mut memos, 30_000);
        assert_eq!(live.lines[0].since_ms, 10_000);
    }

    /// La carte d'un changement de sujet fait attendre l'utilisateur une fois l'outil au repos,
    /// sans rien à quoi répondre hors de l'app.
    #[test]
    fn a_topic_card_waits_once_the_tool_rests_and_asks_nothing() {
        let carded = |working| Session { topic: true, ..session("a", working, false) };
        let mut memos = HashMap::new();
        let live = read(&[carded(true)], &mut memos, 1_000);
        assert_eq!(live.lines[0].mood, LiveMood::Working);
        let live = read(&[carded(false)], &mut memos, 2_000);
        assert_eq!((live.lines[0].mood, live.waiting), (LiveMood::Asking, 1));
        assert!(live.ask.is_none());
    }

    #[test]
    fn a_session_that_never_worked_is_silent() {
        assert!(read(&[session("a", false, false)], &mut HashMap::new(), 1).lines.is_empty());
    }

    #[test]
    fn progress_comes_from_the_tool_and_dies_with_the_next_prompt() {
        let tasks = |done: usize| {
            let state = |index| if index < done { TaskState::Done } else { TaskState::Pending };
            (0..3).map(|index| ChatTask { label: "x".into(), state: state(index) }).collect()
        };
        let mut memo = Memo::default();
        memo.learn(&chat(vec![item(
            1,
            ChatContent::Tool(tool(Some("npm test\nautre"), tasks(3))),
        )]));
        assert_eq!(memo.progress().map(|tasks| (tasks.done, tasks.total)), Some((3, 3)));
        assert_eq!(memo.step.as_ref().unwrap().1.text.as_deref(), Some("npm test"));
        let mut next = chat(vec![item(2, ChatContent::User { text: "suite".into(), images: 0 })]);
        next.full = false;
        memo.learn(&next);
        assert_eq!(memo.progress(), None);
    }

    fn asked(content: RequestContent) -> LiveAskContent {
        let request =
            ChatRequest { id: "r".into(), at_ms: 0, agent_id: None, content, terminal: false };
        ask(&session("a", true, true), &request).content
    }

    fn approval(subject: Option<&str>) -> LiveAskContent {
        let tool = Box::new(tool(subject, Vec::new()));
        asked(RequestContent::Approval { tool, reason: None, choices: Vec::new() })
    }

    #[test]
    fn what_cannot_be_read_whole_is_marked_partial() {
        let partial = |content: &LiveAskContent| match content {
            LiveAskContent::Approval { partial, .. }
            | LiveAskContent::Question { partial, .. }
            | LiveAskContent::Plan { partial, .. } => *partial,
            LiveAskContent::Folder { .. } => false,
        };
        assert!(!partial(&approval(Some("npm test"))));
        assert!(partial(&approval(Some(&"x".repeat(ASK_LIMIT + 1)))));
        assert!(partial(&approval(Some("un\ndeux\ntrois\nrm -rf ~"))));
        assert!(partial(&approval(None)));

        let question = |label: &str, multiple| {
            let option = QuestionOption { label: label.into(), description: None, preview: None };
            asked(RequestContent::Questions {
                questions: vec![ChatQuestion {
                    id: "q".into(),
                    header: None,
                    question: "Laquelle ?".into(),
                    options: vec![option],
                    multiple,
                    free_text: true,
                    secret: false,
                }],
            })
        };
        assert!(!partial(&question("Bleu", false)));
        assert!(partial(&question("Bleu", true)));
        assert!(partial(&question(&"b".repeat(OPTION_LIMIT + 1), false)));
        // Une demande qui ne se règle qu'au terminal n'a pas de bouton hors de l'app.
        let tool = Box::new(tool(Some("npm test"), Vec::new()));
        let content = RequestContent::Approval { tool, reason: None, choices: Vec::new() };
        let request =
            ChatRequest { id: "r".into(), at_ms: 0, agent_id: None, content, terminal: true };
        assert!(partial(&ask(&session("a", true, true), &request).content));
    }
}
