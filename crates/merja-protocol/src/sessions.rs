use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::chat::ToolState;
use crate::queue::QueueHold;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    Shell,
    Claude,
    Codex,
    /// Outil du catalogue, nommé par `assistant`.
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Running,
    /// Le VPS ou tmux a redémarré : les processus sont perdus, la session peut être rouverte.
    Interrupted,
}

/// Ce qu'un outil peut faire sans demander. Chaque outil a ses mots, l'agent les traduit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    /// Il demande avant d'agir.
    Default,
    /// Il modifie les fichiers sans demander, et demande pour le reste.
    AcceptEdits,
    /// Il juge lui-même ce qui peut se passer de demande.
    Auto,
    /// Il prépare un plan sans rien modifier.
    Plan,
    /// Il ne demande jamais rien.
    Bypass,
}

/// Ce que l'outil attend de l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitingKind {
    Question,
    /// Autorisation d'agir, plan à approuver compris.
    Permission,
    /// Confirmation de démarrage : dossier à approuver, avertissement à accepter. L'outil n'a pas
    /// encore commencé.
    Startup,
}

/// Peut-on lire la conversation de cet agent ?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChatAccess {
    /// `GET /v1/sessions/{id}/chat` la donne.
    Available,
    /// Elle n'est pas encore connue : l'outil démarre, ou rien n'a été écrit.
    Pending,
    /// Plusieurs conversations peuvent être celle de ce terminal : l'agent ne devine pas.
    Ambiguous,
    /// Cet outil ne laisse pas de journal que Merja sache lire.
    Unsupported,
}

/// Agent IA qui tient le terminal en ce moment, quelle que soit la façon dont il a été lancé : par
/// Merja, par un autre programme ou à la main dans un shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LiveAgent {
    /// `claude`, `codex`, ou l'identifiant de l'outil dans le catalogue (`vibe`, `gemini`…).
    pub tool: String,
    /// Nom à afficher.
    pub name: String,
    /// Compte déclaré dans Merja. Absent s'il ne l'est pas, ou si l'outil n'en a pas.
    pub account_id: Option<String>,
    /// Dossier du compte, même s'il n'est pas déclaré dans Merja.
    pub config_dir: Option<String>,
    pub conversation_id: Option<String>,
    pub chat: ChatAccess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub kind: SessionKind,
    /// Outil du catalogue, pour le genre `assistant`.
    #[serde(default)]
    pub assistant: Option<String>,
    pub state: SessionState,
    pub cwd: String,
    /// Même dossier dans le dépôt principal, quand la session travaille dans une copie du projet.
    #[serde(default)]
    pub project_path: Option<String>,
    /// Session qui dirige celle-ci, quand elle fait partie d'une équipe.
    #[serde(default)]
    pub lead: Option<String>,
    /// Peut lancer d'autres agents, chacun dans sa copie du projet.
    #[serde(default)]
    pub team: bool,
    pub account_id: Option<String>,
    /// Identifiant de la conversation, quand il est connu avec certitude.
    pub conversation_id: Option<String>,
    /// Agent au premier plan, y compris dans une session `shell`. Absent quand il n'y en a pas, ou
    /// plus. `kind` dit comment la session a été ouverte, et ne change pas.
    #[serde(default)]
    pub agent: Option<LiveAgent>,
    /// L'outil de cette session a rendu la main : il ne reste que le shell. Toujours faux pour une
    /// session `shell`.
    #[serde(default)]
    pub tool_left: bool,
    /// Mode en cours d'après l'outil, sinon celui demandé à l'ouverture. Absent si rien ne le dit.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    /// Modèle de la dernière réponse d'après l'outil, sinon celui demandé à l'ouverture.
    #[serde(default)]
    pub model: Option<String>,
    /// Effort de raisonnement, lu de la même façon.
    #[serde(default)]
    pub effort: Option<String>,
    /// Programme au premier plan, d'après tmux.
    pub foreground: Option<String>,
    /// Tâche en cours, annoncée dans le titre du terminal. Absent si l'utilisateur a choisi le nom
    /// de la session, ou si le titre ne dit rien d'utile (nom de la machine, dossier).
    pub title: Option<String>,
    /// Une question ou une autorisation attend l'utilisateur.
    #[serde(default)]
    pub waiting: bool,
    /// Ce qui est attendu. Absent si rien ne l'est, ou si l'outil ne le dit pas.
    #[serde(default)]
    pub waiting_kind: Option<WaitingKind>,
    /// Depuis quand.
    #[serde(default)]
    pub waiting_since_ms: Option<i64>,
    /// L'outil travaille ou non, d'après lui-même. Absent quand il ne le dit pas : terminal, outil du
    /// catalogue, session que l'agent vient de retrouver.
    #[serde(default)]
    pub working: Option<bool>,
    /// Le compte a refusé la dernière demande : sa limite d'utilisation est atteinte.
    #[serde(default)]
    pub limited: bool,
    /// Sous-agents au travail, et ceux qui viennent de finir. Du plus ancien au plus récent.
    #[serde(default)]
    pub agents: Vec<SessionAgent>,
    /// Demandes à la suite, celle qui part comprise.
    #[serde(default)]
    pub queued: u32,
    /// Ce qui retient la suivante.
    #[serde(default)]
    pub queue_hold: Option<QueueHold>,
    /// Attentes en cours : la session n'a pas fini.
    #[serde(default)]
    pub waits: u32,
    /// Une reprise s'écrit ou attend d'être relue. Capacité `sessions.recap`.
    #[serde(default)]
    pub recap: bool,
    /// Un changement de sujet attend une décision. Capacité `sessions.topic`.
    #[serde(default)]
    pub topic: bool,
    /// Session dont celle-ci continue le travail.
    #[serde(default)]
    pub continues: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// Clients reliés en ce moment au terminal.
    pub viewers: u32,
    pub created_at_ms: i64,
    pub last_activity_ms: Option<i64>,
}

/// Sous-agent, tel qu'on le montre sous sa session. Le détail est dans le fil de la conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SessionAgent {
    pub id: String,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub state: ToolState,
    pub started_at_ms: Option<i64>,
    pub ended_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateSession {
    pub kind: SessionKind,
    /// Outil à ouvrir, pour le genre `assistant`.
    #[serde(default)]
    pub assistant: Option<String>,
    /// Nom affiché. Par défaut, celui de l'outil, numéroté s'il est déjà pris dans ce dossier.
    pub name: Option<String>,
    /// Dossier de départ. Par défaut, le home.
    pub cwd: Option<String>,
    /// Travailler dans une copie de ce dossier plutôt que dans le dossier lui-même. Demande la
    /// capacité `projects.copies` : un agent plus ancien ouvrirait la session dans le dossier.
    #[serde(default)]
    pub copy: Option<NewCopy>,
    /// Diriger une équipe. Claude et Codex seulement, avec la capacité `team`.
    #[serde(default)]
    pub team: bool,
    /// Compte à utiliser pour Claude ou Codex. Par défaut, celui de la CLI.
    pub account_id: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    /// Première demande, envoyée dès que l'outil est prêt. Refusée pour un terminal. Capacité
    /// `sessions.prompt` : un agent plus ancien l'ignorerait.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Mode de permission, gardé à la réouverture. Absent : celui que l'outil prend de lui-même.
    /// Capacité `sessions.permission_mode`.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    /// Modèle, dans les mots de l'outil. Capacité `sessions.model`, comme `effort`.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Taille en dessous de laquelle aucun client ne peut réduire le terminal. Capacité
    /// `sessions.size`.
    #[serde(default)]
    pub min_cols: Option<u16>,
    #[serde(default)]
    pub min_rows: Option<u16>,
    /// Session que celle-ci continue : sa reprise est alors oubliée. Capacité `sessions.recap`.
    #[serde(default)]
    pub continues: Option<String>,
}

impl CreateSession {
    /// Demande la plus simple pour ce genre : tout le reste est laissé à l'agent.
    #[must_use]
    pub fn new(kind: SessionKind) -> Self {
        Self {
            kind,
            assistant: None,
            name: None,
            cwd: None,
            copy: None,
            team: false,
            account_id: None,
            cols: None,
            rows: None,
            prompt: None,
            permission_mode: None,
            model: None,
            effort: None,
            min_cols: None,
            min_rows: None,
            continues: None,
        }
    }
}

/// Copie de travail : un worktree Git, sur sa propre branche. Sans `fresh` ni `base`, elle part du
/// dernier commit du dossier.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct NewCopy {
    /// Écrit librement, l'agent en fait un nom de branche. Une branche de ce nom est reprise si elle
    /// existe. Par défaut, `merja-1`, `merja-2` et ainsi de suite.
    #[serde(default)]
    pub name: Option<String>,
    /// Branche neuve, partie de `base` ou de la branche principale du dépôt distant, relue juste
    /// avant. Ce qui porte déjà ce nom est refusé au lieu d'être repris. Capacité
    /// `projects.copies.base`.
    #[serde(default)]
    pub fresh: bool,
    /// Branche de départ, locale ou `origin/…`. Implique `fresh`.
    #[serde(default)]
    pub base: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RenameSession {
    /// `null` rend à la session son nom et son titre automatiques (capacité `sessions.title`).
    // Un champ oublié reste une erreur : il ne doit pas effacer un nom.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schema(required = true)]
    pub name: Option<String>,
}

/// `PUT /v1/sessions/{id}/size` : taille en dessous de laquelle aucun client ne peut réduire le
/// terminal. Absente : aucune limite. Sans client, un terminal réduit par un petit écran retrouve de
/// lui-même la taille qu'il avait avant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SetSize {
    #[serde(default)]
    pub min_cols: Option<u16>,
    #[serde(default)]
    pub min_rows: Option<u16>,
}

/// Écran d'un terminal : `GET /v1/sessions/{id}/screen`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ScreenText {
    /// Lignes séparées par `\n`, sans les espaces de fin. Avec `colors=true`, elles contiennent les
    /// séquences de couleur et de style ANSI, et aucune autre.
    pub text: String,
    /// Lignes d'historique placées avant l'écran, au plus celles demandées par `history`.
    pub history: u32,
    pub cols: u16,
    pub rows: u16,
    /// Compté depuis zéro, à partir de la première ligne de l'écran, historique exclu.
    pub cursor_x: u16,
    pub cursor_y: u16,
    pub cursor_visible: bool,
    /// Application plein écran.
    pub alternate: bool,
    /// Avance à chaque sortie du terminal : le même nombre veut dire que rien n'a bougé.
    pub position: u64,
}

/// Saisie dans un terminal : `POST /v1/sessions/{id}/input`. Tout part dans l'ordre, sans qu'une
/// autre saisie de l'agent puisse s'y glisser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TerminalInput {
    pub steps: Vec<InputStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputStep {
    /// Texte tapé tel quel. Sur plusieurs lignes, il arrive en collage encadré si le programme sait
    /// le recevoir : il n'est donc pas validé ligne à ligne.
    Text { text: String },
    /// `Enter`, `Escape`, `Tab`, `Shift-Tab`, `Up`, `Down`, `Left`, `Right`, `Backspace`, `Delete`,
    /// `Home`, `End`, `PageUp`, `PageDown`, `Space`, ou `Ctrl-` suivi d'une lettre.
    Key { key: String },
}

/// Continuer une conversation avec un autre compte du même outil : `POST /v1/sessions/{id}/account`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SwitchAccount {
    pub account_id: String,
}

/// Approbation des dossiers ouverts depuis Merja : `GET` et `PUT /v1/folders/trust`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TrustFolders {
    /// Répondre oui à la place de l'utilisateur quand un outil demande s'il peut travailler dans un
    /// dossier. Les fichiers d'un dossier approuvé peuvent lancer du code.
    pub enabled: bool,
}
