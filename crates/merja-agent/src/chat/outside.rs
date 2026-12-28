//! Agents qui n'ont ni hook ni protocole pour Merja : Mistral Vibe et Gemini, et ceux lancés à la main
//! dans un terminal.
//!
//! Le fil vient de leur journal, l'attente de ce qu'ils notent d'eux-mêmes, et les réponses passent par
//! le clavier. Une demande que Merja ne sait pas traiter est montrée quand même : elle se règle dans
//! le terminal.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use merja_protocol::chat::{
    ChatQuestion, ChatReply, ChatRequest, ChatState, ChatTool, RequestContent, ToolAction,
    ToolState,
};
use merja_protocol::sessions::WaitingKind;
use merja_protocol::system::Topic;

use super::dialog::{self, Dialog};
use super::reader::{Asking, Gemini, Open, Reader, Vibe};
use super::thread::Thread;
use super::{Answered, FORGOTTEN, Inner, UNHEARD, closed, lock, shown};
use crate::error::{ApiError, ApiResult};
use crate::present::{self, GEMINI, Tool, VIBE};
use crate::sessions::{Asked, Watched};
use crate::util::now_ms;

/// Le temps que l'outil redessine après une touche.
const REDRAW: Duration = Duration::from_millis(150);
const TRIES: usize = 12;
/// Passer d'une question à la suivante prend plus longtemps.
const TURN: Duration = Duration::from_millis(600);

/// Demande montrée, et le dialogue sur lequel elle s'appuie.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    pub request: ChatRequest,
    pub dialog: Option<Dialog>,
    /// La question vient de l'écran : d'autres peuvent suivre, chacune sera une nouvelle demande.
    pub partial: bool,
}

#[derive(Debug)]
pub(super) struct Outside {
    pub thread: Thread,
    tool: Tool,
    conversation: Option<String>,
    reader: Option<Reader>,
    pub read_at: Instant,
    announced: u64,
    pub shown: Option<Shown>,
    /// Demande à laquelle l'app vient de répondre, tant que l'outil ne l'a pas noté.
    replied: Option<String>,
    /// Depuis quand Gemini attend, d'après son titre.
    pub since_ms: Option<i64>,
    ready: bool,
    opened_at_ms: i64,
    /// Il a travaillé depuis qu'il tourne : les questions de démarrage sont passées.
    pub worked: bool,
    asked: Option<Asked>,
}

/// Ce que Gemini annonce dans le titre du terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Title {
    Ready,
    Working,
    Asking,
}

fn title(info: &Watched) -> Option<Title> {
    let title = info.hub.as_ref()?.title()?;
    if title.starts_with("Ready (") {
        Some(Title::Ready)
    } else if title.starts_with("Action Required") {
        Some(Title::Asking)
    } else if title.starts_with("Working") {
        Some(Title::Working)
    } else {
        None
    }
}

fn kind_of(request: &ChatRequest) -> WaitingKind {
    match request.content {
        RequestContent::Questions { .. } => WaitingKind::Question,
        RequestContent::Folder { .. } => WaitingKind::Startup,
        RequestContent::Approval { .. } | RequestContent::Plan { .. } => WaitingKind::Permission,
    }
}

/// Ce qui est attendu, d'après la plus ancienne demande.
pub(super) fn awaited(requests: &[ChatRequest]) -> Option<Asked> {
    requests.first().map(|one| Asked { kind: kind_of(one), since_ms: one.at_ms })
}

/// Question posée avant toute conversation, quelle qu'elle soit.
pub(super) fn startup(request: &ChatRequest) -> Asked {
    Asked { kind: WaitingKind::Startup, since_ms: request.at_ms }
}

/// Appel qui ne porte que ce que l'écran en dit.
fn bare(name: &str, heading: &[String]) -> ChatTool {
    ChatTool {
        name: name.to_owned(),
        action: ToolAction::Other,
        state: ToolState::Running,
        title: heading.first().cloned(),
        // Ce que toutes les apps montrent avant d'accorder : le texte exact de la demande.
        subject: (heading.len() > 1).then(|| heading[1..].join("\n")),
        output: None,
        output_truncated: false,
        duration_ms: None,
        files: Vec::new(),
        agent_id: None,
        tasks: Vec::new(),
        answers: Vec::new(),
        exit_code: None,
        cwd: None,
    }
}

/// Demande lue seulement à l'écran. `terminal` : l'app la montre sans pouvoir y répondre.
pub(super) fn from_screen(id: String, at_ms: i64, tool: &str, dialog: Option<Dialog>) -> Shown {
    let heading = dialog.as_ref().map(|one| one.heading.as_slice()).unwrap_or_default();
    // Une demande dont le début est sorti de l'écran ne s'accorde pas d'ici.
    let seen = dialog.as_ref().filter(|one| one.whole);
    let choices = seen.map(Dialog::approvals).unwrap_or_default();
    let terminal = choices.is_empty();
    let tool = Box::new(bare(tool, heading));
    let content = RequestContent::Approval { tool, reason: None, choices };
    let request = ChatRequest { id, at_ms, agent_id: None, content, terminal };
    Shown { request, dialog, partial: false }
}

/// Question lue à l'écran. Son identifiant suit ce qui est affiché : la suivante en a un autre.
pub(super) fn question(at_ms: i64, dialog: Dialog) -> Option<Shown> {
    let question = dialog.question()?;
    let id = format!("screen:{at_ms}:{}", dialog.mark());
    let content = RequestContent::Questions { questions: vec![question] };
    let request = ChatRequest { id, at_ms, agent_id: None, content, terminal: false };
    Some(Shown { request, dialog: Some(dialog), partial: true })
}

/// Peut-on répondre à ces questions au clavier ? Leur texte doit être à l'écran.
pub(super) fn answerable(tool: Tool, questions: &[ChatQuestion], dialog: &Dialog) -> bool {
    let simple = questions.len() == 1 && !questions[0].multiple;
    // Seul l'enchaînement de Claude Code a été observé.
    (simple || tool == Tool::Claude) && questions.iter().any(|question| dialog.asks(question))
}

/// Demande connue par le journal, complétée par ce que l'écran permet d'y répondre.
pub(super) fn from_journal(tool: Tool, open: &Open, dialog: Option<Dialog>) -> Shown {
    let (content, terminal) = match &open.asking {
        Asking::Questions(questions) => {
            let known = dialog.as_ref().is_some_and(|one| answerable(tool, questions, one));
            (RequestContent::Questions { questions: questions.clone() }, !known)
        }
        Asking::Approval { tool, reason } => {
            let mut tool = tool.clone();
            let mut seen = dialog.as_ref();
            if let Some(dialog) = &dialog {
                // Le journal et l'écran parlent-ils de la même chose ? Sinon, l'écran a raison : c'est à
                // lui qu'on répond.
                let subject = tool.subject.as_deref().map(|text| {
                    let one = !text.contains(char::is_whitespace);
                    text.rsplit('/').next().filter(|name| one && !name.is_empty()).unwrap_or(text)
                });
                if !subject.is_some_and(|subject| dialog.cites(subject)) {
                    *tool = bare(&tool.name, &dialog.heading);
                    seen = seen.filter(|one| one.whole);
                }
            }
            let choices = seen.map(Dialog::approvals).unwrap_or_default();
            let terminal = choices.is_empty();
            (RequestContent::Approval { tool, reason: reason.clone(), choices }, terminal)
        }
    };
    let (id, at_ms) = (open.id.clone(), open.at_ms);
    let request = ChatRequest { id, at_ms, agent_id: None, content, terminal };
    Shown { request, dialog, partial: false }
}

impl Outside {
    pub fn new(tool: Tool) -> Self {
        Self {
            thread: Thread::default(),
            tool,
            conversation: None,
            reader: None,
            read_at: Instant::now(),
            announced: 0,
            shown: None,
            replied: None,
            since_ms: None,
            ready: false,
            opened_at_ms: 0,
            worked: false,
            asked: None,
        }
    }

    /// Lit ce qui est nouveau. Vrai si l'écran doit être regardé.
    fn refresh(&mut self, info: &Watched, home: &std::path::Path) -> bool {
        let journal = info.journal.clone().or_else(|| {
            // Une session interrompue n'a plus de processus pour le dire.
            let id = info.conversation_id.as_ref()?;
            if self.conversation.as_ref() == Some(id) && self.reader.is_some() {
                return None;
            }
            present::kept(self.tool, id, &info.cwd, home)
        });
        if let Some(path) = journal
            && self.reader.as_ref().is_none_or(|reader| reader.path() != path)
        {
            if self.reader.is_some() {
                self.thread.reset();
            }
            self.reader = Some(match self.tool {
                Tool::Assistant(VIBE) => Reader::Vibe(Vibe::new(path)),
                _ => Reader::Gemini(Gemini::new(path)),
            });
        }
        self.conversation.clone_from(&info.conversation_id);
        if let Some(reader) = &mut self.reader {
            reader.read(&mut self.thread, &info.cwd);
        }

        let running = info.hub.is_some() && !info.quit;
        if self.opened_at_ms != info.reopened_at_ms {
            // Rouvert entre deux lectures : l'outil démarre à nouveau.
            self.opened_at_ms = info.reopened_at_ms;
            (self.ready, self.worked) = (false, false);
        }
        let title = title(info).filter(|_| running);
        let takes = info.hub.as_ref().is_some_and(|hub| hub.tracked().takes_paste());
        self.ready = running
            && (self.ready
                || takes
                    && match self.tool {
                        // Le verrou de la conversation n'existe qu'une fois l'outil prêt.
                        Tool::Assistant(VIBE) => info.journal.is_some(),
                        _ => title.is_some() || info.journal.is_some(),
                    });
        let open = self.reader.as_ref().and_then(Reader::open).filter(|_| running);
        let asking = open.is_some() || title == Some(Title::Asking);
        let noted = self.reader.as_ref().and_then(Reader::busy);
        let busy = running
            && match self.tool {
                Tool::Assistant(VIBE) => noted == Some(true),
                _ => matches!(title, Some(Title::Working | Title::Asking)),
            };
        self.worked = running && (self.worked || busy || asking);
        self.thread.set_busy(busy);
        self.thread.set_state(if info.hub.is_none() {
            ChatState::Interrupted
        } else if info.quit {
            ChatState::Closed
        } else if self.ready {
            ChatState::Ready
        } else {
            ChatState::Starting
        });
        if asking {
            self.since_ms.get_or_insert_with(now_ms);
        } else {
            (self.since_ms, self.shown, self.replied) = (None, None, None);
        }
        asking
    }

    /// Demande en cours, avec le dialogue lu à l'écran.
    fn ask(&mut self, dialog: Option<Dialog>) {
        let since = self.since_ms.unwrap_or_else(now_ms);
        let open = self.reader.as_ref().and_then(Reader::open);
        let next = match open {
            Some(open) => from_journal(self.tool, open, dialog),
            None => {
                // Une autre demande a pu suivre la première sans que le titre change.
                let known = self.shown.as_ref().filter(|known| match (&known.dialog, &dialog) {
                    (Some(before), Some(now)) => before.same(now),
                    _ => true,
                });
                let (id, at) = known.map_or_else(
                    || (format!("screen:{}", now_ms()), since),
                    |known| (known.request.id.clone(), known.request.at_ms),
                );
                from_screen(id, at, self.tool.name(), dialog)
            }
        };
        if self.replied.as_ref() == Some(&next.request.id) {
            self.shown = None;
            return;
        }
        self.replied = None;
        // L'écran se redessine : une lecture manquée ne retire pas une demande déjà complète. Et le
        // journal précède l'écran : le terminal n'est proposé que si rien d'autre ne vient.
        let known = self
            .shown
            .as_ref()
            .is_some_and(|known| known.request.id == next.request.id && !known.request.terminal);
        let early = now_ms() - since < i64::try_from(UNHEARD.as_millis()).unwrap_or(0);
        if !next.request.terminal || !(known || early) {
            self.shown = Some(next);
        }
    }

    fn publish(&mut self) -> bool {
        let requests: Vec<ChatRequest> =
            self.shown.iter().map(|shown| shown.request.clone()).collect();
        self.asked = awaited(&requests);
        self.thread.set_requests(requests);
        let changed = self.thread.revision() != self.announced;
        self.announced = self.thread.revision();
        changed
    }
}

impl Inner {
    /// Suivis même sans lecteur : une demande doit se voir.
    pub(super) async fn follow_outside(self: &Arc<Self>) {
        for session in self.sessions.list() {
            let Some(info) = self.sessions.watched(&session.id) else { continue };
            let Some(tool @ Tool::Assistant(GEMINI | VIBE)) = info.tool else {
                lock(&self.watch(&session.id)).outside = None;
                continue;
            };
            let _ = self.refresh_outside(&session.id, tool, info, false).await;
        }
    }

    pub(super) async fn refresh_outside(
        self: &Arc<Self>,
        id: &str,
        tool: Tool,
        info: Watched,
        reading: bool,
    ) -> ApiResult<()> {
        let watch = self.watch(id);
        let running = info.hub.is_some() && !info.quit;
        let home = self.paths.home.clone();
        let inside = Arc::clone(&watch);
        let asking = tokio::task::spawn_blocking(move || {
            let mut watch = lock(&inside);
            if watch.outside.as_ref().is_some_and(|view| view.tool != tool) {
                watch.outside = None;
            }
            // Fermée et oubliée, elle attend un lecteur.
            if watch.outside.is_none() && !running && !reading {
                return None;
            }
            let view = watch.outside.get_or_insert_with(|| Outside::new(tool));
            if reading {
                view.read_at = Instant::now();
            } else if !running && view.read_at.elapsed() > FORGOTTEN {
                watch.outside = None;
                return None;
            }
            Some(view.refresh(&info, &home))
        });
        let asking = asking
            .await
            .map_err(|error| ApiError::internal("the conversation could not be read", error))?;
        let Some(asking) = asking else { return Ok(()) };
        let dialog = if asking {
            self.capture(id).await.and_then(|screen| dialog::read(&screen))
        } else {
            None
        };
        let (changed, asked, busy) = {
            let mut watch = lock(&watch);
            let Some(view) = watch.outside.as_mut() else { return Ok(()) };
            if asking {
                view.ask(dialog);
            }
            (view.publish(), view.asked, view.thread.busy())
        };
        if running {
            let folder = self.folder(id);
            let asked = folder.as_ref().map(startup).or(asked);
            self.sessions.set_waiting(id, asked);
            self.sessions.set_work(id, Some(busy), false, shown(&[]));
        }
        if changed {
            self.events.changed(Topic::Chat, Some(id.to_owned()));
        }
        Ok(())
    }

    async fn dialog(&self, session: &str) -> Option<Dialog> {
        self.capture(session).await.and_then(|screen| dialog::read(&screen))
    }

    /// L'outil tient-il encore le terminal ? Sinon, le shell exécuterait ce qui suit.
    async fn held(&self, session: &str) -> ApiResult<()> {
        if self.sessions.holds_terminal(session).await { Ok(()) } else { Err(closed()) }
    }

    /// Attend que l'écran montre un dialogue qui convient.
    async fn until(&self, session: &str, fits: impl Fn(&Dialog) -> bool) -> ApiResult<Dialog> {
        for _ in 0..TRIES {
            if let Some(dialog) = self.dialog(session).await.filter(&fits) {
                return Ok(dialog);
            }
            tokio::time::sleep(REDRAW).await;
        }
        Err(moved())
    }

    /// Répond au clavier. Rien ne part si l'écran ne montre plus cette demande, ou si l'outil n'est
    /// plus là : le shell exécuterait la réponse.
    pub(super) async fn answer(
        &self,
        session: &str,
        shown: &Shown,
        reply: ChatReply,
    ) -> ApiResult<Option<String>> {
        if shown.request.terminal {
            return Err(ApiError::conflict(
                "terminal_only",
                "this request can only be answered in the terminal",
            ));
        }
        let _turn = self.sending.lock().await;
        let expected = shown.dialog.as_ref().ok_or_else(closed)?;
        self.held(session).await?;
        match (&shown.request.content, reply) {
            (
                RequestContent::Approval { choices, .. } | RequestContent::Plan { choices, .. },
                ChatReply::Choice { id, message },
            ) => {
                if !choices.iter().any(|choice| choice.id == id) {
                    return Err(ApiError::invalid("invalid_reply", "unknown choice"));
                }
                let dialog = self.until(session, |dialog| dialog.same(expected)).await?;
                let number = dialog.number(&id).ok_or_else(moved)?;
                self.press(session, &number.to_string()).await?;
                let message = message.filter(|text| id == "deny" && !text.trim().is_empty());
                Ok(message)
            }
            (RequestContent::Questions { .. }, ChatReply::Dismiss) => {
                self.until(session, |dialog| dialog.same(expected)).await?;
                self.press(session, "Escape").await?;
                Ok(None)
            }
            (RequestContent::Questions { questions }, ChatReply::Answers { answers }) => {
                self.fill(session, questions, &answers, shown.partial).await?;
                Ok(None)
            }
            _ => Err(ApiError::invalid("invalid_reply", "this reply does not fit the request")),
        }
    }

    /// Remplit les questions une à une, puis envoie.
    async fn fill(
        &self,
        session: &str,
        questions: &[ChatQuestion],
        answers: &BTreeMap<String, Vec<String>>,
        partial: bool,
    ) -> ApiResult<()> {
        let invalid = |message: &str| ApiError::invalid("invalid_reply", message);
        // Tout est vérifié avant la première touche : une réponse à moitié saisie serait pire.
        let mut plan = Vec::new();
        for question in questions {
            let given: Vec<&str> = answers
                .get(&question.id)
                .into_iter()
                .flatten()
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .collect();
            if given.is_empty() {
                return Err(invalid("every question needs an answer"));
            }
            if given.len() > 1 && !question.multiple {
                return Err(invalid("only one answer is allowed"));
            }
            let place =
                |value: &&str| question.options.iter().position(|option| option.label == **value);
            let known: Vec<Option<usize>> = given.iter().map(place).collect();
            let free = known.iter().filter(|one| one.is_none()).count();
            if free > 1 || (free == 1 && question.multiple) {
                return Err(ApiError::conflict(
                    "terminal_only",
                    "this answer can only be given in the terminal",
                ));
            }
            plan.push((question, given, known));
        }
        for (question, given, known) in &plan {
            let dialog = self.until(session, |dialog| dialog.asks(question)).await?;
            if question.multiple {
                self.tick(session, question, known).await?;
                // La flèche passe à la suite sans rien cocher.
                self.press(session, "Right").await?;
                tokio::time::sleep(TURN).await;
                continue;
            }
            match known[0] {
                Some(index) => {
                    let option = dialog.option(question, index).ok_or_else(moved)?;
                    self.press(session, &option.number.to_string()).await?;
                }
                None => {
                    let free = dialog.free().ok_or_else(moved)?;
                    self.press(session, &free.number.to_string()).await?;
                    tokio::time::sleep(TURN).await;
                    // Parti entre deux touches, l'outil laisserait le shell exécuter la réponse.
                    self.held(session).await?;
                    self.type_text(session, &super::pasteable(given[0])?, true).await?;
                    tokio::time::sleep(REDRAW).await;
                    self.held(session).await?;
                    self.press(session, "Enter").await?;
                }
            }
            tokio::time::sleep(TURN).await;
        }
        let several = questions.len() > 1 || questions.iter().any(|question| question.multiple);
        if several && !partial {
            let dialog = self.until(session, |dialog| dialog.submit().is_some()).await?;
            let submit = dialog.submit().ok_or_else(moved)?;
            self.press(session, &submit.number.to_string()).await?;
        }
        Ok(())
    }

    /// Coche exactement ces réponses, en relisant l'écran après chaque touche.
    async fn tick(
        &self,
        session: &str,
        question: &ChatQuestion,
        wanted: &[Option<usize>],
    ) -> ApiResult<()> {
        for index in 0..question.options.len() {
            let dialog = self.until(session, |dialog| dialog.asks(question)).await?;
            let option = dialog.option(question, index).ok_or_else(moved)?;
            let on = wanted.contains(&Some(index));
            if option.checked.ok_or_else(moved)? == on {
                continue;
            }
            self.press(session, &option.number.to_string()).await?;
            self.until(session, |dialog| {
                let option = dialog.option(question, index);
                option.is_some_and(|option| option.checked == Some(on))
            })
            .await?;
        }
        Ok(())
    }

    /// Une réponse vient de partir : la demande ne se représente pas tant que l'outil n'a rien noté.
    pub(super) fn replied(&self, session: &str, request: &str) {
        let watch = self.watch(session);
        let mut watch = lock(&watch);
        let since_ms = watch.visitor_shown.as_ref().map_or(0, |shown| shown.request.at_ms);
        if let Some(view) = &mut watch.outside {
            view.replied = Some(request.to_owned());
            view.shown = None;
            view.publish();
        }
        let request = request.to_owned();
        watch.answered = Some(Answered { request, since_ms, at: Instant::now() });
        watch.visitor_shown = None;
        drop(watch);
        self.events.changed(Topic::Chat, Some(session.to_owned()));
    }
}

fn moved() -> ApiError {
    ApiError::conflict("request_closed", "the terminal no longer shows this request")
}
