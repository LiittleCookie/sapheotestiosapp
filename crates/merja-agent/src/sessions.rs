//! Sessions de terminal : ce que Merja en retient, et leur cycle de vie.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use merja_protocol::queue::QueueHold;
use merja_protocol::sessions::{
    ChatAccess, CreateSession, LiveAgent, PermissionMode, ScreenText, Session, SessionAgent,
    SessionKind, SessionState, SetSize, WaitingKind,
};
use merja_protocol::system::Topic;
use merja_protocol::tools::ToolId;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::accounts::{AccountRef, default_dir};
use crate::assistants;
use crate::auth::clean_name;
use crate::chat::claude::transcript;
use crate::chat::codex::bridge::{self, Linked};
use crate::chat::codex::loaded;
use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::events::Events;
use crate::options::{self, Wanted};
use crate::paths::Paths;
use crate::present::{self, Doing, GEMINI, Memory, Present, Table, Tool, VIBE};
use crate::service::Service;
use crate::tmux::filter::Tracked;
use crate::tmux::hub::{Ended, Hub, Notice, Start};
use crate::tmux::screen;
use crate::tmux::server::{NewSession, Tmux};
use crate::traits;
use crate::upkeep::Target;
use crate::usage::{SESSION_VARIABLE, SessionLink, forget_link, linked_conversation};
use crate::util::{expand_home, now_ms, random_hex, read_json, uuid, write_json};
use crate::weight::cuts;
use crate::{accounts, dropbox, git, github, images, launch, needs, process, team, tools};

const PREFIX: &str = "r-";
const DEFAULT_SIZE: (u16, u16) = (120, 32);
/// Temps laissé à un outil pour se fermer.
const LEAVING: Duration = Duration::from_secs(5);

/// Où en est la conversation d'une session.
#[derive(Debug, Clone)]
pub struct Seat {
    pub running: bool,
    pub config_dir: Option<PathBuf>,
    pub conversation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    name: String,
    /// Nom choisi par l'utilisateur : le titre annoncé par l'outil ne le remplace pas.
    #[serde(default)]
    named: bool,
    kind: SessionKind,
    /// Outil du catalogue, pour le genre `assistant`.
    #[serde(default)]
    assistant: Option<String>,
    cwd: PathBuf,
    /// Même dossier dans le dépôt principal, si `cwd` est dans une copie de travail. Noté à
    /// l'ouverture : la copie peut disparaître avant la session.
    #[serde(default)]
    project: Option<PathBuf>,
    /// Session qui dirige celle-ci.
    #[serde(default)]
    lead: Option<String>,
    /// Cette session dirige une équipe.
    #[serde(default)]
    team: bool,
    /// Celle qui la dirige attend d'apprendre qu'elle a fini.
    #[serde(default)]
    owes: bool,
    account_id: Option<String>,
    /// Dossier du compte, gardé pour rouvrir la session même si le compte a été oublié.
    config_dir: Option<PathBuf>,
    conversation_id: Option<String>,
    created_at_ms: i64,
    /// Dernière réouverture. Rien de ce que l'outil faisait tourner avant n'y a survécu.
    #[serde(default)]
    reopened_at_ms: i64,
    cols: u16,
    rows: u16,
    #[serde(default)]
    tracked: Tracked,
    /// Lancée avec nos hooks : questions et autorisations passent par le chat.
    #[serde(default)]
    hooks: bool,
    /// L'outil a annoncé son démarrage.
    #[serde(default)]
    started: bool,
    /// L'outil a rendu le terminal au shell : sa conversation se lit, mais ne reçoit plus rien.
    #[serde(default)]
    quit: bool,
    /// Demandés à l'ouverture, et redonnés à la réouverture.
    #[serde(default)]
    permission_mode: Option<PermissionMode>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    /// Effort choisi en cours de route, à donner à Codex avec le prochain message.
    #[serde(default)]
    effort_next: Option<String>,
    /// Taille sous laquelle aucun client ne descend.
    #[serde(default)]
    min: (u16, u16),
    /// Taille à retrouver quand le dernier client s'en va.
    #[serde(default)]
    base: Option<(u16, u16)>,
    /// Nom aléatoire de son dossier de dépôt, voir `dropbox`.
    #[serde(default)]
    drop: Option<String>,
    /// La note sur la commande `merja` a déjà accompagné un message.
    #[serde(default)]
    noted: bool,
    /// Session dont celle-ci continue le travail.
    #[serde(default)]
    continues: Option<String>,
}

impl Record {
    /// Une session neuve, sans compte ni conversation.
    fn new(id: String, name: String, kind: SessionKind, cwd: PathBuf) -> Self {
        Self {
            id,
            name,
            named: false,
            kind,
            assistant: None,
            cwd,
            project: None,
            lead: None,
            team: false,
            owes: false,
            account_id: None,
            config_dir: None,
            conversation_id: None,
            created_at_ms: now_ms(),
            drop: random_hex(16).ok(),
            noted: false,
            continues: None,
            reopened_at_ms: 0,
            cols: DEFAULT_SIZE.0,
            rows: DEFAULT_SIZE.1,
            tracked: Tracked::default(),
            hooks: kind == SessionKind::Claude,
            started: false,
            quit: false,
            permission_mode: None,
            model: None,
            effort: None,
            effort_next: None,
            min: (0, 0),
            base: None,
        }
    }

    fn tool(&self) -> Option<Tool> {
        Tool::of(self.kind, self.assistant.as_deref())
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    /// Serveur tmux dans lequel ces sessions vivaient.
    server: Option<String>,
    sessions: Vec<Record>,
}

#[derive(Debug)]
struct Entry {
    record: Record,
    /// Absent pour une session interrompue.
    hub: Option<Arc<Hub>>,
    /// Ce qui attend une réponse.
    waiting: Option<Asked>,
    /// L'outil travaille, d'après lui-même.
    working: Option<bool>,
    /// La dernière demande a été refusée : limite du compte atteinte.
    limited: bool,
    /// Sous-agents montrés sous la session.
    agents: Vec<SessionAgent>,
    /// Demandes à la suite, et ce qui les retient.
    queue: (u32, Option<QueueHold>),
    /// Attentes en cours.
    waits: u32,
    /// Une reprise s'écrit ou attend d'être relue.
    recap: bool,
    /// Un changement de sujet attend une décision.
    topic: bool,
    /// Un changement de sujet pourrait être proposé au prochain message.
    topical: bool,
    /// Processus de départ du terminal, le même tant que la session vit.
    root: Option<u32>,
    /// Agent vu au premier plan, et son compte s'il est déclaré.
    present: Option<(Present, Option<String>)>,
    traits: traits::Known,
}

/// Ce que l'outil attend, et depuis quand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    pub kind: WaitingKind,
    pub since_ms: i64,
}

impl Entry {
    fn new(record: Record, hub: Option<Arc<Hub>>) -> Self {
        Self {
            record,
            hub,
            waiting: None,
            working: None,
            limited: false,
            agents: Vec::new(),
            queue: (0, None),
            waits: 0,
            recap: false,
            topic: false,
            topical: false,
            root: None,
            present: None,
            traits: traits::Known::default(),
        }
    }

    /// Agent que Merja n'a pas lancé lui-même : dans un shell, ou dans celui qu'un outil a laissé.
    fn visitor(&self) -> Option<&(Present, Option<String>)> {
        let left = self.record.kind == SessionKind::Shell || self.record.quit;
        self.present.as_ref().filter(|_| left && self.hub.is_some())
    }
}

/// Un outil en marche, le temps de regarder où il en est.
struct Running {
    id: String,
    kind: SessionKind,
    config_dir: Option<PathBuf>,
    quit: bool,
    root: Option<u32>,
}

impl Running {
    /// Conversation affichée (`None` : rien de nouveau) et outil parti ou non.
    fn look(self, state_dir: &Path) -> (String, Option<Option<String>>, bool) {
        let left = self.root.and_then(process::tool_left).unwrap_or(self.quit);
        if matches!(self.kind, SessionKind::Assistant | SessionKind::Shell) {
            return (self.id, None, left);
        }
        if self.kind == SessionKind::Claude {
            let conversation = linked_conversation(state_dir, &self.id);
            return (self.id, conversation.map(Some), left);
        }
        let dir = self.config_dir.as_deref();
        match bridge::linked(state_dir, &self.id) {
            Some(Linked::Open(conversation)) => (self.id, Some(Some(conversation)), left),
            // Sans journal, la conversation n'avait aucun message : rien à montrer.
            Some(Linked::Closed(last)) => {
                let kept = last.filter(|last| dir.is_some_and(|dir| bridge::resumable(dir, last)));
                (self.id, Some(kept), true)
            }
            // Sans relais, il reste les fichiers ouverts.
            None => {
                let open = self.root.zip(dir).and_then(|(root, dir)| {
                    process::codex_conversation(root, &dir.join("sessions"))
                });
                (self.id, open.map(Some), left)
            }
        }
    }
}

/// Ce que le chat a besoin de savoir d'une session.
#[derive(Debug, Clone)]
pub struct Watched {
    /// Outil dont on lit la conversation : celui de la session, ou celui reconnu dans son terminal.
    pub tool: Option<Tool>,
    /// Lancé hors de Merja : ni hook, ni relais. Son état vient de ses propres fichiers, et tout ce
    /// qu'on lui dit passe par le terminal.
    pub visitor: bool,
    /// Processus de l'outil lancé hors de Merja, avec l'heure de son départ.
    pub process: Option<(u32, u64)>,
    pub doing: Doing,
    pub journal: Option<PathBuf>,
    pub cwd: PathBuf,
    pub config_dir: Option<PathBuf>,
    pub conversation_id: Option<String>,
    pub hooks: bool,
    pub started: bool,
    pub quit: bool,
    pub reopened_at_ms: i64,
    pub hub: Option<Arc<Hub>>,
}

#[derive(Debug, Default)]
struct State {
    server: Option<String>,
    entries: BTreeMap<String, Entry>,
}

#[derive(Debug)]
pub struct Sessions {
    paths: Paths,
    tmux: Option<Tmux>,
    service: Service,
    state: Mutex<State>,
    config: Arc<Config>,
    /// Ce qu'une observation des terminaux apprend à la suivante.
    memory: Arc<Mutex<Memory>>,
    codex: tokio::sync::Mutex<loaded::Loaded>,
    /// Un seul démarrage du serveur tmux à la fois.
    starting: tokio::sync::Mutex<()>,
    /// Une session vient d'être arrêtée par la limite de son compte.
    pub limit_reached: tokio::sync::Notify,
    notices: mpsc::UnboundedSender<(String, Notice)>,
    events: Events,
}

impl Sessions {
    /// Retrouve les sessions encore vivantes et marque les autres.
    pub async fn start(
        paths: Paths,
        tmux: Option<Tmux>,
        service: Service,
        config: Arc<Config>,
        events: Events,
    ) -> std::io::Result<Arc<Self>> {
        let saved: Saved = read_json(&paths.state().join("sessions.json"))?.unwrap_or_default();
        let (notices, inbox) = mpsc::unbounded_channel();
        let sessions = Arc::new(Self {
            paths,
            tmux,
            service,
            state: Mutex::default(),
            config,
            memory: Arc::default(),
            codex: tokio::sync::Mutex::default(),
            starting: tokio::sync::Mutex::default(),
            limit_reached: tokio::sync::Notify::new(),
            notices,
            events,
        });
        sessions.restore(saved).await;
        tokio::spawn(Self::follow(Arc::downgrade(&sessions), inbox));
        tokio::spawn(Self::maintain(Arc::downgrade(&sessions)));
        Ok(sessions)
    }

    async fn restore(&self, saved: Saved) {
        let Some(tmux) = &self.tmux else {
            self.lock().entries.extend(saved.sessions.into_iter().map(interrupted));
            return;
        };
        let server = tmux.identity().await;
        let mut live = tmux.sessions().await.unwrap_or_default();
        live.retain(|session| session.name.starts_with(PREFIX));
        let same_server = server.is_some() && server == saved.server;
        let mut state = self.lock();
        for mut record in saved.sessions {
            // Session d'un agent qui ne le notait pas encore.
            record.project = record.project.or_else(|| git::in_main_worktree(&record.cwd));
            if let Some(index) = live.iter().position(|session| session.name == record.id) {
                let found = live.swap_remove(index);
                (record.cols, record.rows) = (found.cols, found.rows);
                let hub = self.connect(tmux, &record);
                state.entries.insert(record.id.clone(), Entry::new(record, hub));
            } else if !same_server {
                let (id, entry) = interrupted(record);
                state.entries.insert(id, entry);
            }
            // Même serveur mais session absente : elle s'est terminée pendant l'arrêt de l'agent.
        }
        // Le fichier d'état a pu être perdu : une session vivante n'est jamais abandonnée.
        for found in live {
            let home = self.paths.home.clone();
            let record = Record {
                cols: found.cols,
                rows: found.rows,
                ..Record::new(found.name.clone(), found.name, SessionKind::Shell, home)
            };
            let hub = self.connect(tmux, &record);
            state.entries.insert(record.id.clone(), Entry::new(record, hub));
        }
        state.server = server;
        self.save(&state);
    }

    fn connect(&self, tmux: &Tmux, record: &Record) -> Option<Arc<Hub>> {
        let start = Start {
            name: record.id.clone(),
            epoch: random_hex(8).ok()?,
            cols: record.cols,
            rows: record.rows,
            min: record.min,
            base: record.base.unwrap_or((record.cols, record.rows)),
            tracked: record.tracked.clone(),
        };
        Some(Hub::start(tmux.clone(), start, self.notices.clone()))
    }

    async fn follow(
        sessions: std::sync::Weak<Self>,
        mut inbox: mpsc::UnboundedReceiver<(String, Notice)>,
    ) {
        while let Some((id, notice)) = inbox.recv().await {
            let Some(sessions) = sessions.upgrade() else { return };
            let mut state = sessions.lock();
            let Some(entry) = state.entries.get_mut(&id) else { continue };
            // Une session rouverte porte le même nom : l'avis de l'ancien terminal ne la concerne pas.
            let current = entry.hub.as_ref().is_some_and(|hub| hub.ended().is_some());
            match notice {
                Notice::Ended(_) if !current => continue,
                Notice::Ended(Ended::Closed) => {
                    state.entries.remove(&id);
                    forget_link(&sessions.paths.state(), &id);
                    bridge::forget(&sessions.paths.state(), &id);
                    images::forget(&sessions.paths, &id);
                }
                Notice::Ended(Ended::Interrupted) => entry.hub = None,
                Notice::Resized => {
                    if let Some(hub) = &entry.hub {
                        (entry.record.cols, entry.record.rows) = hub.size();
                    }
                }
                Notice::Program => {}
            }
            if notice != Notice::Program {
                sessions.save(&state);
            }
            drop(state);
            sessions.announce(&id);
        }
    }

    /// Prévient les apps qu'une session a changé, avec ce qu'elle est devenue : elles n'ont pas à
    /// relire toute la liste.
    pub fn announce(&self, id: &str) {
        let session = self.lock().entries.get(id).map(describe);
        self.events.session(id, session);
    }

    /// Enregistre régulièrement ce qui change souvent, et suit les conversations.
    async fn maintain(sessions: std::sync::Weak<Self>) {
        for beat in 1_u32.. {
            // Le chat attend la conversation d'un Codex qui vient de démarrer.
            tokio::time::sleep(Duration::from_secs(1)).await;
            let Some(sessions) = sessions.upgrade() else { return };
            sessions.refresh_conversations().await;
            if beat.is_multiple_of(5) {
                sessions.checkpoint();
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, state: &State) {
        let saved = Saved {
            server: state.server.clone(),
            sessions: state.entries.values().map(|entry| entry.record.clone()).collect(),
        };
        if let Err(error) = write_json(&self.paths.state().join("sessions.json"), &saved) {
            tracing::error!(%error, "sessions not saved");
        }
    }

    /// Enregistre l'état des terminaux s'il a changé. Appelé aussi à l'arrêt de l'agent.
    pub fn checkpoint(&self) {
        let mut state = self.lock();
        let mut changed = false;
        for entry in state.entries.values_mut() {
            let Some(hub) = &entry.hub else { continue };
            let (tracked, base) = (hub.tracked(), Some(hub.base()));
            if tracked != entry.record.tracked || base != entry.record.base {
                (entry.record.tracked, entry.record.base) = (tracked, base);
                changed = true;
            }
        }
        if changed {
            self.save(&state);
        }
    }

    /// Terminaux en marche, avec leur processus de départ s'il est connu.
    fn terminals(&self) -> Vec<Running> {
        let state = self.lock();
        let running = state.entries.values().filter(|entry| entry.hub.is_some());
        running
            .map(|Entry { record, root, .. }| Running {
                id: record.id.clone(),
                kind: record.kind,
                config_dir: record.config_dir.clone(),
                quit: record.quit,
                root: *root,
            })
            .collect()
    }

    async fn find_roots(&self) {
        let Some(tmux) = &self.tmux else { return };
        let processes = tmux.processes().await;
        let mut state = self.lock();
        for (name, pid) in processes {
            if let Some(entry) = state.entries.get_mut(&name) {
                entry.root = Some(pid);
            }
        }
    }

    async fn root(&self, id: &str) -> Option<u32> {
        let known = || {
            let root = self.lock().entries.get(id)?.root?;
            Path::new(&format!("/proc/{root}")).exists().then_some(root)
        };
        if let Some(root) = known() {
            return Some(root);
        }
        self.find_roots().await;
        known()
    }

    /// Vrai si l'outil tient encore ce terminal. Dans le doute, non : ce qu'on y saisirait serait
    /// exécuté par le shell.
    pub async fn holds_terminal(&self, id: &str) -> bool {
        let Some(root) = self.root(id).await else { return false };
        let seen = {
            let state = self.lock();
            let Some(entry) = state.entries.get(id) else { return false };
            if entry.record.kind != SessionKind::Shell && !entry.record.quit {
                None
            } else {
                Some(entry.present.as_ref().map(|(present, _)| (present.pid, present.start)))
            }
        };
        match seen {
            None => process::tool_left(root) == Some(false),
            // Arrivé de l'extérieur : le même processus doit être au premier plan à cet instant.
            Some(Some(seen)) => {
                let front = tokio::task::spawn_blocking(move || Table::read().holder(root));
                front.await.ok().flatten() == Some(seen)
            }
            Some(None) => false,
        }
    }

    async fn refresh_conversations(&self) {
        let mut terminals = self.terminals();
        if terminals.iter().any(|one| one.root.is_none()) {
            self.find_roots().await;
            terminals = self.terminals();
        }
        if terminals.is_empty() {
            return;
        }
        let state_dir = self.paths.state();
        let home = self.paths.home.clone();
        let memory = Arc::clone(&self.memory);
        let search = tokio::task::spawn_blocking(move || {
            let roots: Vec<(String, u32)> =
                terminals.iter().filter_map(|one| Some((one.id.clone(), one.root?))).collect();
            let mut memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
            let table = Table::read();
            let present = present::look(&table, &roots, &home, &mut memory);
            let looked: Vec<_> = terminals.into_iter().map(|one| one.look(&state_dir)).collect();
            (looked, present)
        });
        let Ok((looked, mut present)) = search.await else { return };
        self.ask_codex(&looked, &mut present).await;
        let accounts = accounts::known(&self.config, &self.paths.home);
        for (id, conversation, quit) in looked {
            let seen = present.remove(&id).map(|present| {
                let account = account_of(&present, &accounts);
                (present, account)
            });
            self.settle(&id, conversation, quit, seen);
        }
        self.read_traits().await;
    }

    /// Le service de Codex connaît les conversations de ceux que Merja n'a pas lancés.
    async fn ask_codex(
        &self,
        looked: &[(String, Option<Option<String>>, bool)],
        present: &mut std::collections::HashMap<String, Present>,
    ) {
        let taken: Vec<String> = {
            let state = self.lock();
            // Quitté, il a rendu sa conversation : elle peut être reprise à la main au même endroit.
            let own = state
                .entries
                .values()
                .filter(|entry| entry.record.kind == SessionKind::Codex && !entry.record.quit);
            own.filter_map(|entry| entry.record.conversation_id.clone()).collect()
        };
        let visitors: std::collections::HashSet<&String> = {
            let state = self.lock();
            let shell = |id: &String| {
                state.entries.get(id).is_some_and(|entry| entry.record.kind == SessionKind::Shell)
            };
            looked.iter().filter(|(id, _, quit)| *quit || shell(id)).map(|(id, ..)| id).collect()
        };
        let mut unknown: Vec<&mut Present> = present
            .iter_mut()
            .filter(|(id, one)| {
                visitors.contains(id) && one.tool == Tool::Codex && one.chat == ChatAccess::Pending
            })
            .map(|(_, one)| one)
            .collect();
        let mut memory = self.codex.lock().await;
        loaded::link(&mut memory, &mut unknown, &taken).await;
    }

    fn settle(
        &self,
        id: &str,
        conversation: Option<Option<String>>,
        quit: bool,
        seen: Option<(Present, Option<String>)>,
    ) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id) else { return };
        let before = describe(entry);
        // Merja connaît déjà les siens ; pour les autres outils, seul le processus le dit.
        let native = entry.record.tool().filter(|_| !quit);
        let own = seen.as_ref().map(|(present, _)| present).filter(|one| Some(one.tool) == native);
        let conversation = match conversation {
            Some(conversation) => conversation,
            None if entry.record.kind == SessionKind::Assistant => own
                .and_then(|one| one.conversation.clone())
                .or_else(|| entry.record.conversation_id.clone()),
            None => entry.record.conversation_id.clone(),
        };
        let quit = quit && entry.record.kind != SessionKind::Shell;
        let changed = entry.record.conversation_id != conversation || entry.record.quit != quit;
        let replaced = match (&entry.present, &seen) {
            (Some((old, _)), Some((new, _))) => {
                !old.same(new) || old.conversation != new.conversation || old.chat != new.chat
            }
            (old, new) => old.is_some() != new.is_some(),
        };
        entry.record.conversation_id = conversation;
        entry.record.quit = quit;
        entry.present = seen;
        let gone = entry.record.kind == SessionKind::Shell || quit;
        if gone && (replaced || changed) {
            // Ce que faisait l'ancien n'engage pas le nouveau.
            (entry.waiting, entry.working, entry.limited) = (None, None, false);
            entry.agents.clear();
        }
        let news = describe(entry) != before;
        if changed {
            self.save(&state);
        }
        drop(state);
        if news || replaced {
            self.announce(id);
        }
        if changed || replaced {
            // Le fil change d'état sans que la conversation ait bougé.
            self.events.changed(Topic::Chat, Some(id.to_owned()));
        }
    }

    /// Mode, modèle et effort, relus dans les journaux qui ont changé.
    async fn read_traits(&self) {
        let sources: Vec<(String, Source)> = {
            let state = self.lock();
            let running = state.entries.iter().filter(|(_, entry)| entry.hub.is_some());
            running.filter_map(|(id, entry)| Some((id.clone(), entry.source()?))).collect()
        };
        let home = self.paths.home.clone();
        let read = tokio::task::spawn_blocking(move || {
            let read = sources.into_iter().map(|(id, source)| {
                // Sans journal, ce qui était connu venait d'une autre conversation.
                let known =
                    source.find(&home).map(|path| source.known.refreshed(source.tool, &path));
                (id, known.unwrap_or_default())
            });
            read.collect::<Vec<_>>()
        });
        for (id, known) in read.await.unwrap_or_default() {
            let mut state = self.lock();
            let Some(entry) = state.entries.get_mut(&id) else { continue };
            let changed = entry.traits.traits != known.traits;
            entry.traits = known;
            drop(state);
            if changed {
                self.announce(&id);
            }
        }
    }

    pub fn list(&self) -> Vec<Session> {
        let state = self.lock();
        let mut sessions: Vec<Session> = state.entries.values().map(describe).collect();
        sessions.sort_by(|left, right| {
            left.created_at_ms.cmp(&right.created_at_ms).then_with(|| left.id.cmp(&right.id))
        });
        sessions
    }

    pub fn get(&self, id: &str) -> ApiResult<Session> {
        self.lock().entries.get(id).map(describe).ok_or_else(unknown)
    }

    pub fn watched(&self, id: &str) -> Option<Watched> {
        let state = self.lock();
        let entry = state.entries.get(id)?;
        let Entry { record, hub, .. } = entry;
        if let Some((present, _)) = entry.visitor() {
            return Some(Watched {
                tool: Some(present.tool),
                visitor: true,
                process: Some((present.pid, present.start)),
                doing: present.doing.clone(),
                journal: present.journal.clone(),
                cwd: present.cwd.clone(),
                config_dir: present.config_dir.clone(),
                conversation_id: present.conversation.clone(),
                hooks: false,
                started: true,
                quit: false,
                reopened_at_ms: 0,
                hub: hub.clone(),
            });
        }
        let own = entry.present.as_ref().map(|(present, _)| present);
        let own = own.filter(|present| Some(present.tool) == record.tool() && !record.quit);
        Some(Watched {
            tool: record.tool(),
            visitor: false,
            process: None,
            doing: own.map(|present| present.doing.clone()).unwrap_or_default(),
            journal: own.and_then(|present| present.journal.clone()),
            cwd: record.cwd.clone(),
            config_dir: record.config_dir.clone(),
            conversation_id: record.conversation_id.clone(),
            hooks: record.hooks,
            started: record.started,
            quit: record.quit,
            reopened_at_ms: record.reopened_at_ms,
            hub: hub.clone(),
        })
    }

    pub fn mark_started(&self, id: &str) {
        let mut state = self.lock();
        if let Some(entry) = state.entries.get_mut(id)
            && !entry.record.started
        {
            entry.record.started = true;
            self.save(&state);
        }
    }

    pub fn set_waiting(&self, id: &str, waiting: Option<Asked>) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id).filter(|entry| entry.waiting != waiting) else {
            return;
        };
        entry.waiting = waiting;
        drop(state);
        self.announce(id);
    }

    pub fn set_queue(&self, id: &str, count: u32, hold: Option<QueueHold>) {
        let mut state = self.lock();
        let changed = |entry: &&mut Entry| entry.queue != (count, hold);
        let Some(entry) = state.entries.get_mut(id).filter(changed) else { return };
        entry.queue = (count, hold);
        drop(state);
        self.announce(id);
    }

    pub fn set_waits(&self, id: &str, count: u32) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id).filter(|entry| entry.waits != count) else {
            return;
        };
        entry.waits = count;
        drop(state);
        self.announce(id);
    }

    /// Sans annonce : celle de l'appelant vaut aussi quand le drapeau ne change pas.
    pub fn set_recap(&self, id: &str, recap: bool) {
        if let Some(entry) = self.lock().entries.get_mut(id) {
            entry.recap = recap;
        }
    }

    /// Sans annonce : celle de l'appelant vaut aussi quand le drapeau ne change pas.
    pub fn set_topic(&self, id: &str, topic: bool) {
        if let Some(entry) = self.lock().entries.get_mut(id) {
            entry.topic = topic;
        }
    }

    pub fn set_topical(&self, id: &str, topical: bool) {
        if let Some(entry) = self.lock().entries.get_mut(id) {
            entry.topical = topical;
        }
    }

    #[must_use]
    pub fn wants_topic(&self, id: &str) -> bool {
        self.lock().entries.get(id).is_some_and(|entry| entry.topical)
    }

    /// Dossiers de dépôt des sessions d'outils ouvertes.
    pub fn drops(&self) -> Vec<(String, PathBuf)> {
        let state = self.lock();
        let open = state.entries.values().filter(|entry| entry.hub.is_some());
        open.filter(|entry| entry.record.kind != SessionKind::Shell)
            .filter_map(|entry| {
                let folder = dropbox::folder(entry.record.drop.as_deref()?)?;
                Some((entry.record.id.clone(), folder))
            })
            .collect()
    }

    pub fn drop_folder(&self, id: &str) -> Option<PathBuf> {
        dropbox::folder(self.lock().entries.get(id)?.record.drop.as_deref()?)
    }

    /// Outil qui attend encore la note sur la commande `merja` : Gemini et Vibe n'ont pas le serveur
    /// MCP.
    pub fn wants_note(&self, id: &str) -> bool {
        self.lock().entries.get(id).is_some_and(|entry| {
            let record = &entry.record;
            !record.noted
                && entry.visitor().is_none()
                && matches!(record.tool(), Some(Tool::Assistant(GEMINI | VIBE)))
        })
    }

    pub fn noted(&self, id: &str) {
        let mut state = self.lock();
        if let Some(entry) = state.entries.get_mut(id) {
            entry.record.noted = true;
            self.save(&state);
        }
    }

    /// Ce que l'outil fait en ce moment, sous-agents compris.
    pub fn set_work(
        &self,
        id: &str,
        working: Option<bool>,
        limited: bool,
        agents: Vec<SessionAgent>,
    ) {
        let mut state = self.lock();
        let changed = |entry: &&mut Entry| {
            entry.working != working || entry.limited != limited || entry.agents != agents
        };
        let Some(entry) = state.entries.get_mut(id).filter(changed) else { return };
        let reached = limited && !entry.limited;
        (entry.working, entry.limited, entry.agents) = (working, limited, agents);
        drop(state);
        if reached {
            self.limit_reached.notify_one();
        }
        self.announce(id);
    }

    /// Vrai si une session, même interrompue, est ouverte dans ce dossier.
    pub fn inside(&self, folder: &Path) -> bool {
        self.lock().entries.values().any(|entry| entry.record.cwd.starts_with(folder))
    }

    /// Celle qui dirige `id` attend, ou n'attend plus, d'apprendre qu'elle a fini.
    pub fn set_owes(&self, id: &str, owes: bool) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id).filter(|entry| entry.record.owes != owes)
        else {
            return;
        };
        entry.record.owes = owes;
        self.save(&state);
    }

    /// Sessions d'une équipe dont on attend la fin. Vrai : leur outil a quitté le terminal.
    pub fn owing(&self) -> Vec<(Session, bool)> {
        let state = self.lock();
        let owing = state.entries.values().filter(|entry| entry.record.owes);
        owing.map(|entry| (describe(entry), entry.record.quit)).collect()
    }

    /// Note l'effort choisi en cours de route, gardé à la réouverture. `pending` : l'outil ne l'aura
    /// qu'au prochain message.
    pub fn set_effort(&self, id: &str, effort: &str, pending: bool) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id) else { return };
        // Vibe n'en accepte pas à la reprise : son propre réglage le porte.
        if entry.record.kind != SessionKind::Assistant {
            entry.record.effort = Some(effort.to_owned());
        }
        entry.record.effort_next = pending.then(|| effort.to_owned());
        entry.traits.traits.effort = Some(effort.to_owned());
        self.save(&state);
        drop(state);
        self.announce(id);
    }

    pub fn effort_next(&self, id: &str) -> Option<String> {
        self.lock().entries.get(id)?.record.effort_next.clone()
    }

    /// Le prochain message est parti avec : sauf si un autre choix est arrivé entre-temps.
    pub fn effort_taken(&self, id: &str, effort: &str) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(id) else { return };
        if entry.record.effort_next.as_deref() == Some(effort) {
            entry.record.effort_next = None;
            self.save(&state);
        }
    }

    pub fn hub(&self, id: &str) -> ApiResult<Arc<Hub>> {
        let state = self.lock();
        let entry = state.entries.get(id).ok_or_else(unknown)?;
        entry.hub.clone().ok_or_else(|| {
            ApiError::conflict("session_interrupted", "the session must be reopened first")
        })
    }

    /// Écran en texte, avec ses `history` dernières lignes passées.
    pub async fn screen(&self, id: &str, colors: bool, history: u32) -> ApiResult<ScreenText> {
        let position = self.hub(id)?.position();
        let failed = || ApiError::internal("the screen could not be read", "tmux");
        let tmux = self.tmux.as_ref().ok_or_else(failed)?;
        screen::read(tmux, id, colors, history, position).await.ok_or_else(failed)
    }

    /// Terminaux dont la conversation est connue, pour leur attribuer une consommation.
    pub fn links(&self) -> Vec<SessionLink> {
        let state = self.lock();
        let link = |entry: &Entry| {
            let (conversation, account) = match entry.visitor() {
                Some((present, account)) => (present.conversation.clone(), account.clone()),
                None => (entry.record.conversation_id.clone(), entry.record.account_id.clone()),
            };
            Some(SessionLink {
                session_id: entry.record.id.clone(),
                conversation_id: conversation?,
                account_id: account?,
            })
        };
        state.entries.values().filter_map(link).collect()
    }

    /// « Claude Code », puis « Claude Code 2 » dans le même projet, copies comprises.
    fn free_name(&self, base: &str, folder: &Path) -> String {
        let state = self.lock();
        let taken = |name: &str| {
            let mut records = state.entries.values().map(|entry| &entry.record);
            records.any(|record| {
                record.project.as_ref().unwrap_or(&record.cwd) == folder && record.name == name
            })
        };
        let numbered = (2..).map(|number| format!("{base} {number}"));
        let mut names = std::iter::once(base.to_owned()).chain(numbered);
        names.find(|name| !taken(name)).unwrap_or_else(|| base.to_owned())
    }

    pub async fn create(
        &self,
        request: &CreateSession,
        account: Option<AccountRef>,
        lead: Option<String>,
    ) -> ApiResult<Session> {
        if request.team && !matches!(request.kind, SessionKind::Claude | SessionKind::Codex) {
            return Err(ApiError::invalid("team_unavailable", "this tool cannot lead a team"));
        }
        let cwd = self.folder(request.cwd.as_deref())?;
        let project = git::in_main_worktree(&cwd);
        let assistant = match (request.kind, request.assistant.as_deref()) {
            (SessionKind::Assistant, id) => Some(catalogued(id)?.id.clone()),
            _ => None,
        };
        let tool = Tool::of(request.kind, assistant.as_deref());
        let wanted = Wanted {
            mode: request.permission_mode,
            model: options::word(request.model.as_deref(), "model")?,
            effort: options::word(request.effort.as_deref(), "effort")?,
        };
        options::check(tool, &wanted)?;
        let known = known_name(request.kind, assistant.as_deref());
        let name = request.name.as_deref().map(clean_name).filter(|name| !name.is_empty());
        let conversation = match request.kind {
            SessionKind::Claude => Some(uuid().map_err(random_failed)?),
            SessionKind::Assistant if self.takes_id(tool).await => {
                Some(uuid().map_err(random_failed)?)
            }
            _ => None,
        };
        let id = format!("{PREFIX}{}", random_hex(4).map_err(random_failed)?);
        let named = name.is_some();
        let name = name.unwrap_or_else(|| self.free_name(known, project.as_ref().unwrap_or(&cwd)));
        let min = least(request.min_cols, request.min_rows);
        let record = Record {
            named,
            assistant,
            project,
            lead,
            team: request.team,
            continues: request.continues.clone(),
            account_id: account.as_ref().map(|account| account.id.clone()),
            config_dir: account.as_ref().map(|account| account.config_dir.clone()),
            conversation_id: conversation,
            cols: request.cols.unwrap_or(DEFAULT_SIZE.0).clamp(2, 1000).max(min.0),
            rows: request.rows.unwrap_or(DEFAULT_SIZE.1).clamp(1, 500).max(min.1),
            permission_mode: wanted.mode,
            model: wanted.model,
            effort: wanted.effort,
            min,
            ..Record::new(id, name, request.kind, cwd)
        };
        let command = self.command(&record, false).await?;
        self.open(record, account.as_ref(), &command).await
    }

    /// Nouvelle session qui reprend une conversation passée, dans son dossier et avec son compte.
    /// L'identifiant doit venir des journaux, jamais tel quel d'un client.
    pub async fn resume(
        &self,
        kind: SessionKind,
        account: AccountRef,
        conversation: String,
        cwd: PathBuf,
    ) -> ApiResult<Session> {
        let project = git::in_main_worktree(&cwd);
        let id = format!("{PREFIX}{}", random_hex(4).map_err(random_failed)?);
        let name = self.free_name(known_name(kind, None), project.as_ref().unwrap_or(&cwd));
        let record = Record {
            project,
            account_id: Some(account.id.clone()),
            config_dir: Some(account.config_dir.clone()),
            conversation_id: Some(conversation),
            reopened_at_ms: now_ms(),
            ..Record::new(id, name, kind, cwd)
        };
        let command = self.command(&record, true).await?;
        self.open(record, Some(&account), &command).await
    }

    /// Session ouverte sur une conversation, et si son outil y est encore.
    pub fn on_conversation(
        &self,
        kind: SessionKind,
        conversation: &str,
    ) -> Option<(Session, bool)> {
        let state = self.lock();
        let on = |entry: &&Entry| {
            entry.record.kind == kind
                && entry.record.conversation_id.as_deref() == Some(conversation)
        };
        let alive = |entry: &Entry| (describe(entry), entry.hub.is_some() && !entry.record.quit);
        // Celle où l'outil tourne passe devant une session interrompue.
        let entries = state.entries.values().filter(on).map(alive);
        entries.max_by_key(|(session, alive)| (*alive, session.created_at_ms))
    }

    /// Terminal ouvert sur la commande de connexion d'un compte.
    pub async fn login(&self, account: &AccountRef) -> ApiResult<Session> {
        let program = self.program(account.tool)?;
        let args: &[&str] = match account.tool {
            ToolId::Claude => &["auth", "login"],
            ToolId::Codex => &["login", "--device-auth"],
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        self.start_program(tools::name(account.tool), Some(account), &program, &args).await
    }

    /// Terminal ouvert sur la connexion à GitHub.
    pub async fn github_login(&self, gh: &Path) -> ApiResult<Session> {
        self.start_program("GitHub", None, gh, &github::login_args()).await
    }

    /// Terminal ouvert sur une commande écrite par Merja, montrée avant d'être lancée.
    pub async fn run(&self, command: &str) -> ApiResult<Session> {
        self.run_shell(&needs::arguments(command)).await
    }

    /// Terminal ouvert sur `/bin/sh`, avec ces arguments.
    pub async fn run_shell(&self, arguments: &[String]) -> ApiResult<Session> {
        let name = known_name(SessionKind::Shell, None);
        self.start_program(name, None, Path::new("/bin/sh"), arguments).await
    }

    async fn start_program(
        &self,
        name: &str,
        account: Option<&AccountRef>,
        program: &Path,
        args: &[String],
    ) -> ApiResult<Session> {
        let id = format!("{PREFIX}{}", random_hex(4).map_err(random_failed)?);
        let home = self.paths.home.clone();
        let record = Record {
            account_id: account.map(|account| account.id.clone()),
            config_dir: account.map(|account| account.config_dir.clone()),
            // Simple terminal : il n'y a pas de conversation à rouvrir.
            ..Record::new(id, name.to_owned(), SessionKind::Shell, home)
        };
        let command = launch::program(&launch::login_shell(), program, args);
        self.open(record, account, &command).await
    }

    /// Compte et conversation d'une session prête à changer de compte : son outil attend.
    pub fn seat(&self, id: &str) -> ApiResult<Seat> {
        let state = self.lock();
        let entry = state.entries.get(id).ok_or_else(unknown)?;
        if entry.hub.is_some() && (entry.waiting.is_some() || entry.working == Some(true)) {
            return Err(ApiError::conflict("session_busy", "the tool is still working"));
        }
        let record = &entry.record;
        Ok(Seat {
            running: entry.hub.is_some(),
            config_dir: record.config_dir.clone(),
            conversation_id: record.conversation_id.clone(),
        })
    }

    /// Ferme l'outil et attend qu'il soit parti : il ne doit plus rien écrire.
    pub async fn leave(&self, id: &str) -> ApiResult<()> {
        let root = self.root(id).await;
        // L'outil est parti, et autre chose tourne dans le shell qu'il a laissé.
        if root
            .is_some_and(|root| process::tool_left(root) == Some(true) && !process::is_alone(root))
        {
            return Err(ApiError::conflict("session_running", "the session is still running"));
        }
        let programs = root.map(process::attached).unwrap_or_default();
        self.pause(id).await?;
        let gone = async {
            while programs.iter().any(|pid| Path::new(&format!("/proc/{pid}")).exists()) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let _ = tokio::time::timeout(LEAVING, gone).await;
        Ok(())
    }

    /// Rouvre une session, avec le compte donné : le sien, ou celui où sa conversation est passée.
    pub async fn reopen(&self, id: &str, account: Option<AccountRef>) -> ApiResult<Session> {
        let (mut record, running) = {
            let state = self.lock();
            let entry = state.entries.get(id).ok_or_else(unknown)?;
            (entry.record.clone(), entry.hub.is_some())
        };
        if !record.cwd.is_dir() {
            return Err(ApiError::conflict(
                "folder_missing",
                "the session folder no longer exists",
            ));
        }
        if running {
            self.leave_shell(id).await?;
        }
        if let Some(account) = &account {
            record.account_id = Some(account.id.clone());
            record.config_dir = Some(account.config_dir.clone());
        }
        if record.drop.is_none() {
            record.drop = random_hex(16).ok();
        }
        record.tracked = Tracked::default();
        record.quit = false;
        // La commande de réouverture le donne déjà.
        record.effort_next = None;
        record.reopened_at_ms = now_ms();
        (record.hooks, record.started) = (record.kind == SessionKind::Claude, false);
        if record.kind == SessionKind::Codex {
            bridge::forget(&self.paths.state(), &record.id);
            // Une conversation sans message n'a pas de journal : une nouvelle la remplace.
            let dir = record.config_dir.as_ref();
            record.conversation_id = record
                .conversation_id
                .filter(|id| dir.is_some_and(|dir| bridge::resumable(dir, id)));
        }
        let command = self.command(&record, true).await?;
        self.open(record, account.as_ref(), &command).await
    }

    /// Ferme le shell resté après un outil terminé, s'il ne fait rien.
    async fn leave_shell(&self, id: &str) -> ApiResult<()> {
        let running = || ApiError::conflict("session_running", "the session is still running");
        let root = self.root(id).await.ok_or_else(running)?;
        if process::tool_left(root) != Some(true) || !process::is_alone(root) {
            return Err(running());
        }
        self.pause(id).await
    }

    fn program(&self, tool: ToolId) -> ApiResult<PathBuf> {
        let found = tools::find(tool, &self.paths.home);
        found.map(|found| found.path).ok_or_else(|| missing(tools::name(tool)))
    }

    /// Cet outil accepte-t-il qu'on choisisse l'identifiant de sa conversation ?
    async fn takes_id(&self, tool: Option<Tool>) -> bool {
        let Some(Tool::Assistant(id @ (GEMINI | VIBE))) = tool else { return false };
        let found = assistants::entry(id).and_then(|entry| entry.find(&self.paths.home));
        match found {
            Some(found) => options::accepts(Path::new(&found.path), "--session-id").await,
            None => false,
        }
    }

    async fn command(&self, record: &Record, reopening: bool) -> ApiResult<Vec<String>> {
        let shell = launch::login_shell();
        let wanted = Wanted {
            mode: record.permission_mode,
            model: record.model.clone(),
            effort: record.effort.clone(),
        };
        let conversation = record.conversation_id.clone();
        match record.kind {
            SessionKind::Shell => Ok(launch::shell(&shell)),
            SessionKind::Claude => {
                let program = self.program(ToolId::Claude)?;
                let mut args = Vec::new();
                args.extend(["--settings".to_owned(), self.claude_settings(record)]);
                args.extend(options::arguments(Tool::Claude, &program, &wanted).await);
                if let Some(id) = conversation {
                    // Une conversation sans message n'a pas de journal, et ne peut pas être reprise.
                    let resumable = reopening
                        && record
                            .config_dir
                            .as_ref()
                            .is_some_and(|dir| transcript(dir, &id).is_some());
                    args.extend([
                        if resumable { "--resume" } else { "--session-id" }.to_owned(),
                        id,
                    ]);
                }
                // En dernier : `--mcp-config` prend tout ce qui le suit jusqu'à l'option suivante.
                let tools = team::server(&self.paths, &record.id).for_claude();
                args.extend(["--mcp-config".to_owned(), tools]);
                Ok(launch::tool(
                    &shell,
                    &self.paths.binary(),
                    &self.paths.tools_bin(),
                    &program,
                    &args,
                ))
            }
            SessionKind::Codex => {
                let program = self.program(ToolId::Codex)?;
                let mut args = Vec::new();
                args.extend(team::server(&self.paths, &record.id).for_codex());
                args.extend(codex_environment(record));
                let own = record.config_dir.clone();
                let own = own.unwrap_or_else(|| default_dir(ToolId::Codex, &self.paths.home));
                args.extend(cuts::of_folder(&self.paths, &record.cwd, "codex").codex(&own));
                args.extend(options::arguments(Tool::Codex, &program, &wanted).await);
                if let Some(id) = conversation.filter(|_| reopening) {
                    args.extend(["resume".to_owned(), id]);
                }
                Ok(self.codex_command(&shell, &record.id, &program, args))
            }
            SessionKind::Assistant => {
                let entry = catalogued(record.assistant.as_deref())?;
                let found = entry.find(&self.paths.home).ok_or_else(|| missing(&entry.name))?;
                let tool = Tool::Assistant(entry.id.as_str());
                let kept = |id: &String| present::kept(tool, id, &record.cwd, &self.paths.home);
                let resumed = reopening && conversation.as_ref().and_then(kept).is_some();
                let wanted = if resumed && tool == Tool::Assistant(VIBE) {
                    // Vibe garde le modèle de la conversation, et n'en accepte un que pour une neuve.
                    Wanted { model: None, effort: None, ..wanted }
                } else {
                    wanted
                };
                let mut args = options::arguments(tool, &found.path, &wanted).await;
                if let Some(id) = conversation {
                    args.push(if resumed { "--resume" } else { "--session-id" }.to_owned());
                    args.push(id);
                }
                Ok(launch::tool(
                    &shell,
                    &self.paths.binary(),
                    &self.paths.tools_bin(),
                    &found.path,
                    &args,
                ))
            }
        }
    }

    /// Codex derrière le relais qui note sa conversation ; seul si l'agent n'est pas installé.
    fn codex_command(
        &self,
        shell: &Path,
        session: &str,
        program: &Path,
        args: Vec<String>,
    ) -> Vec<String> {
        let binary = self.paths.binary();
        if !binary.is_file() {
            return launch::tool(shell, &binary, &self.paths.tools_bin(), program, &args);
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let state = text(&self.paths.state());
        let mut bridged: Vec<String> =
            [bridge::COMMAND, "--state", &state, "--session", session].map(str::to_owned).into();
        bridged.extend(["--".to_owned(), text(program)]);
        bridged.extend(args);
        launch::tool(shell, &binary, &self.paths.tools_bin(), &binary, &bridged)
    }

    /// Ligne d'état et hooks ajoutés pour cette seule session, sans toucher aux réglages de
    /// l'utilisateur : ses propres hooks continuent de s'exécuter.
    fn claude_settings(&self, record: &Record) -> String {
        let binary = self.paths.binary().to_string_lossy().replace('\'', r"'\''");
        let statusline = format!("'{binary}' statusline");
        // Un hook qui échoue avec le code 2 bloque l'outil : un agent d'une autre version ne doit
        // jamais pouvoir le faire.
        let command = format!("'{binary}' hook 2>/dev/null || true");
        let hook = |timeout: u32| {
            serde_json::json!([{ "hooks": [
                { "type": "command", "command": command, "timeout": timeout }
            ] }])
        };
        let quick = ["SessionStart", "UserPromptSubmit", "MessageDisplay", "Stop", "StopFailure"];
        let mut hooks: serde_json::Map<String, serde_json::Value> =
            quick.map(|event| (event.to_owned(), hook(5))).into_iter().collect();
        // Une demande peut attendre toute une nuit.
        hooks.insert(crate::chat::hook::PERMISSION.to_owned(), hook(86_400));
        let mut read = hook(5);
        read[0]["matcher"] = serde_json::json!("Read");
        hooks.insert(crate::chat::hook::READ.to_owned(), read);
        let mut settings = serde_json::json!({
            "statusLine": { "type": "command", "command": statusline },
            "hooks": hooks,
        });
        // S'ajoute aux autorisations de l'utilisateur : lire ce qu'il a joint à cette session, et se
        // servir des outils de Merja.
        let joined = crate::files::folder(&self.paths, &record.id);
        let mut allow = vec![format!("Read(/{}/**)", joined.display())];
        allow.push(team::PERMISSION.to_owned());
        settings["permissions"] = serde_json::json!({ "allow": allow });
        cuts::of_folder(&self.paths, &record.cwd, "claude").claude(&mut settings);
        settings.to_string()
    }

    pub fn folder(&self, requested: Option<&str>) -> ApiResult<PathBuf> {
        let path = requested
            .map_or_else(|| self.paths.home.clone(), |path| expand_home(path, &self.paths.home));
        let path = path.canonicalize().ok().filter(|path| path.is_dir());
        path.ok_or_else(|| ApiError::invalid("folder_not_found", "the folder does not exist"))
    }

    async fn open(
        &self,
        record: Record,
        account: Option<&AccountRef>,
        command: &[String],
    ) -> ApiResult<Session> {
        let tmux = self.server().await?;
        let mut env = vec![(SESSION_VARIABLE.to_owned(), record.id.clone())];
        env.extend(account.and_then(AccountRef::environment));
        if record.kind != SessionKind::Shell {
            if let Err(error) = dropbox::link(&self.paths) {
                tracing::warn!(%error, "the merja command could not be linked");
            }
            let folder = record.drop.as_deref().and_then(dropbox::prepare);
            env.extend(folder.map(|folder| {
                (dropbox::VARIABLE.to_owned(), folder.to_string_lossy().into_owned())
            }));
        }
        if record.assistant.as_deref() == Some(VIBE) {
            let cut = cuts::of_folder(&self.paths, &record.cwd, VIBE);
            env.extend(cut.vibe(&crate::effort::vibe_dir(&self.paths.home)));
        }
        if std::env::var_os("LANG").is_none() && std::env::var_os("LC_ALL").is_none() {
            env.push(("LANG".to_owned(), "C.UTF-8".to_owned()));
        }
        let session = NewSession {
            name: &record.id,
            cwd: &record.cwd,
            cols: record.cols,
            rows: record.rows,
            env: &env,
            command,
        };
        tmux.create(&session)
            .await
            .map_err(|error| ApiError::internal("tmux refused the session", error))?;
        let hub = self.connect(tmux, &record);
        let id = record.id.clone();
        let entry = Entry::new(record, hub);
        let session = describe(&entry);
        let hub = entry.hub.clone();
        let mut state = self.lock();
        state.entries.insert(id.clone(), entry);
        self.save(&state);
        drop(state);
        // Un programme très bref a pu finir avant cet enregistrement : son avis est renvoyé.
        if let Some(ended) = hub.and_then(|hub| hub.ended()) {
            let _ = self.notices.send((id.clone(), Notice::Ended(ended)));
        }
        self.announce(&id);
        Ok(session)
    }

    /// Serveur tmux prêt à l'emploi, démarré au besoin.
    async fn server(&self) -> ApiResult<&Tmux> {
        let tmux = self.tmux.as_ref().ok_or_else(|| {
            ApiError::conflict("tmux_missing", "tmux 3.2 or newer is required on this server")
        })?;
        let _guard = self.starting.lock().await;
        let mut identity = tmux.identity().await;
        let mut problem = "no answer".to_owned();
        if identity.is_none() {
            let failed = |error: std::io::Error| ApiError::internal("tmux did not start", error);
            tmux.write_config().map_err(failed)?;
            let mut leaving = None;
            for attempt in 0..50 {
                // Un serveur qui finit de s'arrêter peut recevoir la demande, puis disparaître avec
                // elle : elle est répétée chaque seconde.
                if attempt % 10 == 0 {
                    let stuck = tmux.stuck().await;
                    if let Some(pid) = stuck.filter(|_| stuck == leaving) {
                        tracing::warn!(pid, "tmux never finished stopping, it is killed");
                        crate::service::kill(pid);
                    }
                    leaving = stuck;
                    if let Err(error) = self.service.start_tmux(tmux).await {
                        problem = error;
                    }
                }
                identity = tmux.identity().await;
                if identity.is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        if identity.is_none() {
            return Err(ApiError::internal("tmux did not start", problem));
        }
        self.lock().server = identity;
        Ok(tmux)
    }

    /// Sans nom, la session retrouve le sien et le titre annoncé par son outil.
    pub fn rename(&self, id: &str, name: Option<&str>) -> ApiResult<Session> {
        let name = name.map(clean_name);
        if name.as_ref().is_some_and(String::is_empty) {
            return Err(ApiError::invalid("invalid_name", "name is empty"));
        }
        let named = name.is_some();
        let name = match name {
            Some(name) => name,
            None => {
                let (known, folder) = {
                    let state = self.lock();
                    let record = &state.entries.get(id).ok_or_else(unknown)?.record;
                    if !record.named {
                        return Ok(describe(&state.entries[id]));
                    }
                    let folder = record.project.as_ref().unwrap_or(&record.cwd).clone();
                    (known_name(record.kind, record.assistant.as_deref()), folder)
                };
                self.free_name(known, &folder)
            }
        };
        let mut state = self.lock();
        let entry = state.entries.get_mut(id).ok_or_else(unknown)?;
        entry.record.name = name;
        entry.record.named = named;
        let session = describe(entry);
        self.save(&state);
        drop(state);
        self.announce(id);
        Ok(session)
    }

    /// Taille sous laquelle aucun client ne descend.
    pub async fn set_size(&self, id: &str, size: SetSize) -> ApiResult<Session> {
        let min = least(size.min_cols, size.min_rows);
        let hub = {
            let mut state = self.lock();
            let entry = state.entries.get_mut(id).ok_or_else(unknown)?;
            entry.record.min = min;
            let hub = entry.hub.clone();
            self.save(&state);
            hub
        };
        if let Some(hub) = hub {
            hub.set_min(min).await;
        }
        self.announce(id);
        self.get(id)
    }

    pub async fn close(&self, id: &str) -> ApiResult<()> {
        let running = self.lock().entries.get(id).ok_or_else(unknown)?.hub.is_some();
        if let Some(tmux) = self.tmux.as_ref().filter(|_| running)
            && let Err(error) = tmux.kill(id).await
            && !tmux.lacks(id).await
        {
            return Err(ApiError::internal("the session could not be closed", error));
        }
        let folder = self.drop_folder(id);
        let mut state = self.lock();
        state.entries.remove(id);
        self.save(&state);
        drop(state);
        forget_link(&self.paths.state(), id);
        if let Some(folder) = folder {
            dropbox::remove(&folder);
        }
        bridge::forget(&self.paths.state(), id);
        images::forget(&self.paths, id);
        self.announce(id);
        Ok(())
    }

    /// Sessions dont l'outil tourne encore.
    pub fn using(&self, target: Target) -> Vec<String> {
        let state = self.lock();
        let using = state.entries.values().filter(|entry| {
            let record = &entry.record;
            entry.hub.is_some()
                && target.runs(record.kind, record.assistant.as_deref())
                && !entry.root.and_then(process::tool_left).unwrap_or(record.quit)
        });
        using.map(|entry| entry.record.id.clone()).collect()
    }

    /// Arrête le terminal d'une session, qui reste dans la liste et peut être rouverte.
    pub async fn pause(&self, id: &str) -> ApiResult<()> {
        let tmux = self.tmux.as_ref().ok_or_else(unknown)?;
        // Retiré avant : la fin de ce terminal ne doit pas effacer la session.
        let hub = self.lock().entries.get_mut(id).ok_or_else(unknown)?.hub.take();
        if let Err(error) = tmux.kill(id).await
            && !tmux.lacks(id).await
        {
            if let Some(entry) = self.lock().entries.get_mut(id) {
                entry.hub = hub;
            }
            return Err(ApiError::internal("the session could not be closed", error));
        }
        self.announce(id);
        Ok(())
    }

    /// Terminal ouvert sur la connexion d'un serveur MCP. La CLI affiche une adresse, puis attend
    /// celle où le navigateur a été renvoyé : aucun port du serveur n'a besoin d'être ouvert.
    pub async fn mcp_login(&self, account: &AccountRef, name: &str) -> ApiResult<Session> {
        let program = self.program(account.tool)?;
        let args = ["mcp", "login", "--no-browser", "--", name].map(str::to_owned);
        self.start_program(tools::name(account.tool), Some(account), &program, &args).await
    }

    /// Terminaux en marche, pour vérifier qu'une mise à jour n'en a perdu aucun.
    pub fn running(&self) -> Vec<String> {
        let state = self.lock();
        let running = state.entries.iter().filter(|(_, entry)| entry.hub.is_some());
        running.map(|(id, _)| id.clone()).collect()
    }

    pub fn tmux(&self) -> Option<&Tmux> {
        self.tmux.as_ref()
    }
}

/// Compte déclaré dont ce processus utilise le dossier.
/// Le bac à sable de Codex ne transmet pas l'environnement du volet : ces réglages le font.
fn codex_environment(record: &Record) -> Vec<String> {
    let folder = record.drop.as_deref().and_then(dropbox::folder);
    let folder = folder.map(|folder| folder.to_string_lossy().into_owned());
    let set = [(SESSION_VARIABLE, Some(record.id.clone())), (dropbox::VARIABLE, folder)];
    let set = set.into_iter().filter_map(|(name, value)| Some((name, toml::Value::String(value?))));
    set.flat_map(|(name, value)| {
        ["-c".to_owned(), format!("shell_environment_policy.set.{name}={value}")]
    })
    .collect()
}

fn account_of(present: &Present, accounts: &[AccountRef]) -> Option<String> {
    let tool = match present.tool {
        Tool::Claude => ToolId::Claude,
        Tool::Codex => ToolId::Codex,
        Tool::Assistant(_) => return None,
    };
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let dir = real(present.config_dir.as_ref()?);
    let mut same = accounts.iter().filter(|one| one.tool == tool && real(&one.config_dir) == dir);
    same.next().map(|account| account.id.clone())
}

fn least(cols: Option<u16>, rows: Option<u16>) -> (u16, u16) {
    (cols.unwrap_or(0).min(1000), rows.unwrap_or(0).min(500))
}

fn interrupted(record: Record) -> (String, Entry) {
    (record.id.clone(), Entry::new(record, None))
}

fn unknown() -> ApiError {
    ApiError::not_found("session_not_found", "unknown session")
}

fn random_failed(error: std::io::Error) -> ApiError {
    ApiError::internal("no random numbers available", error)
}

fn missing(name: &str) -> ApiError {
    ApiError::conflict("tool_not_installed", format!("{name} is not installed"))
}

fn catalogued(id: Option<&str>) -> ApiResult<&'static assistants::Entry> {
    id.and_then(assistants::entry)
        .ok_or_else(|| ApiError::not_found("unknown_assistant", "this tool is not in the catalog"))
}

fn known_name(kind: SessionKind, assistant: Option<&str>) -> &'static str {
    match kind {
        // Un outil retiré du catalogue garde son terminal.
        SessionKind::Assistant => {
            assistant.and_then(assistants::entry).map_or("Terminal", |entry| entry.name.as_str())
        }
        SessionKind::Shell => "Terminal",
        SessionKind::Claude => tools::name(ToolId::Claude),
        SessionKind::Codex => tools::name(ToolId::Codex),
    }
}

/// Un titre n'aide que s'il décrit la tâche. Au départ, tmux y met le nom de la machine, l'outil y
/// met le sien ou celui du dossier, un shell y répète où il est.
fn task(entry: &Entry, title: String) -> Option<String> {
    let record = &entry.record;
    let visitor = entry.visitor().map(|(present, _)| present);
    let tool = visitor.map(|one| one.tool).or_else(|| record.tool());
    let folder = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let host = crate::system::hostname();
    let mut known =
        vec![known_name(record.kind, record.assistant.as_deref()).to_owned(), folder(&record.cwd)];
    known.push(host.clone());
    known.extend(visitor.map(|one| folder(&one.cwd)));
    known.extend(tool.map(|tool| tool.name().to_owned()));
    known.extend(tool.map(|tool| tool.id().to_owned()));
    if known.iter().any(|name| title.eq_ignore_ascii_case(name)) {
        return None;
    }
    // Gemini y met son état, déjà donné ailleurs.
    let states = ["Ready (", "Working", "Action Required", "Gemini CLI ("];
    if tool == Some(Tool::Assistant(GEMINI)) && states.iter().any(|one| title.starts_with(one)) {
        return None;
    }
    if tool.is_none() || record.quit && visitor.is_none() {
        let place = title.split_once(':').map_or(title.as_str(), |(before, _)| before);
        let prompt = place.split_once('@').is_some_and(|(_, machine)| machine == host);
        let shells = ["bash", "zsh", "fish", "sh", "dash", "ksh"];
        let first = title.split(' ').next().unwrap_or_default();
        // `clean_title` a retiré la barre ou le tilde de tête : il reste un chemin.
        if prompt || shells.contains(&first) || (first == title && title.contains('/')) {
            return None;
        }
    }
    Some(title)
}

/// Où chercher le journal d'une conversation. À résoudre hors du verrou : des dossiers sont parcourus.
struct Source {
    tool: Tool,
    path: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    conversation: String,
    cwd: PathBuf,
    known: traits::Known,
}

impl Source {
    fn find(&self, home: &Path) -> Option<PathBuf> {
        let (dir, id) = (self.config_dir.as_deref(), &self.conversation);
        self.path.clone().or_else(|| match self.tool {
            Tool::Claude => transcript(dir?, id),
            // Son chemin ne change pas tant que la conversation est la même.
            Tool::Codex => self.known.of(id).or_else(|| bridge::journal(dir?, id)),
            Tool::Assistant(_) => present::kept(self.tool, id, &self.cwd, home),
        })
    }
}

impl Entry {
    /// Journal de la conversation affichée, et l'outil qui l'écrit.
    fn source(&self) -> Option<Source> {
        let known = self.traits.clone();
        if let Some((present, _)) = self.visitor() {
            return Some(Source {
                tool: present.tool,
                path: present.journal.clone(),
                config_dir: present.config_dir.clone(),
                conversation: present.conversation.clone()?,
                cwd: present.cwd.clone(),
                known,
            });
        }
        let present = self.present.as_ref().map(|(present, _)| present);
        let conversation = self.record.conversation_id.clone()?;
        let own = present.filter(|one| one.conversation.as_ref() == Some(&conversation));
        Some(Source {
            tool: self.record.tool()?,
            path: own.and_then(|one| one.journal.clone()),
            config_dir: self.record.config_dir.clone(),
            conversation,
            cwd: self.record.cwd.clone(),
            known,
        })
    }

    fn agent(&self) -> Option<LiveAgent> {
        self.hub.as_ref()?;
        if let Some((present, account)) = self.visitor() {
            return Some(LiveAgent {
                tool: present.tool.id().to_owned(),
                name: present.tool.name().to_owned(),
                account_id: account.clone(),
                config_dir: text_of(present.config_dir.as_deref()),
                conversation_id: present.conversation.clone(),
                chat: present.chat,
            });
        }
        let record = &self.record;
        let tool = record.tool().filter(|_| !record.quit)?;
        let own = self.present.as_ref().map(|(present, _)| present);
        let own = own.filter(|present| present.tool == tool);
        let dir = record.config_dir.as_deref().or_else(|| own?.config_dir.as_deref());
        Some(LiveAgent {
            tool: tool.id().to_owned(),
            name: tool.name().to_owned(),
            account_id: record.account_id.clone(),
            config_dir: text_of(dir),
            conversation_id: record.conversation_id.clone(),
            chat: if !tool.has_journal() {
                ChatAccess::Unsupported
            } else if record.conversation_id.is_some() || matches!(tool, Tool::Claude | Tool::Codex)
            {
                // Les siens répondent avant leur premier message, par leurs hooks ou leur service.
                ChatAccess::Available
            } else {
                own.map_or(ChatAccess::Pending, |present| present.chat)
            },
        })
    }
}

fn text_of(path: Option<&Path>) -> Option<String> {
    path.map(|path| path.to_string_lossy().into_owned())
}

fn describe(entry: &Entry) -> Session {
    let Entry {
        record, hub, waiting, working, limited, agents, queue, waits, recap, topic, ..
    } = entry;
    let hub = hub.as_ref();
    let visitor = entry.visitor();
    // Sans outil au premier plan, plus rien ne travaille.
    let alive =
        hub.is_some() && (visitor.is_some() || record.kind != SessionKind::Shell && !record.quit);
    let (cols, rows) = hub.map_or((record.cols, record.rows), |hub| hub.size());
    let waiting = waiting.filter(|_| alive);
    let traits = &entry.traits.traits;
    let own = visitor.is_none();
    Session {
        id: record.id.clone(),
        name: record.name.clone(),
        kind: record.kind,
        assistant: record.assistant.clone(),
        state: if hub.is_some() { SessionState::Running } else { SessionState::Interrupted },
        cwd: record.cwd.to_string_lossy().into_owned(),
        project_path: record.project.as_ref().map(|path| path.to_string_lossy().into_owned()),
        lead: record.lead.clone(),
        team: record.team,
        waits: if alive { *waits } else { 0 },
        recap: *recap,
        topic: *topic,
        continues: record.continues.clone(),
        account_id: match visitor {
            Some((_, account)) => account.clone(),
            None => record.account_id.clone(),
        },
        conversation_id: match visitor {
            Some((present, _)) => present.conversation.clone(),
            None => record.conversation_id.clone(),
        },
        agent: entry.agent(),
        tool_left: hub.is_some() && record.quit,
        permission_mode: traits.mode.or(record.permission_mode.filter(|_| own)).filter(|_| alive),
        model: traits.model.clone().or(record.model.clone().filter(|_| own)).filter(|_| alive),
        effort: record
            .effort_next
            .clone()
            .filter(|_| own)
            .or_else(|| traits.effort.clone())
            .or_else(|| record.effort.clone().filter(|_| own))
            .filter(|_| alive),
        foreground: hub.and_then(|hub| hub.foreground()),
        title: hub.filter(|_| !record.named).and_then(|hub| task(entry, hub.title()?)),
        waiting: waiting.is_some(),
        waiting_kind: waiting.map(|asked| asked.kind),
        waiting_since_ms: waiting.map(|asked| asked.since_ms),
        working: working.filter(|_| alive),
        limited: *limited,
        agents: if alive { agents.clone() } else { Vec::new() },
        queued: queue.0,
        queue_hold: queue.1,
        cols,
        rows,
        viewers: hub.map_or(0, |hub| hub.viewers()),
        created_at_ms: record.created_at_ms,
        last_activity_ms: hub.and_then(|hub| hub.last_activity_ms()),
    }
}
