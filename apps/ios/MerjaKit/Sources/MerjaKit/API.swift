// Écrit par apps/ios/scripts/types.mjs d'après api/openapi.json. Ne pas modifier à la main.

/// Compte : une CLI et son dossier de configuration.
public struct Account: Codable, Hashable, Sendable, Identifiable {
  public var configDir: String
  /// Vrai pour le compte utilisé quand on lance la CLI sans réglage.
  public var `default`: Bool
  public var id: String
  /// Identité renvoyée par la CLI, quand elle la donne.
  public var identity: String?
  public var label: String
  public var login: LoginState
  /// Fin de la connexion annoncée par la CLI. Codex n'en annonce pas.
  public var loginExpiresAtMs: Int?
  /// Abonnement renvoyé par la CLI, quand elle le donne.
  public var plan: String?
  public var tool: ToolId

  public init(configDir: String, `default`: Bool, id: String, identity: String? = nil, label: String, login: LoginState, loginExpiresAtMs: Int? = nil, plan: String? = nil, tool: ToolId) {
    self.configDir = configDir
    self.default = `default`
    self.id = id
    self.identity = identity
    self.label = label
    self.login = login
    self.loginExpiresAtMs = loginExpiresAtMs
    self.plan = plan
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case configDir = "config_dir"
    case `default`
    case id
    case identity
    case label
    case login
    case loginExpiresAtMs = "login_expires_at_ms"
    case plan
    case tool
  }
}

public struct AccountUsage: Codable, Hashable, Sendable {
  public var accountId: String
  public var daily: [DailyUsage]
  public var plan: String?
  public var rateLimits: RateLimits?
  /// Durées des fenêtres déjà vues et arrivées à échéance depuis. Le compte y repart de zéro, sauf s'il
  /// a servi ailleurs entre-temps.
  public var renewedMinutes: [Int]
  public var tokens: TokenUsage?
  public var tool: ToolId

  public init(accountId: String, daily: [DailyUsage], plan: String? = nil, rateLimits: RateLimits? = nil, renewedMinutes: [Int] = [], tokens: TokenUsage? = nil, tool: ToolId) {
    self.accountId = accountId
    self.daily = daily
    self.plan = plan
    self.rateLimits = rateLimits
    self.renewedMinutes = renewedMinutes
    self.tokens = tokens
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case daily
    case plan
    case rateLimits = "rate_limits"
    case renewedMinutes = "renewed_minutes"
    case tokens
    case tool
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decode(String.self, forKey: .accountId)
    daily = try box.decode([DailyUsage].self, forKey: .daily)
    plan = try box.decodeIfPresent(String.self, forKey: .plan)
    rateLimits = try box.decodeIfPresent(RateLimits.self, forKey: .rateLimits)
    renewedMinutes = try box.decodeIfPresent([Int].self, forKey: .renewedMinutes) ?? []
    tokens = try box.decodeIfPresent(TokenUsage.self, forKey: .tokens)
    tool = try box.decode(ToolId.self, forKey: .tool)
  }
}

public struct Accounts: Codable, Hashable, Sendable {
  public var accounts: [Account]
  /// Dossiers de configuration repérés mais pas encore ajoutés.
  public var detected: [DetectedAccount]

  public init(accounts: [Account], detected: [DetectedAccount]) {
    self.accounts = accounts
    self.detected = detected
  }
}

public struct AddAccount: Codable, Hashable, Sendable {
  /// Dossier existant à adopter. Absent : un nouveau dossier est créé dans le home.
  public var configDir: String?
  public var label: String
  public var tool: ToolId

  public init(configDir: String? = nil, label: String, tool: ToolId) {
    self.configDir = configDir
    self.label = label
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case configDir = "config_dir"
    case label
    case tool
  }
}

public struct AddToQueue: Codable, Hashable, Sendable {
  public var files: [String]
  public var images: [String]
  /// Voir `QueuedMessage::resume`.
  public var resume: Bool
  /// Peut être vide si une image ou un fichier est joint.
  public var text: String

  public init(files: [String] = [], images: [String] = [], resume: Bool = false, text: String) {
    self.files = files
    self.images = images
    self.resume = resume
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case files
    case images
    case resume
    case text
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    files = try box.decodeIfPresent([String].self, forKey: .files) ?? []
    images = try box.decodeIfPresent([String].self, forKey: .images) ?? []
    resume = try box.decodeIfPresent(Bool.self, forKey: .resume) ?? false
    text = try box.decode(String.self, forKey: .text)
  }
}

public struct AddWait: Codable, Hashable, Sendable {
  public var event: WaitEvent
  /// 60 par défaut, 720 au plus.
  public var minutes: Int?
  /// 100 caractères au plus, rappelés dans l'avis.
  public var note: String?
  public var target: String

  public init(event: WaitEvent, minutes: Int? = nil, note: String? = nil, target: String) {
    self.event = event
    self.minutes = minutes
    self.note = note
    self.target = target
  }
}

public struct Advice: Codable, Hashable, Sendable {
  public var findings: [Finding]

  public init(findings: [Finding]) {
    self.findings = findings
  }
}

public enum AdviceReason: String, Codable, Hashable, Sendable, CaseIterable {
  case smallChange = "small_change"
  case draft
  case question
  case feature
  case bug
  case edgeCases = "edge_cases"
  case refactor
  case tests
  case design
  case security
  case performance
  case large
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct AgentBuild: Codable, Hashable, Sendable {
  /// Empreinte courte du binaire.
  public var buildId: String
  public var version: String

  public init(buildId: String, version: String) {
    self.buildId = buildId
    self.version = version
  }

  enum CodingKeys: String, CodingKey {
    case buildId = "build_id"
    case version
  }
}

/// Version de l'agent publiée pour tous. Capacité `agent.release`.
public struct AgentRelease: Codable, Hashable, Sendable {
  public var checkedAtMs: Int?
  /// Elle est plus récente que celle qui tourne ici. `null` : inconnu.
  public var updateAvailable: Bool?
  /// `null` : la version publiée n'a pas pu être lue.
  public var version: String?

  public init(checkedAtMs: Int? = nil, updateAvailable: Bool? = nil, version: String? = nil) {
    self.checkedAtMs = checkedAtMs
    self.updateAvailable = updateAvailable
    self.version = version
  }

  enum CodingKeys: String, CodingKey {
    case checkedAtMs = "checked_at_ms"
    case updateAvailable = "update_available"
    case version
  }
}

/// Versions de l'agent sur ce serveur.
public struct AgentVersions: Codable, Hashable, Sendable {
  public var current: AgentBuild
  /// Mise en service de la version actuelle. `null` si elle n'a pas été notée.
  public var installedAtMs: Int?
  public var previous: AgentBuild?

  public init(current: AgentBuild, installedAtMs: Int? = nil, previous: AgentBuild? = nil) {
    self.current = current
    self.installedAtMs = installedAtMs
    self.previous = previous
  }

  enum CodingKeys: String, CodingKey {
    case current
    case installedAtMs = "installed_at_ms"
    case previous
  }
}

public struct ApprovalChoice: Codable, Hashable, Sendable, Identifiable {
  public var effect: ChoiceEffect
  /// À renvoyer tel quel.
  public var id: String
  /// Ce qui sera retenu, pour `allow_session` et `allow_always` : dossier, commande.
  public var scope: String?

  public init(effect: ChoiceEffect, id: String, scope: String? = nil) {
    self.effect = effect
    self.id = id
    self.scope = scope
  }
}

public struct AskRecap: Codable, Hashable, Sendable {
  public var source: RecapSource?

  public init(source: RecapSource? = nil) {
    self.source = source
  }
}

/// Outil IA d'un autre éditeur que ceux de [`crate::tools`], ouvert tel quel dans un terminal : ni
/// chat, ni comptes, ni consommation.
public struct Assistant: Codable, Hashable, Sendable, Identifiable {
  public var homepage: String
  public var id: String
  public var installCommand: String
  public var installed: Bool
  public var name: String
  /// Fait pour les modèles de plusieurs éditeurs, pas seulement du sien.
  public var open: Bool
  public var path: String?
  /// `null` si Merja ne sait pas mettre à jour la copie trouvée.
  public var updateCommand: String?
  public var vendor: String
  public var version: String?
  /// Son poids au départ d'une session se lit. Capacité `projects.weight`.
  public var weighs: Bool

  public init(homepage: String, id: String, installCommand: String, installed: Bool, name: String, open: Bool, path: String? = nil, updateCommand: String? = nil, vendor: String, version: String? = nil, weighs: Bool = false) {
    self.homepage = homepage
    self.id = id
    self.installCommand = installCommand
    self.installed = installed
    self.name = name
    self.open = open
    self.path = path
    self.updateCommand = updateCommand
    self.vendor = vendor
    self.version = version
    self.weighs = weighs
  }

  enum CodingKeys: String, CodingKey {
    case homepage
    case id
    case installCommand = "install_command"
    case installed
    case name
    case open
    case path
    case updateCommand = "update_command"
    case vendor
    case version
    case weighs
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    homepage = try box.decode(String.self, forKey: .homepage)
    id = try box.decode(String.self, forKey: .id)
    installCommand = try box.decode(String.self, forKey: .installCommand)
    installed = try box.decode(Bool.self, forKey: .installed)
    name = try box.decode(String.self, forKey: .name)
    open = try box.decode(Bool.self, forKey: .open)
    path = try box.decodeIfPresent(String.self, forKey: .path)
    updateCommand = try box.decodeIfPresent(String.self, forKey: .updateCommand)
    vendor = try box.decode(String.self, forKey: .vendor)
    version = try box.decodeIfPresent(String.self, forKey: .version)
    weighs = try box.decodeIfPresent(Bool.self, forKey: .weighs) ?? false
  }
}

/// Mise à jour des outils sans intervention, quand aucune session ne s'en sert.
public struct AutoUpdate: Codable, Hashable, Sendable {
  public var enabled: Bool

  public init(enabled: Bool) {
    self.enabled = enabled
  }
}

/// Dépôt GitHub public qui contient des skills.
public struct Bank: Codable, Hashable, Sendable {
  /// `propriétaire/dépôt`.
  public var source: String
  /// À quoi elle sert, en une phrase simple.
  public var summary: String
  public var title: String

  public init(source: String, summary: String, title: String) {
    self.source = source
    self.summary = summary
    self.title = title
  }
}

public struct BankContent: Codable, Hashable, Sendable {
  public var commit: String
  public var committedAtMs: Int?
  public var skills: [BankSkill]
  public var source: String
  /// Vrai si la liste a été coupée.
  public var truncated: Bool

  public init(commit: String, committedAtMs: Int? = nil, skills: [BankSkill], source: String, truncated: Bool) {
    self.commit = commit
    self.committedAtMs = committedAtMs
    self.skills = skills
    self.source = source
    self.truncated = truncated
  }

  enum CodingKeys: String, CodingKey {
    case commit
    case committedAtMs = "committed_at_ms"
    case skills
    case source
    case truncated
  }
}

/// Skill trouvée dans une banque.
public struct BankSkill: Codable, Hashable, Sendable {
  public var description: String?
  public var name: String
  public var path: String
  public var tree: String

  public init(description: String? = nil, name: String, path: String, tree: String) {
    self.description = description
    self.name = name
    self.path = path
    self.tree = tree
  }
}

public struct Branch: Codable, Hashable, Sendable {
  public var ahead: Int?
  public var behind: Int?
  public var current: Bool
  public var lastCommit: GitCommit?
  public var name: String
  public var remote: Bool
  public var upstream: String?

  public init(ahead: Int? = nil, behind: Int? = nil, current: Bool, lastCommit: GitCommit? = nil, name: String, remote: Bool, upstream: String? = nil) {
    self.ahead = ahead
    self.behind = behind
    self.current = current
    self.lastCommit = lastCommit
    self.name = name
    self.remote = remote
    self.upstream = upstream
  }

  enum CodingKeys: String, CodingKey {
    case ahead
    case behind
    case current
    case lastCommit = "last_commit"
    case name
    case remote
    case upstream
  }
}

/// Ce que devient la conversation déjà lue par le modèle quand l'effort change.
public enum CacheEffect: String, Codable, Hashable, Sendable, CaseIterable {
  case kept
  case lost
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Capacity: Codable, Hashable, Sendable {
  public var availableBytes: Int
  public var totalBytes: Int

  public init(availableBytes: Int, totalBytes: Int) {
    self.availableBytes = availableBytes
    self.totalBytes = totalBytes
  }

  enum CodingKeys: String, CodingKey {
    case availableBytes = "available_bytes"
    case totalBytes = "total_bytes"
  }
}

public enum ChangeKind: String, Codable, Hashable, Sendable, CaseIterable {
  case added
  case modified
  case deleted
  case renamed
  case untracked
  case conflicted
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct ChangedFile: Codable, Hashable, Sendable {
  public var change: ChangeKind
  public var path: String
  public var staged: Bool

  public init(change: ChangeKind, path: String, staged: Bool) {
    self.change = change
    self.path = path
    self.staged = staged
  }
}

/// Travail pas encore enregistré, tel qu'il le serait : `GET /v1/projects/{id}/changes`.
public struct Changes: Codable, Hashable, Sendable {
  /// `null` si HEAD est détaché.
  public var branch: String?
  public var files: [UnsavedFile]
  /// Commit d'où partent ces modifications. `null` dans un dépôt sans commit.
  public var head: String?
  /// Vrai si la liste des fichiers a été raccourcie.
  public var truncated: Bool
  /// Une fusion ou un déplacement de commits est à finir d'abord, dans le terminal.
  public var unfinished: Bool

  public init(branch: String? = nil, files: [UnsavedFile], head: String? = nil, truncated: Bool, unfinished: Bool) {
    self.branch = branch
    self.files = files
    self.head = head
    self.truncated = truncated
    self.unfinished = unfinished
  }
}

public struct Chat: Codable, Hashable, Sendable {
  /// Sous-agents de la conversation. Toujours complet.
  public var agents: [ChatAgent]
  /// L'outil travaille.
  public var busy: Bool
  public var epoch: String
  /// Vrai si la réponse remplace tout ce que l'app connaissait.
  public var full: Bool
  /// Vrai si des éléments plus anciens existent : `?before=<order>` les donne.
  public var hasEarlier: Bool
  public var items: [ChatItem]
  /// Éléments disparus depuis `since` (texte provisoire, conversation effacée).
  public var removed: [String]
  /// Ce qui attend une réponse, du plus ancien au plus récent. Toujours complet.
  public var requests: [ChatRequest]
  public var revision: Int
  public var state: ChatState

  public init(agents: [ChatAgent], busy: Bool, epoch: String, full: Bool, hasEarlier: Bool, items: [ChatItem], removed: [String], requests: [ChatRequest], revision: Int, state: ChatState) {
    self.agents = agents
    self.busy = busy
    self.epoch = epoch
    self.full = full
    self.hasEarlier = hasEarlier
    self.items = items
    self.removed = removed
    self.requests = requests
    self.revision = revision
    self.state = state
  }

  enum CodingKeys: String, CodingKey {
    case agents
    case busy
    case epoch
    case full
    case hasEarlier = "has_earlier"
    case items
    case removed
    case requests
    case revision
    case state
  }
}

/// Peut-on lire la conversation de cet agent ?
public enum ChatAccess: String, Codable, Hashable, Sendable, CaseIterable {
  case available
  case pending
  case ambiguous
  case unsupported
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct ChatAgent: Codable, Hashable, Sendable, Identifiable {
  /// Dernière action, en quelques mots.
  public var activity: String?
  public var endedAtMs: Int?
  public var id: String
  /// Type de sous-agent, tel que l'outil le nomme.
  public var kind: String?
  public var model: String?
  public var startedAtMs: Int?
  public var state: ToolState
  public var title: String?
  public var tokens: TokenUsage?

  public init(activity: String? = nil, endedAtMs: Int? = nil, id: String, kind: String? = nil, model: String? = nil, startedAtMs: Int? = nil, state: ToolState, title: String? = nil, tokens: TokenUsage? = nil) {
    self.activity = activity
    self.endedAtMs = endedAtMs
    self.id = id
    self.kind = kind
    self.model = model
    self.startedAtMs = startedAtMs
    self.state = state
    self.title = title
    self.tokens = tokens
  }

  enum CodingKeys: String, CodingKey {
    case activity
    case endedAtMs = "ended_at_ms"
    case id
    case kind
    case model
    case startedAtMs = "started_at_ms"
    case state
    case title
    case tokens
  }
}

public struct ChatCommand: Codable, Hashable, Sendable {
  public var argumentHint: String?
  public var description: String?
  /// Sans la barre oblique.
  public var name: String
  /// La commande ouvre un menu dans le terminal, que le chat ne peut pas montrer.
  public var terminal: Bool

  public init(argumentHint: String? = nil, description: String? = nil, name: String, terminal: Bool) {
    self.argumentHint = argumentHint
    self.description = description
    self.name = name
    self.terminal = terminal
  }

  enum CodingKeys: String, CodingKey {
    case argumentHint = "argument_hint"
    case description
    case name
    case terminal
  }
}

public enum ChatContent: Codable, Hashable, Sendable {
  /// Message de l'utilisateur, écrit ici ou dans le terminal.
  case user(User)
  /// Réponse, en Markdown. `streaming` : le texte arrive encore.
  case assistant(AssistantBody)
  /// Raisonnement que l'outil a accepté de montrer.
  case reasoning(Reasoning)
  case tool(ChatTool)
  case notice(Notice)
  /// Forme d'un agent plus récent.
  case unknown

  public struct User: Codable, Hashable, Sendable {
    public var images: Int
    public var text: String

    public init(images: Int, text: String) {
      self.images = images
      self.text = text
    }
  }

  public struct AssistantBody: Codable, Hashable, Sendable {
    public var streaming: Bool
    public var text: String

    public init(streaming: Bool, text: String) {
      self.streaming = streaming
      self.text = text
    }
  }

  public struct Reasoning: Codable, Hashable, Sendable {
    public var text: String

    public init(text: String) {
      self.text = text
    }
  }

  public struct Notice: Codable, Hashable, Sendable {
    public var kind: NoticeKind
    public var text: String?

    public init(kind: NoticeKind, text: String? = nil) {
      self.kind = kind
      self.text = text
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "user": self = .user(try User(from: decoder))
    case "assistant": self = .assistant(try AssistantBody(from: decoder))
    case "reasoning": self = .reasoning(try Reasoning(from: decoder))
    case "tool": self = .tool(try ChatTool(from: decoder))
    case "notice": self = .notice(try Notice(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .user(let value):
      try box.encode("user", forKey: .type)
      try value.encode(to: encoder)
    case .assistant(let value):
      try box.encode("assistant", forKey: .type)
      try value.encode(to: encoder)
    case .reasoning(let value):
      try box.encode("reasoning", forKey: .type)
      try value.encode(to: encoder)
    case .tool(let value):
      try box.encode("tool", forKey: .type)
      try value.encode(to: encoder)
    case .notice(let value):
      try box.encode("notice", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public struct ChatItem: Codable, Hashable, Sendable, Identifiable {
  public var atMs: Int?
  public var content: ChatContent
  public var id: String
  /// Position dans le fil, croissante.
  public var order: Int

  public init(atMs: Int? = nil, content: ChatContent, id: String, order: Int) {
    self.atMs = atMs
    self.content = content
    self.id = id
    self.order = order
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case content
    case id
    case order
  }
}

public struct ChatQuestion: Codable, Hashable, Sendable, Identifiable {
  /// Une réponse libre est acceptée.
  public var freeText: Bool
  public var header: String?
  public var id: String
  /// Plusieurs réponses possibles.
  public var multiple: Bool
  public var options: [QuestionOption]
  public var question: String
  /// La réponse ne doit pas s'afficher en clair.
  public var secret: Bool

  public init(freeText: Bool, header: String? = nil, id: String, multiple: Bool, options: [QuestionOption], question: String, secret: Bool) {
    self.freeText = freeText
    self.header = header
    self.id = id
    self.multiple = multiple
    self.options = options
    self.question = question
    self.secret = secret
  }

  enum CodingKeys: String, CodingKey {
    case freeText = "free_text"
    case header
    case id
    case multiple
    case options
    case question
    case secret
  }
}

/// Réponse à une demande : `POST /v1/sessions/{id}/chat/requests/{request}`.
///
/// Erreur `request_closed` (409) si elle a déjà reçu une réponse, ici ou dans le terminal.
public enum ChatReply: Codable, Hashable, Sendable {
  /// Choix d'une autorisation ou d'un plan. `message` accompagne un refus.
  case choice(Choice)
  /// Réponses par identifiant de question.
  case answers(Answers)
  /// Écarte les questions sans y répondre.
  case dismiss
  /// Forme d'un agent plus récent.
  case unknown

  public struct Choice: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var message: String?

    public init(id: String, message: String? = nil) {
      self.id = id
      self.message = message
    }
  }

  public struct Answers: Codable, Hashable, Sendable {
    public var answers: [String: [String]]

    public init(answers: [String: [String]]) {
      self.answers = answers
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "choice": self = .choice(try Choice(from: decoder))
    case "answers": self = .answers(try Answers(from: decoder))
    case "dismiss": self = .dismiss
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .choice(let value):
      try box.encode("choice", forKey: .type)
      try value.encode(to: encoder)
    case .answers(let value):
      try box.encode("answers", forKey: .type)
      try value.encode(to: encoder)
    case .dismiss: try box.encode("dismiss", forKey: .type)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public struct ChatRequest: Codable, Hashable, Sendable, Identifiable {
  /// Sous-agent qui demande, si ce n'est pas la conversation principale.
  public var agentId: String?
  public var atMs: Int
  public var content: RequestContent
  public var id: String
  /// Se règle seulement dans le terminal : à montrer avec un moyen d'y aller, sans bouton de
  /// réponse.
  public var terminal: Bool

  public init(agentId: String? = nil, atMs: Int, content: RequestContent, id: String, terminal: Bool = false) {
    self.agentId = agentId
    self.atMs = atMs
    self.content = content
    self.id = id
    self.terminal = terminal
  }

  enum CodingKeys: String, CodingKey {
    case agentId = "agent_id"
    case atMs = "at_ms"
    case content
    case id
    case terminal
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    agentId = try box.decodeIfPresent(String.self, forKey: .agentId)
    atMs = try box.decode(Int.self, forKey: .atMs)
    content = try box.decode(RequestContent.self, forKey: .content)
    id = try box.decode(String.self, forKey: .id)
    terminal = try box.decodeIfPresent(Bool.self, forKey: .terminal) ?? false
  }
}

public enum ChatState: String, Codable, Hashable, Sendable, CaseIterable {
  case ready
  case starting
  case readOnly = "read_only"
  case toolTooOld = "tool_too_old"
  case closed
  case interrupted
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct ChatTask: Codable, Hashable, Sendable {
  public var label: String
  public var state: TaskState

  public init(label: String, state: TaskState) {
    self.label = label
    self.state = state
  }
}

public struct ChatTool: Codable, Hashable, Sendable {
  public var action: ToolAction
  /// Sous-agent lancé par cet appel.
  public var agentId: String?
  /// Questions posées, avec les réponses données.
  public var answers: [GivenAnswer]
  /// Commande : dossier d'où elle est partie, si l'outil le dit.
  public var cwd: String?
  public var durationMs: Int?
  /// Commande : son code de sortie. `None` : l'outil ne le dit pas (arrière-plan, interruption), ou
  /// la commande est coupée dans `subject`. Un état `done` ne vaut pas un code 0.
  public var exitCode: Int?
  public var files: [FileChange]
  /// Nom donné par l'outil : `Bash`, `mcp__serveur__action`…
  public var name: String
  /// Résultat en texte, coupé.
  public var output: String?
  public var outputTruncated: Bool
  public var state: ToolState
  /// Ce sur quoi il porte : commande, fichier (relatif au dossier de la session), recherche, adresse.
  public var subject: String?
  public var tasks: [ChatTask]
  /// Phrase écrite par le modèle pour décrire l'appel, si elle existe.
  public var title: String?

  public init(action: ToolAction, agentId: String? = nil, answers: [GivenAnswer], cwd: String? = nil, durationMs: Int? = nil, exitCode: Int? = nil, files: [FileChange], name: String, output: String? = nil, outputTruncated: Bool, state: ToolState, subject: String? = nil, tasks: [ChatTask], title: String? = nil) {
    self.action = action
    self.agentId = agentId
    self.answers = answers
    self.cwd = cwd
    self.durationMs = durationMs
    self.exitCode = exitCode
    self.files = files
    self.name = name
    self.output = output
    self.outputTruncated = outputTruncated
    self.state = state
    self.subject = subject
    self.tasks = tasks
    self.title = title
  }

  enum CodingKeys: String, CodingKey {
    case action
    case agentId = "agent_id"
    case answers
    case cwd
    case durationMs = "duration_ms"
    case exitCode = "exit_code"
    case files
    case name
    case output
    case outputTruncated = "output_truncated"
    case state
    case subject
    case tasks
    case title
  }
}

public enum CheckState: String, Codable, Hashable, Sendable, CaseIterable {
  case passed
  case failed
  case running
  case skipped
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum ChoiceEffect: String, Codable, Hashable, Sendable, CaseIterable {
  case allowOnce = "allow_once"
  case allowSession = "allow_session"
  case allowAlways = "allow_always"
  case acceptEdits = "accept_edits"
  case deny
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum ChosenFrom: String, Codable, Hashable, Sendable, CaseIterable {
  case saved
  case advice
  case model
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct ClaimPairing: Codable, Hashable, Sendable {
  public var code: String
  public var deviceName: String

  public init(code: String, deviceName: String) {
    self.code = code
    self.deviceName = deviceName
  }

  enum CodingKeys: String, CodingKey {
    case code
    case deviceName = "device_name"
  }
}

public enum ClientMessage: Codable, Hashable, Sendable {
  case resize(Resize)
  /// Couleurs du client, transmises aux programmes qui les demandent. Format `#rrggbb`.
  case theme(Theme)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Resize: Codable, Hashable, Sendable {
    public var cols: Int
    public var rows: Int

    public init(cols: Int, rows: Int) {
      self.cols = cols
      self.rows = rows
    }
  }

  public struct Theme: Codable, Hashable, Sendable {
    public var background: String
    public var foreground: String

    public init(background: String, foreground: String) {
      self.background = background
      self.foreground = foreground
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "resize": self = .resize(try Resize(from: decoder))
    case "theme": self = .theme(try Theme(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .resize(let value):
      try box.encode("resize", forKey: .type)
      try value.encode(to: encoder)
    case .theme(let value):
      try box.encode("theme", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

/// `POST /v1/projects/{id}/commit`.
public struct CommitChanges: Codable, Hashable, Sendable {
  /// Fichiers à enregistrer, en entier. Les autres restent comme ils sont.
  public var files: [ReadFile]
  /// `head` de la relecture.
  public var head: String?
  public var message: String

  public init(files: [ReadFile], head: String? = nil, message: String) {
    self.files = files
    self.head = head
    self.message = message
  }
}

/// Fichier de configuration illisible : signalé plutôt qu'ignoré.
public struct ConfigProblem: Codable, Hashable, Sendable {
  public var message: String
  public var path: String

  public init(message: String, path: String) {
    self.message = message
    self.path = path
  }
}

/// Création d'un projet : dossier vide, ou clone si `clone_url` est fourni.
public struct CreateProject: Codable, Hashable, Sendable {
  public var cloneUrl: String?
  /// Nom du dossier. Déduit de l'adresse pour un clone.
  public var name: String?
  /// Dossier racine qui recevra le projet. Doit être l'une des racines réglées.
  public var root: String

  public init(cloneUrl: String? = nil, name: String? = nil, root: String) {
    self.cloneUrl = cloneUrl
    self.name = name
    self.root = root
  }

  enum CodingKeys: String, CodingKey {
    case cloneUrl = "clone_url"
    case name
    case root
  }
}

public struct CreateSession: Codable, Hashable, Sendable {
  /// Compte à utiliser pour Claude ou Codex. Par défaut, celui de la CLI.
  public var accountId: String?
  /// Outil à ouvrir, pour le genre `assistant`.
  public var assistant: String?
  public var cols: Int?
  /// Session que celle-ci continue : sa reprise est alors oubliée. Capacité `sessions.recap`.
  public var continues: String?
  public var copy: NewCopy?
  /// Dossier de départ. Par défaut, le home.
  public var cwd: String?
  public var effort: String?
  public var kind: SessionKind
  /// Taille en dessous de laquelle aucun client ne peut réduire le terminal. Capacité
  /// `sessions.size`.
  public var minCols: Int?
  public var minRows: Int?
  /// Modèle, dans les mots de l'outil. Capacité `sessions.model`, comme `effort`.
  public var model: String?
  /// Nom affiché. Par défaut, celui de l'outil, numéroté s'il est déjà pris dans ce dossier.
  public var name: String?
  public var permissionMode: PermissionMode?
  /// Première demande, envoyée dès que l'outil est prêt. Refusée pour un terminal. Capacité
  /// `sessions.prompt` : un agent plus ancien l'ignorerait.
  public var prompt: String?
  public var rows: Int?
  /// Diriger une équipe. Claude et Codex seulement, avec la capacité `team`.
  public var team: Bool

  public init(accountId: String? = nil, assistant: String? = nil, cols: Int? = nil, continues: String? = nil, copy: NewCopy? = nil, cwd: String? = nil, effort: String? = nil, kind: SessionKind, minCols: Int? = nil, minRows: Int? = nil, model: String? = nil, name: String? = nil, permissionMode: PermissionMode? = nil, prompt: String? = nil, rows: Int? = nil, team: Bool = false) {
    self.accountId = accountId
    self.assistant = assistant
    self.cols = cols
    self.continues = continues
    self.copy = copy
    self.cwd = cwd
    self.effort = effort
    self.kind = kind
    self.minCols = minCols
    self.minRows = minRows
    self.model = model
    self.name = name
    self.permissionMode = permissionMode
    self.prompt = prompt
    self.rows = rows
    self.team = team
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case assistant
    case cols
    case continues
    case copy
    case cwd
    case effort
    case kind
    case minCols = "min_cols"
    case minRows = "min_rows"
    case model
    case name
    case permissionMode = "permission_mode"
    case prompt
    case rows
    case team
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decodeIfPresent(String.self, forKey: .accountId)
    assistant = try box.decodeIfPresent(String.self, forKey: .assistant)
    cols = try box.decodeIfPresent(Int.self, forKey: .cols)
    continues = try box.decodeIfPresent(String.self, forKey: .continues)
    copy = try box.decodeIfPresent(NewCopy.self, forKey: .copy)
    cwd = try box.decodeIfPresent(String.self, forKey: .cwd)
    effort = try box.decodeIfPresent(String.self, forKey: .effort)
    kind = try box.decode(SessionKind.self, forKey: .kind)
    minCols = try box.decodeIfPresent(Int.self, forKey: .minCols)
    minRows = try box.decodeIfPresent(Int.self, forKey: .minRows)
    model = try box.decodeIfPresent(String.self, forKey: .model)
    name = try box.decodeIfPresent(String.self, forKey: .name)
    permissionMode = try box.decodeIfPresent(PermissionMode.self, forKey: .permissionMode)
    prompt = try box.decodeIfPresent(String.self, forKey: .prompt)
    rows = try box.decodeIfPresent(Int.self, forKey: .rows)
    team = try box.decodeIfPresent(Bool.self, forKey: .team) ?? false
  }
}

/// Résultat d'une création : le projet, ou l'opération de clonage à suivre.
public struct CreatedProject: Codable, Hashable, Sendable {
  public var job: Job?
  public var path: String
  /// Identifiant du projet, valable dès la fin de l'opération.
  public var projectId: String

  public init(job: Job? = nil, path: String, projectId: String) {
    self.job = job
    self.path = path
    self.projectId = projectId
  }

  enum CodingKeys: String, CodingKey {
    case job
    case path
    case projectId = "project_id"
  }
}

/// Jetons d'une journée, au fuseau du VPS.
public struct DailyUsage: Codable, Hashable, Sendable {
  /// `AAAA-MM-JJ`.
  public var date: String
  public var habits: Habits?
  public var tokens: TokenUsage

  public init(date: String, habits: Habits? = nil, tokens: TokenUsage) {
    self.date = date
    self.habits = habits
    self.tokens = tokens
  }
}

/// `GET /v1/digest?day=2026-12-26&timezone=Europe/Paris`.
public struct DayDigest: Codable, Hashable, Sendable {
  /// Consommation de la journée, par compte.
  public var accounts: [DigestAccount]
  public var day: String
  /// Conversations hors d'un projet connu.
  public var elsewhere: [DigestConversation]
  /// Le projet touché en dernier d'abord.
  public var projects: [DigestProject]
  public var routines: [DigestRoutine]

  public init(accounts: [DigestAccount], day: String, elsewhere: [DigestConversation], projects: [DigestProject], routines: [DigestRoutine]) {
    self.accounts = accounts
    self.day = day
    self.elsewhere = elsewhere
    self.projects = projects
    self.routines = routines
  }
}

public struct DecideTopic: Codable, Hashable, Sendable {
  public var action: TopicAction

  public init(action: TopicAction) {
    self.action = action
  }
}

public struct DetectedAccount: Codable, Hashable, Sendable {
  public var configDir: String
  public var label: String
  public var tool: ToolId

  public init(configDir: String, label: String, tool: ToolId) {
    self.configDir = configDir
    self.label = label
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case configDir = "config_dir"
    case label
    case tool
  }
}

/// Appareil autorisé à parler à l'agent.
public struct Device: Codable, Hashable, Sendable, Identifiable {
  public var createdAtMs: Int
  /// Vrai pour l'appareil qui fait la requête.
  public var current: Bool
  public var id: String
  public var lastSeenMs: Int?
  public var name: String

  public init(createdAtMs: Int, current: Bool, id: String, lastSeenMs: Int? = nil, name: String) {
    self.createdAtMs = createdAtMs
    self.current = current
    self.id = id
    self.lastSeenMs = lastSeenMs
    self.name = name
  }

  enum CodingKeys: String, CodingKey {
    case createdAtMs = "created_at_ms"
    case current
    case id
    case lastSeenMs = "last_seen_ms"
    case name
  }
}

public struct DeviceCredentials: Codable, Hashable, Sendable {
  public var deviceId: String
  /// Remis une seule fois : l'agent n'en conserve que l'empreinte.
  public var token: String

  public init(deviceId: String, token: String) {
    self.deviceId = deviceId
    self.token = token
  }

  enum CodingKeys: String, CodingKey {
    case deviceId = "device_id"
    case token
  }
}

public struct DigestAccount: Codable, Hashable, Sendable {
  public var accountId: String
  public var usage: TokenUsage

  public init(accountId: String, usage: TokenUsage) {
    self.accountId = accountId
    self.usage = usage
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case usage
  }
}

/// Une conversation où quelque chose s'est passé dans la journée.
public struct DigestConversation: Codable, Hashable, Sendable {
  public var accountId: String?
  /// Début de la dernière réponse.
  public var answered: String?
  /// Début de la dernière demande.
  public var asked: String?
  public var conversationId: String
  public var kind: SessionKind
  public var lastAtMs: Int?
  public var name: String?
  /// Demandes de l'utilisateur ce jour-là.
  public var requests: Int
  public var sessionId: String?
  public var state: DigestState

  public init(accountId: String? = nil, answered: String? = nil, asked: String? = nil, conversationId: String, kind: SessionKind, lastAtMs: Int? = nil, name: String? = nil, requests: Int, sessionId: String? = nil, state: DigestState) {
    self.accountId = accountId
    self.answered = answered
    self.asked = asked
    self.conversationId = conversationId
    self.kind = kind
    self.lastAtMs = lastAtMs
    self.name = name
    self.requests = requests
    self.sessionId = sessionId
    self.state = state
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case answered
    case asked
    case conversationId = "conversation_id"
    case kind
    case lastAtMs = "last_at_ms"
    case name
    case requests
    case sessionId = "session_id"
    case state
  }
}

public struct DigestProject: Codable, Hashable, Sendable {
  /// Commits de la journée, toutes branches locales et copies confondues.
  public var commits: [GitCommit]
  public var commitsTotal: Int
  public var conversations: [DigestConversation]
  public var name: String
  public var path: String

  public init(commits: [GitCommit], commitsTotal: Int, conversations: [DigestConversation], name: String, path: String) {
    self.commits = commits
    self.commitsTotal = commitsTotal
    self.conversations = conversations
    self.name = name
    self.path = path
  }

  enum CodingKeys: String, CodingKey {
    case commits
    case commitsTotal = "commits_total"
    case conversations
    case name
    case path
  }
}

public struct DigestRoutine: Codable, Hashable, Sendable {
  public var name: String
  public var routineId: String
  public var run: RoutineRun

  public init(name: String, routineId: String, run: RoutineRun) {
    self.name = name
    self.routineId = routineId
    self.run = run
  }

  enum CodingKeys: String, CodingKey {
    case name
    case routineId = "routine_id"
    case run
  }
}

public enum DigestState: String, Codable, Hashable, Sendable, CaseIterable {
  case working
  case waiting
  case limited
  case done
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct EffortAdvice: Codable, Hashable, Sendable {
  public var level: String
  public var reason: AdviceReason

  public init(level: String, reason: AdviceReason) {
    self.level = level
    self.reason = reason
  }
}

public struct EffortChoice: Codable, Hashable, Sendable {
  public var from: ChosenFrom
  public var level: String?

  public init(from: ChosenFrom, level: String? = nil) {
    self.from = from
    self.level = level
  }
}

public struct EffortLevel: Codable, Hashable, Sendable, Identifiable {
  /// Nom donné par l'outil, à lui renvoyer.
  public var id: String
  public var step: EffortStep?

  public init(id: String, step: EffortStep? = nil) {
    self.id = id
    self.step = step
  }
}

public enum EffortScope: String, Codable, Hashable, Sendable, CaseIterable {
  case session
  case `default`
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Place d'un niveau, du plus léger au plus poussé, commune à tous les outils.
public enum EffortStep: String, Codable, Hashable, Sendable, CaseIterable {
  case off
  case light
  case medium
  case strong
  case stronger
  case max
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Corps de toute réponse d'erreur.
public struct ErrorBody: Codable, Hashable, Sendable {
  public var error: ErrorDetail

  public init(error: ErrorDetail) {
    self.error = error
  }
}

public struct ErrorDetail: Codable, Hashable, Sendable {
  /// Code stable, destiné au programme (`session_not_found`).
  public var code: String
  /// Explication technique en anglais. Le texte montré à l'utilisateur est écrit dans l'app.
  public var message: String

  public init(code: String, message: String) {
    self.code = code
    self.message = message
  }
}

public struct FileChange: Codable, Hashable, Sendable {
  public var added: Int
  /// Morceaux au format unifié (`@@ … @@`, puis ` `, `+`, `-`), sans en-tête de fichier.
  public var patch: String
  /// Relatif au dossier de la session quand le fichier s'y trouve.
  public var path: String
  public var removed: Int
  public var truncated: Bool

  public init(added: Int, patch: String, path: String, removed: Int, truncated: Bool) {
    self.added = added
    self.patch = patch
    self.path = path
    self.removed = removed
    self.truncated = truncated
  }
}

/// Texte d'un PDF joint. Capacité `files.pdf_text`.
public enum FileText: String, Codable, Hashable, Sendable, CaseIterable {
  case extracted
  case missing
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Réglage de Claude Code à revoir. Aucune valeur de fichier n'est transmise.
public struct Finding: Codable, Hashable, Sendable, Identifiable {
  public var accountId: String?
  /// L'agent sait retirer ce réglage. Sinon, le fichier se modifie à la main.
  public var fixable: Bool
  /// À passer à `/v1/advice/{id}/fix`.
  public var id: String
  public var kind: FindingKind
  /// Ligne du réglage, ou nombre de lignes du fichier de consignes.
  public var lines: Int?
  public var path: String
  public var projectPath: String?
  /// Nom du réglage en cause.
  public var setting: String?

  public init(accountId: String? = nil, fixable: Bool, id: String, kind: FindingKind, lines: Int? = nil, path: String, projectPath: String? = nil, setting: String? = nil) {
    self.accountId = accountId
    self.fixable = fixable
    self.id = id
    self.kind = kind
    self.lines = lines
    self.path = path
    self.projectPath = projectPath
    self.setting = setting
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case fixable
    case id
    case kind
    case lines
    case path
    case projectPath = "project_path"
    case setting
  }
}

public enum FindingKind: String, Codable, Hashable, Sendable, CaseIterable {
  case cacheOff = "cache_off"
  case cacheShort = "cache_short"
  case toolsUpfront = "tools_upfront"
  case compactionOff = "compaction_off"
  case longInstructions = "long_instructions"
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Contexte réel de la première réponse de la dernière session, lu dans son journal.
public struct FirstReply: Codable, Hashable, Sendable {
  public var atMs: Int
  public var tokens: Int

  public init(atMs: Int, tokens: Int) {
    self.atMs = atMs
    self.tokens = tokens
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case tokens
  }
}

/// Une conversation qui contient les mots cherchés.
public struct FoundConversation: Codable, Hashable, Sendable {
  public var accountId: String?
  public var conversationId: String
  public var folder: String?
  /// Les premières phrases trouvées, les plus récentes d'abord.
  public var hits: [SearchHit]
  public var hitsTotal: Int
  /// Claude ou Codex.
  public var kind: SessionKind
  public var lastAtMs: Int?
  /// Nom de la session, à défaut le début de la première demande.
  public var name: String?
  public var projectPath: String?
  /// Session ouverte sur cette conversation. Sinon, `POST /v1/conversations/open` la rouvre.
  public var sessionId: String?

  public init(accountId: String? = nil, conversationId: String, folder: String? = nil, hits: [SearchHit], hitsTotal: Int, kind: SessionKind, lastAtMs: Int? = nil, name: String? = nil, projectPath: String? = nil, sessionId: String? = nil) {
    self.accountId = accountId
    self.conversationId = conversationId
    self.folder = folder
    self.hits = hits
    self.hitsTotal = hitsTotal
    self.kind = kind
    self.lastAtMs = lastAtMs
    self.name = name
    self.projectPath = projectPath
    self.sessionId = sessionId
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case conversationId = "conversation_id"
    case folder
    case hits
    case hitsTotal = "hits_total"
    case kind
    case lastAtMs = "last_at_ms"
    case name
    case projectPath = "project_path"
    case sessionId = "session_id"
  }
}

public struct GitCommit: Codable, Hashable, Sendable {
  public var author: String
  public var committedAtMs: Int
  public var hash: String
  public var shortHash: String
  public var subject: String

  public init(author: String, committedAtMs: Int, hash: String, shortHash: String, subject: String) {
    self.author = author
    self.committedAtMs = committedAtMs
    self.hash = hash
    self.shortHash = shortHash
    self.subject = subject
  }

  enum CodingKeys: String, CodingKey {
    case author
    case committedAtMs = "committed_at_ms"
    case hash
    case shortHash = "short_hash"
    case subject
  }
}

public struct GitSummary: Codable, Hashable, Sendable {
  public var ahead: Int?
  public var behind: Int?
  /// `null` si HEAD est détaché.
  public var branch: String?
  public var conflicted: Int
  /// Commit courant, abrégé. `null` dans un dépôt sans commit.
  public var head: String?
  public var lastCommit: GitCommit?
  public var modified: Int
  public var staged: Int
  public var untracked: Int
  public var upstream: String?

  public init(ahead: Int? = nil, behind: Int? = nil, branch: String? = nil, conflicted: Int, head: String? = nil, lastCommit: GitCommit? = nil, modified: Int, staged: Int, untracked: Int, upstream: String? = nil) {
    self.ahead = ahead
    self.behind = behind
    self.branch = branch
    self.conflicted = conflicted
    self.head = head
    self.lastCommit = lastCommit
    self.modified = modified
    self.staged = staged
    self.untracked = untracked
    self.upstream = upstream
  }

  enum CodingKeys: String, CodingKey {
    case ahead
    case behind
    case branch
    case conflicted
    case head
    case lastCommit = "last_commit"
    case modified
    case staged
    case untracked
    case upstream
  }
}

public struct GivenAnswer: Codable, Hashable, Sendable {
  /// Vide si la question a été écartée.
  public var answers: [String]
  public var question: String

  public init(answers: [String], question: String) {
    self.answers = answers
    self.question = question
  }
}

/// Historique de plusieurs branches à la fois, de quoi les dessiner.
public struct Graph: Codable, Hashable, Sendable {
  /// Du plus récent au plus ancien, un commit toujours avant ses parents.
  public var commits: [GraphCommit]
  /// Commit sur lequel se trouve le dossier du projet.
  public var head: String?
  /// Branches locales dont le dernier commit est trop ancien pour figurer ici.
  public var others: Int

  public init(commits: [GraphCommit], head: String? = nil, others: Int) {
    self.commits = commits
    self.head = head
    self.others = others
  }
}

public struct GraphCommit: Codable, Hashable, Sendable {
  public var commit: GitCommit
  /// Identifiants complets, le premier est la branche suivie. Un parent absent de la liste est plus
  /// ancien que ce qu'elle montre.
  public var parents: [String]
  /// Branches qui en sont là.
  public var refs: [GraphRef]

  public init(commit: GitCommit, parents: [String], refs: [GraphRef]) {
    self.commit = commit
    self.parents = parents
    self.refs = refs
  }
}

public struct GraphRef: Codable, Hashable, Sendable {
  public var current: Bool
  /// Branche par défaut du dépôt.
  public var main: Bool
  public var name: String
  public var remote: Bool
  /// Ouverte dans un autre dossier de travail, souvent par un agent.
  public var worktree: Bool

  public init(current: Bool, main: Bool, name: String, remote: Bool, worktree: Bool) {
    self.current = current
    self.main = main
    self.name = name
    self.remote = remote
    self.worktree = worktree
  }
}

/// Façon dont les conversations se relisent en une journée, sous-agents exclus.
///
/// À chaque réponse, le modèle relit toute la conversation. Le cache rend cette relecture bien moins
/// chère, sauf après une pause trop longue ou un changement de modèle.
public struct Habits: Codable, Hashable, Sendable {
  /// Tokens relus sans cache à cause d'elles.
  public var coldResumeTokens: Int
  /// Reprises après une pause plus longue que la durée du cache.
  public var coldResumes: Int
  /// Somme des tokens relus ou lus pour ces réponses. Divisée par `replies` : taille moyenne.
  public var contextTokens: Int
  public var modelSwitchTokens: Int
  public var modelSwitches: Int
  public var replies: Int

  public init(coldResumeTokens: Int = 0, coldResumes: Int = 0, contextTokens: Int = 0, modelSwitchTokens: Int = 0, modelSwitches: Int = 0, replies: Int = 0) {
    self.coldResumeTokens = coldResumeTokens
    self.coldResumes = coldResumes
    self.contextTokens = contextTokens
    self.modelSwitchTokens = modelSwitchTokens
    self.modelSwitches = modelSwitches
    self.replies = replies
  }

  enum CodingKeys: String, CodingKey {
    case coldResumeTokens = "cold_resume_tokens"
    case coldResumes = "cold_resumes"
    case contextTokens = "context_tokens"
    case modelSwitchTokens = "model_switch_tokens"
    case modelSwitches = "model_switches"
    case replies
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    coldResumeTokens = try box.decodeIfPresent(Int.self, forKey: .coldResumeTokens) ?? 0
    coldResumes = try box.decodeIfPresent(Int.self, forKey: .coldResumes) ?? 0
    contextTokens = try box.decodeIfPresent(Int.self, forKey: .contextTokens) ?? 0
    modelSwitchTokens = try box.decodeIfPresent(Int.self, forKey: .modelSwitchTokens) ?? 0
    modelSwitches = try box.decodeIfPresent(Int.self, forKey: .modelSwitches) ?? 0
    replies = try box.decodeIfPresent(Int.self, forKey: .replies) ?? 0
  }
}

public struct Health: Codable, Hashable, Sendable {
  public var api: String
  /// Empreinte courte du binaire en cours d'exécution.
  public var buildId: String
  /// Fonctions prises en charge, pour qu'une app récente s'adapte à un agent ancien.
  public var capabilities: [String]
  /// `null` tant qu'un premier intervalle de mesure n'est pas écoulé.
  public var cpuPercent: Double?
  public var disk: Capacity?
  public var host: HostInfo
  /// Adresses sur lesquelles l'agent écoute réellement.
  public var listening: [String]
  public var loadAverage: [Double]?
  public var memory: Capacity?
  public var service: ServiceInfo
  public var startedAtMs: Int
  public var tmux: TmuxInfo
  public var uptimeS: Int
  public var version: String

  public init(api: String, buildId: String, capabilities: [String], cpuPercent: Double? = nil, disk: Capacity? = nil, host: HostInfo, listening: [String], loadAverage: [Double]? = nil, memory: Capacity? = nil, service: ServiceInfo, startedAtMs: Int, tmux: TmuxInfo, uptimeS: Int, version: String) {
    self.api = api
    self.buildId = buildId
    self.capabilities = capabilities
    self.cpuPercent = cpuPercent
    self.disk = disk
    self.host = host
    self.listening = listening
    self.loadAverage = loadAverage
    self.memory = memory
    self.service = service
    self.startedAtMs = startedAtMs
    self.tmux = tmux
    self.uptimeS = uptimeS
    self.version = version
  }

  enum CodingKeys: String, CodingKey {
    case api
    case buildId = "build_id"
    case capabilities
    case cpuPercent = "cpu_percent"
    case disk
    case host
    case listening
    case loadAverage = "load_average"
    case memory
    case service
    case startedAtMs = "started_at_ms"
    case tmux
    case uptimeS = "uptime_s"
    case version
  }
}

public struct HostInfo: Codable, Hashable, Sendable {
  public var arch: String
  public var cpus: Int
  public var hostname: String
  public var kernel: String
  public var os: String
  public var uptimeS: Int?

  public init(arch: String, cpus: Int, hostname: String, kernel: String, os: String, uptimeS: Int? = nil) {
    self.arch = arch
    self.cpus = cpus
    self.hostname = hostname
    self.kernel = kernel
    self.os = os
    self.uptimeS = uptimeS
  }

  enum CodingKeys: String, CodingKey {
    case arch
    case cpus
    case hostname
    case kernel
    case os
    case uptimeS = "uptime_s"
  }
}

public enum InstallMethod: String, Codable, Hashable, Sendable, CaseIterable {
  case native
  case npm
  case other
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct InstallSkill: Codable, Hashable, Sendable {
  /// Celui de l'aperçu accepté.
  public var commit: String
  public var path: String
  /// Remplace aussi une skill installée par Merja puis modifiée à la main.
  public var replace: Bool
  public var source: String
  public var tools: [ToolId]

  public init(commit: String, path: String, replace: Bool = false, source: String, tools: [ToolId]) {
    self.commit = commit
    self.path = path
    self.replace = replace
    self.source = source
    self.tools = tools
  }

  enum CodingKeys: String, CodingKey {
    case commit
    case path
    case replace
    case source
    case tools
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    commit = try box.decode(String.self, forKey: .commit)
    path = try box.decode(String.self, forKey: .path)
    replace = try box.decodeIfPresent(Bool.self, forKey: .replace) ?? false
    source = try box.decode(String.self, forKey: .source)
    tools = try box.decode([ToolId].self, forKey: .tools)
  }
}

/// Skill installée par Merja.
public struct InstalledSkill: Codable, Hashable, Sendable, Identifiable {
  public var commit: String
  public var folders: [String]
  public var id: String
  public var installedAtMs: Int
  /// Fichiers changés, ajoutés ou effacés depuis l'installation.
  public var modified: Bool
  public var name: String
  public var path: String
  public var source: String
  public var tools: [ToolId]
  /// Empreinte Git du dossier installé : une autre dans la banque signale une nouvelle version.
  public var tree: String

  public init(commit: String, folders: [String], id: String, installedAtMs: Int, modified: Bool, name: String, path: String, source: String, tools: [ToolId], tree: String) {
    self.commit = commit
    self.folders = folders
    self.id = id
    self.installedAtMs = installedAtMs
    self.modified = modified
    self.name = name
    self.path = path
    self.source = source
    self.tools = tools
    self.tree = tree
  }

  enum CodingKeys: String, CodingKey {
    case commit
    case folders
    case id
    case installedAtMs = "installed_at_ms"
    case modified
    case name
    case path
    case source
    case tools
    case tree
  }
}

public struct InstructionContent: Codable, Hashable, Sendable {
  public var content: String
  public var file: InstructionFile
  public var truncated: Bool

  public init(content: String, file: InstructionFile, truncated: Bool) {
    self.content = content
    self.file = file
    self.truncated = truncated
  }
}

public struct InstructionFile: Codable, Hashable, Sendable, Identifiable {
  public var accountId: String?
  /// Identifiant à passer à `/v1/config/instructions/{id}`.
  public var id: String
  public var modifiedAtMs: Int?
  /// `CLAUDE.md`, `AGENTS.md`…
  public var name: String
  public var path: String
  public var projectPath: String?
  public var scope: Scope
  public var sizeBytes: Int
  public var tool: ToolId

  public init(accountId: String? = nil, id: String, modifiedAtMs: Int? = nil, name: String, path: String, projectPath: String? = nil, scope: Scope, sizeBytes: Int, tool: ToolId) {
    self.accountId = accountId
    self.id = id
    self.modifiedAtMs = modifiedAtMs
    self.name = name
    self.path = path
    self.projectPath = projectPath
    self.scope = scope
    self.sizeBytes = sizeBytes
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case id
    case modifiedAtMs = "modified_at_ms"
    case name
    case path
    case projectPath = "project_path"
    case scope
    case sizeBytes = "size_bytes"
    case tool
  }
}

public struct Instructions: Codable, Hashable, Sendable {
  public var files: [InstructionFile]

  public init(files: [InstructionFile]) {
    self.files = files
  }
}

/// `GET /v1/projects/{id}/issues/{number}`.
public struct IssueDetail: Codable, Hashable, Sendable {
  public var assignees: [String]
  public var author: String?
  public var comments: Int?
  public var createdAtMs: Int?
  public var labels: [IssueLabel]
  /// Confié au compte connecté.
  public var mine: Bool
  public var number: Int
  /// Pull requests ouvertes qui le fermeraient.
  public var pulls: [Int]
  /// Session que Merja a ouverte pour lui, tant qu'elle existe.
  public var sessionId: String?
  public var title: String
  public var updatedAtMs: Int?
  public var url: String
  public var body: String
  public var commentsList: [PullComment]
  /// Des commentaires plus anciens manquent.
  public var discussionTruncated: Bool
  public var open: Bool
  public var repository: String

  public init(assignees: [String], author: String? = nil, comments: Int? = nil, createdAtMs: Int? = nil, labels: [IssueLabel], mine: Bool, number: Int, pulls: [Int], sessionId: String? = nil, title: String, updatedAtMs: Int? = nil, url: String, body: String, commentsList: [PullComment], discussionTruncated: Bool, open: Bool, repository: String) {
    self.assignees = assignees
    self.author = author
    self.comments = comments
    self.createdAtMs = createdAtMs
    self.labels = labels
    self.mine = mine
    self.number = number
    self.pulls = pulls
    self.sessionId = sessionId
    self.title = title
    self.updatedAtMs = updatedAtMs
    self.url = url
    self.body = body
    self.commentsList = commentsList
    self.discussionTruncated = discussionTruncated
    self.open = open
    self.repository = repository
  }

  enum CodingKeys: String, CodingKey {
    case assignees
    case author
    case comments
    case createdAtMs = "created_at_ms"
    case labels
    case mine
    case number
    case pulls
    case sessionId = "session_id"
    case title
    case updatedAtMs = "updated_at_ms"
    case url
    case body
    case commentsList = "comments_list"
    case discussionTruncated = "discussion_truncated"
    case open
    case repository
  }
}

public struct IssueLabel: Codable, Hashable, Sendable {
  /// Six chiffres hexadécimaux, sans dièse.
  public var color: String
  public var name: String

  public init(color: String, name: String) {
    self.color = color
    self.name = name
  }
}

public struct IssueRepository: Codable, Hashable, Sendable {
  /// Tickets ouverts, le dernier modifié d'abord.
  public var issues: [Ticket]
  /// `proprietaire/depot`.
  public var name: String
  /// Nombre total de tickets ouverts : `issues` peut en montrer moins.
  public var open: Int?
  /// Projets du serveur dont c'est le dépôt distant, au moins un.
  public var projects: [String]
  /// Faux si GitHub n'a pas montré ce dépôt à ce compte, ou si ses tickets sont fermés.
  public var readable: Bool

  public init(issues: [Ticket], name: String, open: Int? = nil, projects: [String], readable: Bool) {
    self.issues = issues
    self.name = name
    self.open = open
    self.projects = projects
    self.readable = readable
  }
}

/// `GET /v1/issues`.
public struct Issues: Codable, Hashable, Sendable {
  public var access: PullAccess
  public var me: String?
  public var readAtMs: Int
  public var repositories: [IssueRepository]

  public init(access: PullAccess, me: String? = nil, readAtMs: Int, repositories: [IssueRepository]) {
    self.access = access
    self.me = me
    self.readAtMs = readAtMs
    self.repositories = repositories
  }

  enum CodingKeys: String, CodingKey {
    case access
    case me
    case readAtMs = "read_at_ms"
    case repositories
  }
}

/// Opération longue, suivie par `/v1/events` ou `/v1/jobs/{id}`.
public struct Job: Codable, Hashable, Sendable, Identifiable {
  /// Commande exécutée, telle qu'affichée à l'utilisateur.
  public var command: String
  public var exitCode: Int?
  public var finishedAtMs: Int?
  public var id: String
  /// Nature de l'opération (`tool_install`, `tool_update`, `project_clone`).
  public var kind: String
  /// Fin de la sortie de la commande.
  public var output: String
  public var startedAtMs: Int
  public var state: JobState
  /// Objet de l'opération, par exemple `claude`.
  public var subject: String

  public init(command: String, exitCode: Int? = nil, finishedAtMs: Int? = nil, id: String, kind: String, output: String, startedAtMs: Int, state: JobState, subject: String) {
    self.command = command
    self.exitCode = exitCode
    self.finishedAtMs = finishedAtMs
    self.id = id
    self.kind = kind
    self.output = output
    self.startedAtMs = startedAtMs
    self.state = state
    self.subject = subject
  }

  enum CodingKeys: String, CodingKey {
    case command
    case exitCode = "exit_code"
    case finishedAtMs = "finished_at_ms"
    case id
    case kind
    case output
    case startedAtMs = "started_at_ms"
    case state
    case subject
  }
}

public enum JobState: String, Codable, Hashable, Sendable, CaseIterable {
  case running
  case succeeded
  case failed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct LaunchEffort: Codable, Hashable, Sendable {
  public var advice: EffortAdvice?
  /// Niveau à montrer comme choisi : l'enregistré, sinon le conseillé, sinon celui du modèle.
  public var chosen: EffortChoice
  /// Appliqué si on ne demande rien.
  public var current: String?
  /// Du plus léger au plus poussé.
  public var levels: [EffortLevel]
  /// Enregistré par l'utilisateur dans l'outil.
  public var saved: String?

  public init(advice: EffortAdvice? = nil, chosen: EffortChoice, current: String? = nil, levels: [EffortLevel], saved: String? = nil) {
    self.advice = advice
    self.chosen = chosen
    self.current = current
    self.levels = levels
    self.saved = saved
  }
}

public struct LaunchOptions: Codable, Hashable, Sendable {
  public var effort: LaunchEffort?
  /// Celui qui sera pris.
  public var model: String?
  /// Vide si l'outil ne les donne pas.
  public var models: [ModelChoice]

  public init(effort: LaunchEffort? = nil, model: String? = nil, models: [ModelChoice]) {
    self.effort = effort
    self.model = model
    self.models = models
  }
}

/// Ce qui va être ouvert : `POST /v1/launch-options`.
public struct LaunchRequest: Codable, Hashable, Sendable {
  public var accountId: String?
  /// Outil du catalogue, pour le genre `assistant`.
  public var assistant: String?
  /// Dossier de départ. Par défaut, le home.
  public var cwd: String?
  public var kind: SessionKind
  /// Modèle choisi, dans les mots de l'outil.
  public var model: String?
  /// Demande en cours d'écriture, pour le conseil. Ni gardée ni journalisée.
  public var text: String?

  public init(accountId: String? = nil, assistant: String? = nil, cwd: String? = nil, kind: SessionKind, model: String? = nil, text: String? = nil) {
    self.accountId = accountId
    self.assistant = assistant
    self.cwd = cwd
    self.kind = kind
    self.model = model
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case assistant
    case cwd
    case kind
    case model
    case text
  }
}

public struct Library: Codable, Hashable, Sendable {
  public var banks: [Bank]
  public var installed: [InstalledSkill]
  public var picks: [Pick]

  public init(banks: [Bank], installed: [InstalledSkill], picks: [Pick]) {
    self.banks = banks
    self.installed = installed
    self.picks = picks
  }
}

/// Captures d'écran lues par l'IA, réduites à la taille utile. Un écran déjà vu n'est pas renvoyé.
/// L'original n'est jamais modifié, et l'IA l'obtient en relisant le fichier.
public struct LightCaptures: Codable, Hashable, Sendable {
  public var enabled: Bool

  public init(enabled: Bool) {
    self.enabled = enabled
  }
}

public struct Live: Codable, Hashable, Sendable {
  public var ask: LiveAsk?
  public var atMs: Int
  /// Les plus pressantes d'abord. Les sessions au repos n'y figurent pas.
  public var lines: [LiveLine]
  /// Sessions actives qui n'ont pas tenu dans `lines`.
  public var more: Int
  /// Nom du serveur, tel qu'il se nomme lui-même.
  public var server: String
  public var waiting: Int
  public var working: Int

  public init(ask: LiveAsk? = nil, atMs: Int, lines: [LiveLine], more: Int, server: String, waiting: Int, working: Int) {
    self.ask = ask
    self.atMs = atMs
    self.lines = lines
    self.more = more
    self.server = server
    self.waiting = waiting
    self.working = working
  }

  enum CodingKeys: String, CodingKey {
    case ask
    case atMs = "at_ms"
    case lines
    case more
    case server
    case waiting
    case working
  }
}

/// Agent IA qui tient le terminal en ce moment, quelle que soit la façon dont il a été lancé : par
/// Merja, par un autre programme ou à la main dans un shell.
public struct LiveAgent: Codable, Hashable, Sendable {
  /// Compte déclaré dans Merja. Absent s'il ne l'est pas, ou si l'outil n'en a pas.
  public var accountId: String?
  public var chat: ChatAccess
  /// Dossier du compte, même s'il n'est pas déclaré dans Merja.
  public var configDir: String?
  public var conversationId: String?
  /// Nom à afficher.
  public var name: String
  /// `claude`, `codex`, ou l'identifiant de l'outil dans le catalogue (`vibe`, `gemini`…).
  public var tool: String

  public init(accountId: String? = nil, chat: ChatAccess, configDir: String? = nil, conversationId: String? = nil, name: String, tool: String) {
    self.accountId = accountId
    self.chat = chat
    self.configDir = configDir
    self.conversationId = conversationId
    self.name = name
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case chat
    case configDir = "config_dir"
    case conversationId = "conversation_id"
    case name
    case tool
  }
}

public struct LiveAsk: Codable, Hashable, Sendable {
  public var atMs: Int
  public var content: LiveAskContent
  /// Autres demandes en attente, toutes sessions confondues.
  public var others: Int
  /// À renvoyer à `POST /v1/sessions/{session}/chat/requests/{request}`.
  public var request: String
  public var session: String

  public init(atMs: Int, content: LiveAskContent, others: Int, request: String, session: String) {
    self.atMs = atMs
    self.content = content
    self.others = others
    self.request = request
    self.session = session
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case content
    case others
    case request
    case session
  }
}

/// Une demande raccourcie. `partial` : le texte a été coupé, ou la réponse demande l'app.
public enum LiveAskContent: Codable, Hashable, Sendable {
  case approval(Approval)
  case question(Question)
  case folder(Folder)
  case plan(Plan)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Approval: Codable, Hashable, Sendable {
    public var action: ToolAction
    /// Lignes ajoutées et retirées, quand la demande porte sur des fichiers.
    public var added: Int?
    public var choices: [ApprovalChoice]
    public var partial: Bool
    public var removed: Int?
    /// Commande, fichier ou adresse.
    public var subject: String?
    public var title: String?
    /// Nom donné par l'outil : `Bash`, `Edit`…
    public var tool: String

    public init(action: ToolAction, added: Int? = nil, choices: [ApprovalChoice], partial: Bool, removed: Int? = nil, subject: String? = nil, title: String? = nil, tool: String) {
      self.action = action
      self.added = added
      self.choices = choices
      self.partial = partial
      self.removed = removed
      self.subject = subject
      self.title = title
      self.tool = tool
    }
  }

  public struct Question: Codable, Hashable, Sendable, Identifiable {
    /// Identifiant de la question, clé de la réponse.
    public var id: String
    public var options: [String]
    /// Plusieurs questions, plusieurs réponses ou réponse secrète : à régler dans l'app.
    public var partial: Bool
    public var text: String

    public init(id: String, options: [String], partial: Bool, text: String) {
      self.id = id
      self.options = options
      self.partial = partial
      self.text = text
    }
  }

  public struct Folder: Codable, Hashable, Sendable {
    public var choices: [ApprovalChoice]
    public var path: String

    public init(choices: [ApprovalChoice], path: String) {
      self.choices = choices
      self.path = path
    }
  }

  public struct Plan: Codable, Hashable, Sendable {
    public var choices: [ApprovalChoice]
    public var excerpt: String
    public var partial: Bool

    public init(choices: [ApprovalChoice], excerpt: String, partial: Bool) {
      self.choices = choices
      self.excerpt = excerpt
      self.partial = partial
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "approval": self = .approval(try Approval(from: decoder))
    case "question": self = .question(try Question(from: decoder))
    case "folder": self = .folder(try Folder(from: decoder))
    case "plan": self = .plan(try Plan(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .approval(let value):
      try box.encode("approval", forKey: .type)
      try value.encode(to: encoder)
    case .question(let value):
      try box.encode("question", forKey: .type)
      try value.encode(to: encoder)
    case .folder(let value):
      try box.encode("folder", forKey: .type)
      try value.encode(to: encoder)
    case .plan(let value):
      try box.encode("plan", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public struct LiveLine: Codable, Hashable, Sendable {
  /// Sous-agents au travail.
  public var agents: Int
  public var assistant: String?
  /// Nom choisi du worktree, sinon celui du dossier de travail.
  public var folder: String?
  public var kind: SessionKind
  public var mood: LiveMood
  public var name: String
  public var session: String
  /// Depuis quand elle est dans cet état.
  public var sinceMs: Int
  public var step: LiveStep?
  public var tasks: LiveTasks?
  /// Durée du travail qui vient de finir.
  public var workedMs: Int?

  public init(agents: Int, assistant: String? = nil, folder: String? = nil, kind: SessionKind, mood: LiveMood, name: String, session: String, sinceMs: Int, step: LiveStep? = nil, tasks: LiveTasks? = nil, workedMs: Int? = nil) {
    self.agents = agents
    self.assistant = assistant
    self.folder = folder
    self.kind = kind
    self.mood = mood
    self.name = name
    self.session = session
    self.sinceMs = sinceMs
    self.step = step
    self.tasks = tasks
    self.workedMs = workedMs
  }

  enum CodingKeys: String, CodingKey {
    case agents
    case assistant
    case folder
    case kind
    case mood
    case name
    case session
    case sinceMs = "since_ms"
    case step
    case tasks
    case workedMs = "worked_ms"
  }
}

/// Du moins pressant au plus pressant.
public enum LiveMood: String, Codable, Hashable, Sendable, CaseIterable {
  case done
  case limited
  case working
  case asking
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Dernière action de l'outil.
public struct LiveStep: Codable, Hashable, Sendable {
  public var action: ToolAction
  /// Phrase du modèle, sinon ce sur quoi porte l'action. Coupé.
  public var text: String?

  public init(action: ToolAction, text: String? = nil) {
    self.action = action
    self.text = text
  }
}

/// Avancement annoncé par l'outil dans sa propre liste de tâches. Jamais estimé.
public struct LiveTasks: Codable, Hashable, Sendable {
  /// Tâche en cours.
  public var current: String?
  public var done: Int
  public var total: Int

  public init(current: String? = nil, done: Int, total: Int) {
    self.current = current
    self.done = done
    self.total = total
  }
}

public enum LoginState: String, Codable, Hashable, Sendable, CaseIterable {
  case loggedIn = "logged_in"
  case loggedOut = "logged_out"
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct McpCheck: Codable, Hashable, Sendable {
  /// Fin de la dernière vérification.
  public var checkedAtMs: Int?
  /// Une vérification est en cours.
  public var checking: Bool
  public var servers: [McpHealth]

  public init(checkedAtMs: Int? = nil, checking: Bool, servers: [McpHealth]) {
    self.checkedAtMs = checkedAtMs
    self.checking = checking
    self.servers = servers
  }

  enum CodingKeys: String, CodingKey {
    case checkedAtMs = "checked_at_ms"
    case checking
    case servers
  }
}

/// État d'un serveur MCP, d'après la CLI du compte.
public struct McpHealth: Codable, Hashable, Sendable {
  public var accountId: String
  public var name: String
  public var state: McpState
  public var tool: ToolId

  public init(accountId: String, name: String, state: McpState, tool: ToolId) {
    self.accountId = accountId
    self.name = name
    self.state = state
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case name
    case state
    case tool
  }
}

/// Serveur MCP à reconnecter.
public struct McpLogin: Codable, Hashable, Sendable {
  public var accountId: String
  public var name: String

  public init(accountId: String, name: String) {
    self.accountId = accountId
    self.name = name
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case name
  }
}

/// Serveur MCP. Les valeurs susceptibles de contenir un secret ne quittent jamais l'agent.
public struct McpServer: Codable, Hashable, Sendable {
  public var accountId: String?
  /// Programme lancé, sans ses arguments.
  public var command: String?
  /// `null` si la configuration ne le dit pas.
  public var enabled: Bool?
  /// Noms des variables d'environnement, sans leur valeur.
  public var envNames: [String]
  /// Noms des en-têtes, sans leur valeur.
  public var headerNames: [String]
  /// Nombre d'arguments masqués.
  public var hiddenArgs: Int
  public var name: String
  /// Protocole et hôte seulement (`https://mcp.example.com`).
  public var origin: String?
  public var projectPath: String?
  public var scope: Scope
  public var sourcePath: String
  public var tool: ToolId
  public var transport: McpTransport

  public init(accountId: String? = nil, command: String? = nil, enabled: Bool? = nil, envNames: [String], headerNames: [String], hiddenArgs: Int, name: String, origin: String? = nil, projectPath: String? = nil, scope: Scope, sourcePath: String, tool: ToolId, transport: McpTransport) {
    self.accountId = accountId
    self.command = command
    self.enabled = enabled
    self.envNames = envNames
    self.headerNames = headerNames
    self.hiddenArgs = hiddenArgs
    self.name = name
    self.origin = origin
    self.projectPath = projectPath
    self.scope = scope
    self.sourcePath = sourcePath
    self.tool = tool
    self.transport = transport
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case command
    case enabled
    case envNames = "env_names"
    case headerNames = "header_names"
    case hiddenArgs = "hidden_args"
    case name
    case origin
    case projectPath = "project_path"
    case scope
    case sourcePath = "source_path"
    case tool
    case transport
  }
}

public struct McpServers: Codable, Hashable, Sendable {
  public var problems: [ConfigProblem]
  public var servers: [McpServer]

  public init(problems: [ConfigProblem], servers: [McpServer]) {
    self.problems = problems
    self.servers = servers
  }
}

public enum McpState: String, Codable, Hashable, Sendable, CaseIterable {
  case connected
  case signedIn = "signed_in"
  case needsLogin = "needs_login"
  case failed
  case pending
  case disabled
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum McpTransport: String, Codable, Hashable, Sendable, CaseIterable {
  case stdio
  case http
  case sse
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum MergeMethod: String, Codable, Hashable, Sendable, CaseIterable {
  case merge
  case squash
  case rebase
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct MergePull: Codable, Hashable, Sendable {
  /// Commit lu : GitHub refuse la fusion si un autre a été poussé depuis.
  public var head: String
  public var method: MergeMethod

  public init(head: String, method: MergeMethod) {
    self.head = head
    self.method = method
  }
}

/// Ce que GitHub répondrait à une demande de fusion.
public enum MergeReadiness: String, Codable, Hashable, Sendable, CaseIterable {
  case ready
  case unstable
  case blocked
  case behind
  case conflict
  case draft
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// État relu sur GitHub après une demande de fusion.
public struct Merged: Codable, Hashable, Sendable {
  /// Acceptée, mais pas encore faite.
  public var pending: Bool
  public var state: PullState

  public init(pending: Bool, state: PullState) {
    self.pending = pending
    self.state = state
  }
}

public struct ModelChoice: Codable, Hashable, Sendable, Identifiable {
  public var description: String?
  public var id: String
  public var name: String
  /// Ancien modèle, à ranger à part.
  public var older: Bool

  public init(description: String? = nil, id: String, name: String, older: Bool) {
    self.description = description
    self.id = id
    self.name = name
    self.older = older
  }
}

/// Limite hebdomadaire propre à un modèle.
public struct ModelRateLimit: Codable, Hashable, Sendable {
  /// Nom du modèle, tel que l'outil l'écrit.
  public var model: String
  public var resetsAtMs: Int?
  public var usedPercent: Double
  public var windowMinutes: Int

  public init(model: String, resetsAtMs: Int? = nil, usedPercent: Double, windowMinutes: Int) {
    self.model = model
    self.resetsAtMs = resetsAtMs
    self.usedPercent = usedPercent
    self.windowMinutes = windowMinutes
  }

  enum CodingKeys: String, CodingKey {
    case model
    case resetsAtMs = "resets_at_ms"
    case usedPercent = "used_percent"
    case windowMinutes = "window_minutes"
  }
}

/// Ce qui manque au serveur et que seul un administrateur peut ajouter.
public enum Need: String, Codable, Hashable, Sendable, CaseIterable {
  case linger
  case git
  case curl
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Needs: Codable, Hashable, Sendable {
  /// Vrai si l'utilisateur semble pouvoir l'exécuter lui-même.
  public var canRun: Bool
  /// Commande unique qui règle tout. `null` si Merja ne sait pas l'écrire pour ce système.
  public var command: String?
  public var missing: [Need]

  public init(canRun: Bool, command: String? = nil, missing: [Need]) {
    self.canRun = canRun
    self.command = command
    self.missing = missing
  }

  enum CodingKeys: String, CodingKey {
    case canRun = "can_run"
    case command
    case missing
  }
}

/// Copie de travail : un worktree Git, sur sa propre branche. Sans `fresh` ni `base`, elle part du
/// dernier commit du dossier.
public struct NewCopy: Codable, Hashable, Sendable {
  /// Branche de départ, locale ou `origin/…`. Implique `fresh`.
  public var base: String?
  /// Branche neuve, partie de `base` ou de la branche principale du dépôt distant, relue juste
  /// avant. Ce qui porte déjà ce nom est refusé au lieu d'être repris. Capacité
  /// `projects.copies.base`.
  public var fresh: Bool
  /// Écrit librement, l'agent en fait un nom de branche. Une branche de ce nom est reprise si elle
  /// existe. Par défaut, `merja-1`, `merja-2` et ainsi de suite.
  public var name: String?

  public init(base: String? = nil, fresh: Bool = false, name: String? = nil) {
    self.base = base
    self.fresh = fresh
    self.name = name
  }

  enum CodingKeys: String, CodingKey {
    case base
    case fresh
    case name
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    base = try box.decodeIfPresent(String.self, forKey: .base)
    fresh = try box.decodeIfPresent(Bool.self, forKey: .fresh) ?? false
    name = try box.decodeIfPresent(String.self, forKey: .name)
  }
}

public enum NoticeKind: String, Codable, Hashable, Sendable, CaseIterable {
  case command
  case output
  case compacted
  case interrupted
  case error
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Rouvre une conversation passée dans une nouvelle session : `POST /v1/conversations/open`.
public struct OpenConversation: Codable, Hashable, Sendable {
  public var accountId: String?
  public var conversationId: String
  public var kind: SessionKind

  public init(accountId: String? = nil, conversationId: String, kind: SessionKind) {
    self.accountId = accountId
    self.conversationId = conversationId
    self.kind = kind
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case conversationId = "conversation_id"
    case kind
  }
}

/// Ce qu'un outil peut faire sans demander. Chaque outil a ses mots, l'agent les traduit.
public enum PermissionMode: String, Codable, Hashable, Sendable, CaseIterable {
  case `default`
  case acceptEdits = "accept_edits"
  case auto
  case plan
  case bypass
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Skill conseillée à quelqu'un qui débute.
public struct Pick: Codable, Hashable, Sendable {
  public var name: String
  /// Dossier de la skill dans le dépôt.
  public var path: String
  public var source: String
  /// Ce qu'elle apporte, en une phrase simple.
  public var summary: String
  public var theme: PickTheme

  public init(name: String, path: String, source: String, summary: String, theme: PickTheme) {
    self.name = name
    self.path = path
    self.source = source
    self.summary = summary
    self.theme = theme
  }
}

public enum PickTheme: String, Codable, Hashable, Sendable, CaseIterable {
  case interface
  case method
  case quality
  case services
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Ce que changerait un retour : `GET /v1/sessions/{id}/points/{point}`.
public struct PointDetail: Codable, Hashable, Sendable, Identifiable {
  public var atMs: Int
  public var id: String
  public var kind: PointKind
  /// Début de la demande qui a suivi.
  public var text: String?
  /// Commits faits depuis. Ils restent dans l'historique.
  public var commitsSince: Int?
  /// De l'état présent vers celui du point : une ligne ajoutée depuis y est retirée.
  public var files: [FileChange]
  public var filesTotal: Int
  /// Autres sessions ouvertes dans le même dossier, dont le travail serait touché.
  public var sharedWith: [String]
  /// Fichiers trop lourds pour être gardés : ils resteront tels quels.
  public var skipped: [String]

  public init(atMs: Int, id: String, kind: PointKind, text: String? = nil, commitsSince: Int? = nil, files: [FileChange], filesTotal: Int, sharedWith: [String], skipped: [String]) {
    self.atMs = atMs
    self.id = id
    self.kind = kind
    self.text = text
    self.commitsSince = commitsSince
    self.files = files
    self.filesTotal = filesTotal
    self.sharedWith = sharedWith
    self.skipped = skipped
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case id
    case kind
    case text
    case commitsSince = "commits_since"
    case files
    case filesTotal = "files_total"
    case sharedWith = "shared_with"
    case skipped
  }
}

public enum PointKind: String, Codable, Hashable, Sendable, CaseIterable {
  case request
  case restore
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// `GET /v1/sessions/{id}/points`.
public struct Points: Codable, Hashable, Sendable {
  public var access: PointsAccess
  /// Le plus récent d'abord.
  public var items: [RestorePoint]

  public init(access: PointsAccess, items: [RestorePoint]) {
    self.access = access
    self.items = items
  }
}

/// Ce qui empêche de garder des points.
public enum PointsAccess: String, Codable, Hashable, Sendable, CaseIterable {
  case ready
  case noRepository = "no_repository"
  case tooLarge = "too_large"
  case unsupported
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Project: Codable, Hashable, Sendable, Identifiable {
  /// Couleur choisie, `#rrggbb`. Capacité `projects.labels`.
  public var color: String?
  public var git: GitSummary?
  /// Identifiant stable, dérivé du chemin.
  public var id: String
  public var name: String
  public var path: String

  public init(color: String? = nil, git: GitSummary? = nil, id: String, name: String, path: String) {
    self.color = color
    self.git = git
    self.id = id
    self.name = name
    self.path = path
  }
}

public struct ProjectDetail: Codable, Hashable, Sendable, Identifiable {
  /// Couleur choisie, `#rrggbb`. Capacité `projects.labels`.
  public var color: String?
  public var git: GitSummary?
  /// Identifiant stable, dérivé du chemin.
  public var id: String
  public var name: String
  public var path: String
  public var files: [ChangedFile]
  /// Vrai si la liste des fichiers a été raccourcie.
  public var filesTruncated: Bool
  /// Adresse du dépôt distant, sans identifiants.
  public var remoteUrl: String?
  public var worktrees: [Worktree]

  public init(color: String? = nil, git: GitSummary? = nil, id: String, name: String, path: String, files: [ChangedFile], filesTruncated: Bool, remoteUrl: String? = nil, worktrees: [Worktree]) {
    self.color = color
    self.git = git
    self.id = id
    self.name = name
    self.path = path
    self.files = files
    self.filesTruncated = filesTruncated
    self.remoteUrl = remoteUrl
    self.worktrees = worktrees
  }

  enum CodingKeys: String, CodingKey {
    case color
    case git
    case id
    case name
    case path
    case files
    case filesTruncated = "files_truncated"
    case remoteUrl = "remote_url"
    case worktrees
  }
}

/// Consommation du travail fait dans un projet, tous comptes confondus.
public struct ProjectUsage: Codable, Hashable, Sendable {
  public var daily: [DailyUsage]
  public var lastUsedAtMs: Int?
  public var name: String?
  /// `null` pour ce qui s'est passé hors des projets connus.
  public var projectId: String?
  public var tokens: TokenUsage
  public var tools: [ToolUsage]

  public init(daily: [DailyUsage], lastUsedAtMs: Int? = nil, name: String? = nil, projectId: String? = nil, tokens: TokenUsage, tools: [ToolUsage]) {
    self.daily = daily
    self.lastUsedAtMs = lastUsedAtMs
    self.name = name
    self.projectId = projectId
    self.tokens = tokens
    self.tools = tools
  }

  enum CodingKeys: String, CodingKey {
    case daily
    case lastUsedAtMs = "last_used_at_ms"
    case name
    case projectId = "project_id"
    case tokens
    case tools
  }
}

/// `POST /v1/prompts` et `PUT /v1/prompts/{id}`.
public struct PromptSettings: Codable, Hashable, Sendable {
  public var name: String
  /// Projet où la proposer. Partout, s'il est absent.
  public var projectPath: String?
  public var text: String

  public init(name: String, projectPath: String? = nil, text: String) {
    self.name = name
    self.projectPath = projectPath
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case name
    case projectPath = "project_path"
    case text
  }
}

public struct Proof: Codable, Hashable, Sendable {
  public var atMs: Int?
  public var failed: Int?
  public var kind: ProofKind
  /// Commande lancée, abrégée.
  public var label: String?
  /// Une partie seulement : un fichier, un filtre, un paquet.
  public var partial: Bool
  public var passed: Int?
  public var skipped: Int?
  public var state: ProofState

  public init(atMs: Int? = nil, failed: Int? = nil, kind: ProofKind, label: String? = nil, partial: Bool, passed: Int? = nil, skipped: Int? = nil, state: ProofState) {
    self.atMs = atMs
    self.failed = failed
    self.kind = kind
    self.label = label
    self.partial = partial
    self.passed = passed
    self.skipped = skipped
    self.state = state
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case failed
    case kind
    case label
    case partial
    case passed
    case skipped
    case state
  }
}

public enum ProofKind: String, Codable, Hashable, Sendable, CaseIterable {
  case tests
  case types
  case lint
  case build
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum ProofState: String, Codable, Hashable, Sendable, CaseIterable {
  case passed
  case failed
  case stale
  case notRun = "not_run"
  case unconfirmed
  case running
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Proofs: Codable, Hashable, Sendable {
  /// Dernière modification du code, si elle est datée.
  public var changedAtMs: Int?
  /// Vide si la session n'a pas modifié de code, ou tant que l'outil travaille.
  public var items: [Proof]

  public init(changedAtMs: Int? = nil, items: [Proof]) {
    self.changedAtMs = changedAtMs
    self.items = items
  }

  enum CodingKeys: String, CodingKey {
    case changedAtMs = "changed_at_ms"
    case items
  }
}

public struct Pull: Codable, Hashable, Sendable {
  public var added: Int
  /// Une relecture est demandée au compte connecté, ou à une de ses équipes.
  public var asked: Bool
  /// `null` si le compte n'existe plus.
  public var author: String?
  public var base: String
  /// Branche proposée, et celle qui la recevrait.
  public var branch: String
  public var changedFiles: Int
  public var checks: CheckState?
  public var comments: Int?
  /// `null` tant que GitHub ne l'a pas calculé.
  public var conflict: Bool?
  public var createdAtMs: Int?
  public var decision: PullDecision?
  public var draft: Bool
  /// Commit proposé, à redonner pour relire ou fusionner : c'est celui-là qui a été lu.
  public var head: String
  /// Ouverte par le compte connecté.
  public var mine: Bool
  public var number: Int
  public var removed: Int
  /// Le compte connecté a déjà relu ce dernier commit.
  public var reviewed: Bool
  public var state: PullState
  public var title: String
  public var updatedAtMs: Int?
  public var url: String

  public init(added: Int, asked: Bool, author: String? = nil, base: String, branch: String, changedFiles: Int, checks: CheckState? = nil, comments: Int? = nil, conflict: Bool? = nil, createdAtMs: Int? = nil, decision: PullDecision? = nil, draft: Bool, head: String, mine: Bool, number: Int, removed: Int, reviewed: Bool, state: PullState, title: String, updatedAtMs: Int? = nil, url: String) {
    self.added = added
    self.asked = asked
    self.author = author
    self.base = base
    self.branch = branch
    self.changedFiles = changedFiles
    self.checks = checks
    self.comments = comments
    self.conflict = conflict
    self.createdAtMs = createdAtMs
    self.decision = decision
    self.draft = draft
    self.head = head
    self.mine = mine
    self.number = number
    self.removed = removed
    self.reviewed = reviewed
    self.state = state
    self.title = title
    self.updatedAtMs = updatedAtMs
    self.url = url
  }

  enum CodingKeys: String, CodingKey {
    case added
    case asked
    case author
    case base
    case branch
    case changedFiles = "changed_files"
    case checks
    case comments
    case conflict
    case createdAtMs = "created_at_ms"
    case decision
    case draft
    case head
    case mine
    case number
    case removed
    case reviewed
    case state
    case title
    case updatedAtMs = "updated_at_ms"
    case url
  }
}

/// Ce qui permet, ou empêche, de lire GitHub.
public enum PullAccess: String, Codable, Hashable, Sendable, CaseIterable {
  case ready
  case toolMissing = "tool_missing"
  case signedOut = "signed_out"
  case noRepository = "no_repository"
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct PullCheck: Codable, Hashable, Sendable {
  public var name: String
  /// Le dépôt l'exige avant de fusionner.
  public var required: Bool
  public var state: CheckState
  public var url: String?

  public init(name: String, required: Bool, state: CheckState, url: String? = nil) {
    self.name = name
    self.required = required
    self.state = state
    self.url = url
  }
}

public struct PullComment: Codable, Hashable, Sendable {
  public var atMs: Int?
  public var author: String?
  public var body: String

  public init(atMs: Int? = nil, author: String? = nil, body: String) {
    self.atMs = atMs
    self.author = author
    self.body = body
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case author
    case body
  }
}

/// Ce que les relectures décident, selon les règles du dépôt.
public enum PullDecision: String, Codable, Hashable, Sendable, CaseIterable {
  case approved
  case changesRequested = "changes_requested"
  case required
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct PullDetail: Codable, Hashable, Sendable {
  public var added: Int
  /// Une relecture est demandée au compte connecté, ou à une de ses équipes.
  public var asked: Bool
  /// `null` si le compte n'existe plus.
  public var author: String?
  public var base: String
  /// Branche proposée, et celle qui la recevrait.
  public var branch: String
  public var changedFiles: Int
  public var checks: CheckState?
  public var comments: Int?
  /// `null` tant que GitHub ne l'a pas calculé.
  public var conflict: Bool?
  public var createdAtMs: Int?
  public var decision: PullDecision?
  public var draft: Bool
  /// Commit proposé, à redonner pour relire ou fusionner : c'est celui-là qui a été lu.
  public var head: String
  /// Ouverte par le compte connecté.
  public var mine: Bool
  public var number: Int
  public var removed: Int
  /// Le compte connecté a déjà relu ce dernier commit.
  public var reviewed: Bool
  public var state: PullState
  public var title: String
  public var updatedAtMs: Int?
  public var url: String
  public var body: String
  /// Le compte connecté a le droit de fusionner dans ce dépôt.
  public var canMerge: Bool
  public var checksList: [PullCheck]
  /// Nombre total de vérifications : `checks_list` peut en montrer moins.
  public var checksTotal: Int
  public var commentsList: [PullComment]
  public var commits: Int?
  /// Vrai si une partie de la discussion ne figure pas ici.
  public var discussionTruncated: Bool
  /// Un fichier sans `patch` est binaire ou trop gros pour GitHub.
  public var files: [FileChange]
  /// Vrai si la liste des fichiers a été raccourcie.
  public var filesTruncated: Bool
  public var merge: MergeReadiness
  /// Fusion déjà demandée : GitHub la fera à son tour, ou une fois les vérifications passées.
  public var mergePending: Bool
  /// Façons de fusionner permises par le dépôt, l'habituelle d'abord.
  public var methods: [MergeMethod]
  /// Dernier avis de chacun.
  public var opinions: [PullReview]
  /// `proprietaire/depot`.
  public var repository: String
  /// Relectures accompagnées d'un texte, de la plus ancienne à la plus récente.
  public var reviews: [PullReview]
  public var threads: [PullThread]
  /// Comptes et équipes dont la relecture est attendue.
  public var waitingFor: [String]

  public init(added: Int, asked: Bool, author: String? = nil, base: String, branch: String, changedFiles: Int, checks: CheckState? = nil, comments: Int? = nil, conflict: Bool? = nil, createdAtMs: Int? = nil, decision: PullDecision? = nil, draft: Bool, head: String, mine: Bool, number: Int, removed: Int, reviewed: Bool, state: PullState, title: String, updatedAtMs: Int? = nil, url: String, body: String, canMerge: Bool, checksList: [PullCheck], checksTotal: Int, commentsList: [PullComment], commits: Int? = nil, discussionTruncated: Bool, files: [FileChange], filesTruncated: Bool, merge: MergeReadiness, mergePending: Bool, methods: [MergeMethod], opinions: [PullReview], repository: String, reviews: [PullReview], threads: [PullThread], waitingFor: [String]) {
    self.added = added
    self.asked = asked
    self.author = author
    self.base = base
    self.branch = branch
    self.changedFiles = changedFiles
    self.checks = checks
    self.comments = comments
    self.conflict = conflict
    self.createdAtMs = createdAtMs
    self.decision = decision
    self.draft = draft
    self.head = head
    self.mine = mine
    self.number = number
    self.removed = removed
    self.reviewed = reviewed
    self.state = state
    self.title = title
    self.updatedAtMs = updatedAtMs
    self.url = url
    self.body = body
    self.canMerge = canMerge
    self.checksList = checksList
    self.checksTotal = checksTotal
    self.commentsList = commentsList
    self.commits = commits
    self.discussionTruncated = discussionTruncated
    self.files = files
    self.filesTruncated = filesTruncated
    self.merge = merge
    self.mergePending = mergePending
    self.methods = methods
    self.opinions = opinions
    self.repository = repository
    self.reviews = reviews
    self.threads = threads
    self.waitingFor = waitingFor
  }

  enum CodingKeys: String, CodingKey {
    case added
    case asked
    case author
    case base
    case branch
    case changedFiles = "changed_files"
    case checks
    case comments
    case conflict
    case createdAtMs = "created_at_ms"
    case decision
    case draft
    case head
    case mine
    case number
    case removed
    case reviewed
    case state
    case title
    case updatedAtMs = "updated_at_ms"
    case url
    case body
    case canMerge = "can_merge"
    case checksList = "checks_list"
    case checksTotal = "checks_total"
    case commentsList = "comments_list"
    case commits
    case discussionTruncated = "discussion_truncated"
    case files
    case filesTruncated = "files_truncated"
    case merge
    case mergePending = "merge_pending"
    case methods
    case opinions
    case repository
    case reviews
    case threads
    case waitingFor = "waiting_for"
  }
}

public struct PullRepository: Codable, Hashable, Sendable {
  /// `proprietaire/depot`.
  public var name: String
  /// Nombre total de pull requests ouvertes : `pulls` peut en montrer moins.
  public var open: Int?
  /// Projets du serveur dont c'est le dépôt distant, au moins un.
  public var projects: [String]
  /// Pull requests ouvertes, la dernière modifiée d'abord.
  public var pulls: [Pull]
  /// Faux si GitHub n'a pas montré ce dépôt à ce compte.
  public var readable: Bool

  public init(name: String, open: Int? = nil, projects: [String], pulls: [Pull], readable: Bool) {
    self.name = name
    self.open = open
    self.projects = projects
    self.pulls = pulls
    self.readable = readable
  }
}

public struct PullReview: Codable, Hashable, Sendable {
  public var atMs: Int?
  public var author: String?
  public var body: String
  /// Porte sur un commit plus ancien que le dernier.
  public var outdated: Bool
  public var verdict: PullVerdict

  public init(atMs: Int? = nil, author: String? = nil, body: String, outdated: Bool, verdict: PullVerdict) {
    self.atMs = atMs
    self.author = author
    self.body = body
    self.outdated = outdated
    self.verdict = verdict
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case author
    case body
    case outdated
    case verdict
  }
}

public enum PullState: String, Codable, Hashable, Sendable, CaseIterable {
  case open
  case merged
  case closed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Discussion attachée à une ligne.
public struct PullThread: Codable, Hashable, Sendable {
  public var comments: [PullComment]
  public var line: Int?
  public var outdated: Bool
  public var path: String
  public var resolved: Bool

  public init(comments: [PullComment], line: Int? = nil, outdated: Bool, path: String, resolved: Bool) {
    self.comments = comments
    self.line = line
    self.outdated = outdated
    self.path = path
    self.resolved = resolved
  }
}

public enum PullVerdict: String, Codable, Hashable, Sendable, CaseIterable {
  case approve
  case requestChanges = "request_changes"
  case comment
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Pulls: Codable, Hashable, Sendable {
  public var access: PullAccess
  /// Nom du compte GitHub connecté.
  public var me: String?
  public var readAtMs: Int
  public var repositories: [PullRepository]

  public init(access: PullAccess, me: String? = nil, readAtMs: Int, repositories: [PullRepository]) {
    self.access = access
    self.me = me
    self.readAtMs = readAtMs
    self.repositories = repositories
  }

  enum CodingKeys: String, CodingKey {
    case access
    case me
    case readAtMs = "read_at_ms"
    case repositories
  }
}

/// Activité affichée par l'appareil : `PUT /v1/push/activity`. Sans jeton : elle est terminée.
public struct PushActivity: Codable, Hashable, Sendable {
  /// L'utilisateur l'a retirée d'un geste : l'agent n'en lance plus avant que l'app en montre une nouvelle.
  public var dismissed: Bool
  /// Début de l'activité : iOS les arrête toutes après huit heures.
  public var startedAtMs: Int
  public var token: String?

  public init(dismissed: Bool = false, startedAtMs: Int, token: String? = nil) {
    self.dismissed = dismissed
    self.startedAtMs = startedAtMs
    self.token = token
  }

  enum CodingKeys: String, CodingKey {
    case dismissed
    case startedAtMs = "started_at_ms"
    case token
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    dismissed = try box.decodeIfPresent(Bool.self, forKey: .dismissed) ?? false
    startedAtMs = try box.decode(Int.self, forKey: .startedAtMs)
    token = try box.decodeIfPresent(String.self, forKey: .token)
  }
}

/// Inscription de l'appareil qui appelle : `PUT /v1/push/device`. Remplace la précédente.
public struct PushDevice: Codable, Hashable, Sendable {
  /// Jeton des notifications ordinaires. Absent si l'utilisateur les a refusées.
  public var alertToken: String?
  /// Identifiant de l'app.
  public var bundle: String
  public var environment: PushEnvironment
  public var preferences: PushPreferences?
  public var relay: PushRelay?
  /// Clé AES de 256 bits créée par l'appareil, en base64.
  public var sealKey: String
  public var sounds: PushSounds?
  /// Jeton qui permet de lancer une activité app fermée.
  public var startToken: String?

  public init(alertToken: String? = nil, bundle: String, environment: PushEnvironment, preferences: PushPreferences? = nil, relay: PushRelay? = nil, sealKey: String, sounds: PushSounds? = nil, startToken: String? = nil) {
    self.alertToken = alertToken
    self.bundle = bundle
    self.environment = environment
    self.preferences = preferences
    self.relay = relay
    self.sealKey = sealKey
    self.sounds = sounds
    self.startToken = startToken
  }

  enum CodingKeys: String, CodingKey {
    case alertToken = "alert_token"
    case bundle
    case environment
    case preferences
    case relay
    case sealKey = "seal_key"
    case sounds
    case startToken = "start_token"
  }
}

/// Serveur d'Apple qui connaît le jeton : une app lancée par Xcode n'a pas le même que celle de
/// TestFlight ou de l'App Store.
public enum PushEnvironment: String, Codable, Hashable, Sendable, CaseIterable {
  case sandbox
  case production
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Clé APNs du compte développeur : `PUT /v1/push/key`. Jamais rendue ensuite.
public struct PushKey: Codable, Hashable, Sendable {
  /// Dix caractères, affichés par Apple à côté de la clé.
  public var keyId: String
  /// Contenu du fichier `.p8`.
  public var pem: String
  /// Identifiant de l'équipe, dix caractères.
  public var teamId: String

  public init(keyId: String, pem: String, teamId: String) {
    self.keyId = keyId
    self.pem = pem
    self.teamId = teamId
  }

  enum CodingKeys: String, CodingKey {
    case keyId = "key_id"
    case pem
    case teamId = "team_id"
  }
}

public struct PushKeyInfo: Codable, Hashable, Sendable {
  public var keyId: String
  public var teamId: String

  public init(keyId: String, teamId: String) {
    self.keyId = keyId
    self.teamId = teamId
  }

  enum CodingKeys: String, CodingKey {
    case keyId = "key_id"
    case teamId = "team_id"
  }
}

/// Dernier envoi pour cet appareil.
public struct PushOutcome: Codable, Hashable, Sendable {
  public var accepted: Bool
  public var atMs: Int
  /// Raison donnée par Apple (`BadDeviceToken`…) ou par le relais (`BadPermit`…), ou `unreachable`.
  public var reason: String?

  public init(accepted: Bool, atMs: Int, reason: String? = nil) {
    self.accepted = accepted
    self.atMs = atMs
    self.reason = reason
  }

  enum CodingKeys: String, CodingKey {
    case accepted
    case atMs = "at_ms"
    case reason
  }
}

/// Ce que l'utilisateur veut recevoir.
public struct PushPreferences: Codable, Hashable, Sendable {
  /// Activité en direct : Dynamic Island et écran verrouillé.
  public var activity: Bool
  /// Questions et autorisations.
  public var asks: Bool
  /// Un agent a fini.
  public var done: Bool
  /// Un compte a atteint sa limite.
  public var limits: Bool
  /// Capacité `push.when`.
  public var when: PushWhen?

  public init(activity: Bool = true, asks: Bool = true, done: Bool = true, limits: Bool = true, when: PushWhen? = nil) {
    self.activity = activity
    self.asks = asks
    self.done = done
    self.limits = limits
    self.when = when
  }

  enum CodingKeys: String, CodingKey {
    case activity
    case asks
    case done
    case limits
    case when
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    activity = try box.decodeIfPresent(Bool.self, forKey: .activity) ?? true
    asks = try box.decodeIfPresent(Bool.self, forKey: .asks) ?? true
    done = try box.decodeIfPresent(Bool.self, forKey: .done) ?? true
    limits = try box.decodeIfPresent(Bool.self, forKey: .limits) ?? true
    when = try box.decodeIfPresent(PushWhen.self, forKey: .when)
  }
}

/// Relais de l'éditeur de l'app, qui signe à la place d'un serveur sans clé APNs.
public struct PushRelay: Codable, Hashable, Sendable {
  /// Nom d'hôte, joint en HTTPS.
  public var host: String
  /// Accordé par le relais à l'app de cet appareil. Il ne donne droit qu'à des notifications de cette app.
  public var permit: String

  public init(host: String, permit: String) {
    self.host = host
    self.permit = permit
  }
}

/// Son de chaque notification : un fichier livré avec l'app, ou `null` pour une notification muette.
public struct PushSounds: Codable, Hashable, Sendable {
  /// Une question ou une autorisation attend.
  public var asks: String?
  /// Un agent a fini.
  public var done: String?
  /// Un compte a atteint sa limite.
  public var error: String?

  public init(asks: String? = nil, done: String? = nil, error: String? = nil) {
    self.asks = asks
    self.done = done
    self.error = error
  }
}

public struct PushStatus: Codable, Hashable, Sendable {
  /// L'agent connaît le jeton d'une activité affichée par cet appareil.
  public var activity: Bool
  public var key: PushKeyInfo?
  public var last: PushOutcome?
  /// Cet appareil est inscrit.
  public var registered: Bool
  /// Sans clé sur ce serveur, les envois à cet appareil passent par le relais. Capacité `push.relay`.
  public var relay: Bool

  public init(activity: Bool, key: PushKeyInfo? = nil, last: PushOutcome? = nil, registered: Bool, relay: Bool = false) {
    self.activity = activity
    self.key = key
    self.last = last
    self.registered = registered
    self.relay = relay
  }

  enum CodingKeys: String, CodingKey {
    case activity
    case key
    case last
    case registered
    case relay
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    activity = try box.decode(Bool.self, forKey: .activity)
    key = try box.decodeIfPresent(PushKeyInfo.self, forKey: .key)
    last = try box.decodeIfPresent(PushOutcome.self, forKey: .last)
    registered = try box.decode(Bool.self, forKey: .registered)
    relay = try box.decodeIfPresent(Bool.self, forKey: .relay) ?? false
  }
}

/// Quand l'appareil veut être prévenu. Ne plus l'être du tout : `DELETE /v1/push/device`.
public enum PushWhen: String, Codable, Hashable, Sendable, CaseIterable {
  case always
  case running
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct QuestionOption: Codable, Hashable, Sendable {
  public var description: String?
  public var label: String
  /// Aperçu en texte ou en Markdown proposé avec l'option.
  public var preview: String?

  public init(description: String? = nil, label: String, preview: String? = nil) {
    self.description = description
    self.label = label
    self.preview = preview
  }
}

public struct Queue: Codable, Hashable, Sendable {
  public var hold: QueueHold?
  /// Dans l'ordre d'envoi.
  public var items: [QueuedMessage]
  /// Prochain envoi, quand la limite du compte le retient.
  public var resumesAtMs: Int?

  public init(hold: QueueHold? = nil, items: [QueuedMessage], resumesAtMs: Int? = nil) {
    self.hold = hold
    self.items = items
    self.resumesAtMs = resumesAtMs
  }

  enum CodingKeys: String, CodingKey {
    case hold
    case items
    case resumesAtMs = "resumes_at_ms"
  }
}

/// Ce qui retient la demande suivante. Rien, quand l'outil travaille encore.
public enum QueueHold: String, Codable, Hashable, Sendable, CaseIterable {
  case paused
  case limit
  case closed
  case question
  case failed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct QueuedMessage: Codable, Hashable, Sendable, Identifiable {
  public var atMs: Int
  /// Fichiers déposés par `POST /v1/sessions/{id}/files`.
  public var files: [String]
  public var id: String
  /// Images déposées par `POST /v1/sessions/{id}/images`, dans l'ordre.
  public var images: [String]
  /// Demande de reprise écrite par Merja : la retirer annule la reprise.
  public var recap: Bool
  /// Reprend le travail arrêté par la limite du compte. Il n'y en a qu'une, en tête.
  public var resume: Bool
  public var text: String

  public init(atMs: Int, files: [String] = [], id: String, images: [String] = [], recap: Bool = false, resume: Bool = false, text: String) {
    self.atMs = atMs
    self.files = files
    self.id = id
    self.images = images
    self.recap = recap
    self.resume = resume
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case files
    case id
    case images
    case recap
    case resume
    case text
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    atMs = try box.decode(Int.self, forKey: .atMs)
    files = try box.decodeIfPresent([String].self, forKey: .files) ?? []
    id = try box.decode(String.self, forKey: .id)
    images = try box.decodeIfPresent([String].self, forKey: .images) ?? []
    recap = try box.decodeIfPresent(Bool.self, forKey: .recap) ?? false
    resume = try box.decodeIfPresent(Bool.self, forKey: .resume) ?? false
    text = try box.decode(String.self, forKey: .text)
  }
}

/// Limite d'un compte sur une fenêtre de temps.
public struct RateLimit: Codable, Hashable, Sendable {
  public var resetsAtMs: Int?
  public var usedPercent: Double
  /// Durée de la fenêtre : 300 pour cinq heures, 10080 pour sept jours.
  public var windowMinutes: Int

  public init(resetsAtMs: Int? = nil, usedPercent: Double, windowMinutes: Int) {
    self.resetsAtMs = resetsAtMs
    self.usedPercent = usedPercent
    self.windowMinutes = windowMinutes
  }

  enum CodingKeys: String, CodingKey {
    case resetsAtMs = "resets_at_ms"
    case usedPercent = "used_percent"
    case windowMinutes = "window_minutes"
  }
}

public struct RateLimits: Codable, Hashable, Sendable {
  /// Limites générales : au plus une par durée.
  public var limits: [RateLimit]
  /// Rangées à part : les apps reconnaissent les limites générales à leur durée.
  public var modelLimits: [ModelRateLimit]
  /// Heure du plus ancien chiffre présent ici.
  public var observedAtMs: Int
  public var source: UsageSource

  public init(limits: [RateLimit], modelLimits: [ModelRateLimit] = [], observedAtMs: Int, source: UsageSource) {
    self.limits = limits
    self.modelLimits = modelLimits
    self.observedAtMs = observedAtMs
    self.source = source
  }

  enum CodingKeys: String, CodingKey {
    case limits
    case modelLimits = "model_limits"
    case observedAtMs = "observed_at_ms"
    case source
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    limits = try box.decode([RateLimit].self, forKey: .limits)
    modelLimits = try box.decodeIfPresent([ModelRateLimit].self, forKey: .modelLimits) ?? []
    observedAtMs = try box.decode(Int.self, forKey: .observedAtMs)
    source = try box.decode(UsageSource.self, forKey: .source)
  }
}

public struct ReadFile: Codable, Hashable, Sendable {
  public var path: String
  public var stamp: String

  public init(path: String, stamp: String) {
    self.path = path
    self.stamp = stamp
  }
}

public struct Recap: Codable, Hashable, Sendable {
  public var createdAtMs: Int?
  public var source: RecapSource?
  public var state: RecapState
  public var text: String?

  public init(createdAtMs: Int? = nil, source: RecapSource? = nil, state: RecapState, text: String? = nil) {
    self.createdAtMs = createdAtMs
    self.source = source
    self.state = state
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case createdAtMs = "created_at_ms"
    case source
    case state
    case text
  }
}

public enum RecapSource: String, Codable, Hashable, Sendable, CaseIterable {
  case agent
  case merja
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum RecapState: String, Codable, Hashable, Sendable, CaseIterable {
  case none
  case writing
  case ready
  case failed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Copie de travail retirée : `DELETE /v1/projects/{id}/copies`.
public struct RemovedCopy: Codable, Hashable, Sendable {
  /// Branche gardée : ses commits ne sont pas tous ailleurs, ou Merja ne l'a pas créée.
  public var keptBranch: String?

  public init(keptBranch: String? = nil) {
    self.keptBranch = keptBranch
  }

  enum CodingKeys: String, CodingKey {
    case keptBranch = "kept_branch"
  }
}

/// `PATCH /v1/accounts/{id}` : nom affiché d'un compte, celui d'origine compris (capacité `accounts.rename`).
public struct RenameAccount: Codable, Hashable, Sendable {
  public var label: String

  public init(label: String) {
    self.label = label
  }
}

public struct RenameSession: Codable, Hashable, Sendable {
  /// `null` rend à la session son nom et son titre automatiques (capacité `sessions.title`).
  public var name: String?

  public init(name: String? = nil) {
    self.name = name
  }
}

public enum RequestContent: Codable, Hashable, Sendable {
  /// Autorisation d'utiliser un outil. `tool.files` montre la modification proposée.
  case approval(Approval)
  case questions(Questions)
  /// Dossier à approuver avant que l'outil ne démarre. `allow_always` vaut pour les suivants.
  case folder(Folder)
  /// Plan à approuver, en Markdown.
  case plan(Plan)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Approval: Codable, Hashable, Sendable {
    public var choices: [ApprovalChoice]
    public var reason: String?
    public var tool: ChatTool

    public init(choices: [ApprovalChoice], reason: String? = nil, tool: ChatTool) {
      self.choices = choices
      self.reason = reason
      self.tool = tool
    }
  }

  public struct Questions: Codable, Hashable, Sendable {
    public var questions: [ChatQuestion]

    public init(questions: [ChatQuestion]) {
      self.questions = questions
    }
  }

  public struct Folder: Codable, Hashable, Sendable {
    public var choices: [ApprovalChoice]
    public var path: String

    public init(choices: [ApprovalChoice], path: String) {
      self.choices = choices
      self.path = path
    }
  }

  public struct Plan: Codable, Hashable, Sendable {
    public var choices: [ApprovalChoice]
    public var plan: String

    public init(choices: [ApprovalChoice], plan: String) {
      self.choices = choices
      self.plan = plan
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "approval": self = .approval(try Approval(from: decoder))
    case "questions": self = .questions(try Questions(from: decoder))
    case "folder": self = .folder(try Folder(from: decoder))
    case "plan": self = .plan(try Plan(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .approval(let value):
      try box.encode("approval", forKey: .type)
      try value.encode(to: encoder)
    case .questions(let value):
      try box.encode("questions", forKey: .type)
      try value.encode(to: encoder)
    case .folder(let value):
      try box.encode("folder", forKey: .type)
      try value.encode(to: encoder)
    case .plan(let value):
      try box.encode("plan", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public struct RestorePoint: Codable, Hashable, Sendable, Identifiable {
  public var atMs: Int
  public var id: String
  public var kind: PointKind
  /// Début de la demande qui a suivi.
  public var text: String?

  public init(atMs: Int, id: String, kind: PointKind, text: String? = nil) {
    self.atMs = atMs
    self.id = id
    self.kind = kind
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case id
    case kind
    case text
  }
}

/// `POST /v1/sessions/{id}/points/{point}/restore`.
public struct Restored: Codable, Hashable, Sendable {
  public var files: Int
  /// État gardé juste avant : le rétablir annule ce retour.
  public var undo: RestorePoint

  public init(files: Int, undo: RestorePoint) {
    self.files = files
    self.undo = undo
  }
}

/// Avis à publier sur GitHub, au nom du compte connecté.
public struct ReviewPull: Codable, Hashable, Sendable {
  /// Facultatif pour un accord, obligatoire sinon.
  public var body: String
  /// Commit lu.
  public var head: String
  public var verdict: PullVerdict

  public init(body: String = "", head: String, verdict: PullVerdict) {
    self.body = body
    self.head = head
    self.verdict = verdict
  }

  enum CodingKeys: String, CodingKey {
    case body
    case head
    case verdict
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    body = try box.decodeIfPresent(String.self, forKey: .body) ?? ""
    head = try box.decode(String.self, forKey: .head)
    verdict = try box.decode(PullVerdict.self, forKey: .verdict)
  }
}

/// Quand la tâche passe, à l'heure du fuseau de la tâche.
public enum Rhythm: Codable, Hashable, Sendable {
  case once(Once)
  /// Au moins un jour. Tous les jours : les sept.
  case weekly(Weekly)
  /// Un mois plus court passe son dernier jour.
  case monthly(Monthly)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Once: Codable, Hashable, Sendable {
    public var atMs: Int

    public init(atMs: Int) {
      self.atMs = atMs
    }

    enum CodingKeys: String, CodingKey {
      case atMs = "at_ms"
    }
  }

  public struct Weekly: Codable, Hashable, Sendable {
    /// `HH:MM`, sur 24 heures.
    public var at: String
    public var days: [Weekday]

    public init(at: String, days: [Weekday]) {
      self.at = at
      self.days = days
    }
  }

  public struct Monthly: Codable, Hashable, Sendable {
    public var at: String
    /// De 1 à 31.
    public var day: Int

    public init(at: String, day: Int) {
      self.at = at
      self.day = day
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "once": self = .once(try Once(from: decoder))
    case "weekly": self = .weekly(try Weekly(from: decoder))
    case "monthly": self = .monthly(try Monthly(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .once(let value):
      try box.encode("once", forKey: .type)
      try value.encode(to: encoder)
    case .weekly(let value):
      try box.encode("weekly", forKey: .type)
      try value.encode(to: encoder)
    case .monthly(let value):
      try box.encode("monthly", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

/// Dossiers dans lesquels l'agent cherche des projets.
public struct Roots: Codable, Hashable, Sendable {
  public var roots: [String]

  public init(roots: [String]) {
    self.roots = roots
  }
}

public struct Routine: Codable, Hashable, Sendable, Identifiable {
  /// Compte à utiliser. Par défaut, celui de la CLI.
  public var accountId: String?
  /// Travailler dans une copie du projet, toujours la même, plutôt que dans le dossier.
  public var copy: Bool
  public var cwd: String
  public var effort: String?
  public var enabled: Bool
  /// Claude ou Codex.
  public var kind: SessionKind
  /// Modèle et effort demandés à chaque passage, dans les mots de l'outil. Capacité
  /// `sessions.advice`.
  public var model: String?
  public var name: String
  public var rhythm: Rhythm
  /// La demande envoyée à l'outil.
  public var text: String
  /// Fuseau de l'appareil qui l'a réglée, `Europe/Paris`.
  public var timezone: String
  public var createdAtMs: Int
  public var id: String
  /// Absent si la tâche est arrêtée ou n'a plus de passage à venir.
  public var nextAtMs: Int?
  /// Dossier du projet, quand `cwd` est dans une de ses copies.
  public var projectPath: String?
  /// Derniers passages, le plus récent d'abord.
  public var runs: [RoutineRun]

  public init(accountId: String? = nil, copy: Bool = false, cwd: String, effort: String? = nil, enabled: Bool, kind: SessionKind, model: String? = nil, name: String, rhythm: Rhythm, text: String, timezone: String, createdAtMs: Int, id: String, nextAtMs: Int? = nil, projectPath: String? = nil, runs: [RoutineRun]) {
    self.accountId = accountId
    self.copy = copy
    self.cwd = cwd
    self.effort = effort
    self.enabled = enabled
    self.kind = kind
    self.model = model
    self.name = name
    self.rhythm = rhythm
    self.text = text
    self.timezone = timezone
    self.createdAtMs = createdAtMs
    self.id = id
    self.nextAtMs = nextAtMs
    self.projectPath = projectPath
    self.runs = runs
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case copy
    case cwd
    case effort
    case enabled
    case kind
    case model
    case name
    case rhythm
    case text
    case timezone
    case createdAtMs = "created_at_ms"
    case id
    case nextAtMs = "next_at_ms"
    case projectPath = "project_path"
    case runs
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decodeIfPresent(String.self, forKey: .accountId)
    copy = try box.decodeIfPresent(Bool.self, forKey: .copy) ?? false
    cwd = try box.decode(String.self, forKey: .cwd)
    effort = try box.decodeIfPresent(String.self, forKey: .effort)
    enabled = try box.decode(Bool.self, forKey: .enabled)
    kind = try box.decode(SessionKind.self, forKey: .kind)
    model = try box.decodeIfPresent(String.self, forKey: .model)
    name = try box.decode(String.self, forKey: .name)
    rhythm = try box.decode(Rhythm.self, forKey: .rhythm)
    text = try box.decode(String.self, forKey: .text)
    timezone = try box.decode(String.self, forKey: .timezone)
    createdAtMs = try box.decode(Int.self, forKey: .createdAtMs)
    id = try box.decode(String.self, forKey: .id)
    nextAtMs = try box.decodeIfPresent(Int.self, forKey: .nextAtMs)
    projectPath = try box.decodeIfPresent(String.self, forKey: .projectPath)
    runs = try box.decode([RoutineRun].self, forKey: .runs)
  }
}

public enum RoutineOutcome: String, Codable, Hashable, Sendable, CaseIterable {
  case running
  case waiting
  case done
  case failed
  case limited
  case skipped
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Un passage de la tâche.
public struct RoutineRun: Codable, Hashable, Sendable, Identifiable {
  /// Heure prévue, ou celle du lancement à la main.
  public var atMs: Int
  public var endedAtMs: Int?
  public var id: String
  public var outcome: RoutineOutcome
  /// Code stable : celui de l'erreur, `server_off` ou `still_running`.
  public var reason: String?
  /// Session du passage, tant qu'elle existe.
  public var sessionId: String?
  /// Début de la dernière réponse de l'outil.
  public var summary: String?

  public init(atMs: Int, endedAtMs: Int? = nil, id: String, outcome: RoutineOutcome, reason: String? = nil, sessionId: String? = nil, summary: String? = nil) {
    self.atMs = atMs
    self.endedAtMs = endedAtMs
    self.id = id
    self.outcome = outcome
    self.reason = reason
    self.sessionId = sessionId
    self.summary = summary
  }

  enum CodingKeys: String, CodingKey {
    case atMs = "at_ms"
    case endedAtMs = "ended_at_ms"
    case id
    case outcome
    case reason
    case sessionId = "session_id"
    case summary
  }
}

/// Ce que l'utilisateur choisit : `POST /v1/routines` et `PUT /v1/routines/{id}`.
public struct RoutineSettings: Codable, Hashable, Sendable {
  /// Compte à utiliser. Par défaut, celui de la CLI.
  public var accountId: String?
  /// Travailler dans une copie du projet, toujours la même, plutôt que dans le dossier.
  public var copy: Bool
  public var cwd: String
  public var effort: String?
  public var enabled: Bool
  /// Claude ou Codex.
  public var kind: SessionKind
  /// Modèle et effort demandés à chaque passage, dans les mots de l'outil. Capacité
  /// `sessions.advice`.
  public var model: String?
  public var name: String
  public var rhythm: Rhythm
  /// La demande envoyée à l'outil.
  public var text: String
  /// Fuseau de l'appareil qui l'a réglée, `Europe/Paris`.
  public var timezone: String

  public init(accountId: String? = nil, copy: Bool = false, cwd: String, effort: String? = nil, enabled: Bool, kind: SessionKind, model: String? = nil, name: String, rhythm: Rhythm, text: String, timezone: String) {
    self.accountId = accountId
    self.copy = copy
    self.cwd = cwd
    self.effort = effort
    self.enabled = enabled
    self.kind = kind
    self.model = model
    self.name = name
    self.rhythm = rhythm
    self.text = text
    self.timezone = timezone
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case copy
    case cwd
    case effort
    case enabled
    case kind
    case model
    case name
    case rhythm
    case text
    case timezone
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decodeIfPresent(String.self, forKey: .accountId)
    copy = try box.decodeIfPresent(Bool.self, forKey: .copy) ?? false
    cwd = try box.decode(String.self, forKey: .cwd)
    effort = try box.decodeIfPresent(String.self, forKey: .effort)
    enabled = try box.decode(Bool.self, forKey: .enabled)
    kind = try box.decode(SessionKind.self, forKey: .kind)
    model = try box.decodeIfPresent(String.self, forKey: .model)
    name = try box.decode(String.self, forKey: .name)
    rhythm = try box.decode(Rhythm.self, forKey: .rhythm)
    text = try box.decode(String.self, forKey: .text)
    timezone = try box.decode(String.self, forKey: .timezone)
  }
}

/// Fichier déposé pour une session, gardé quelques jours.
public struct SavedFile: Codable, Hashable, Sendable, Identifiable {
  public var id: String
  /// Nom d'origine, nettoyé : celui que l'outil voit.
  public var name: String
  /// En octets.
  public var size: Int
  public var text: FileText?

  public init(id: String, name: String, size: Int, text: FileText? = nil) {
    self.id = id
    self.name = name
    self.size = size
    self.text = text
  }
}

/// Image déposée pour une session, gardée quelques jours.
public struct SavedImage: Codable, Hashable, Sendable, Identifiable {
  /// À citer dans le message.
  public var id: String
  /// Emplacement sur le serveur : collé dans un terminal, il joint l'image.
  public var path: String

  public init(id: String, path: String) {
    self.id = id
    self.path = path
  }
}

public struct SavedPrompt: Codable, Hashable, Sendable, Identifiable {
  public var name: String
  /// Projet où la proposer. Partout, s'il est absent.
  public var projectPath: String?
  public var text: String
  public var createdAtMs: Int
  public var id: String

  public init(name: String, projectPath: String? = nil, text: String, createdAtMs: Int, id: String) {
    self.name = name
    self.projectPath = projectPath
    self.text = text
    self.createdAtMs = createdAtMs
    self.id = id
  }

  enum CodingKeys: String, CodingKey {
    case name
    case projectPath = "project_path"
    case text
    case createdAtMs = "created_at_ms"
    case id
  }
}

public enum Scope: String, Codable, Hashable, Sendable, CaseIterable {
  case user
  case project
  case local
  case plugin
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Écran d'un terminal : `GET /v1/sessions/{id}/screen`.
public struct ScreenText: Codable, Hashable, Sendable {
  /// Application plein écran.
  public var alternate: Bool
  public var cols: Int
  public var cursorVisible: Bool
  /// Compté depuis zéro, à partir de la première ligne de l'écran, historique exclu.
  public var cursorX: Int
  public var cursorY: Int
  /// Lignes d'historique placées avant l'écran, au plus celles demandées par `history`.
  public var history: Int
  /// Avance à chaque sortie du terminal : le même nombre veut dire que rien n'a bougé.
  public var position: Int
  public var rows: Int
  /// Lignes séparées par `\n`, sans les espaces de fin. Avec `colors=true`, elles contiennent les
  /// séquences de couleur et de style ANSI, et aucune autre.
  public var text: String

  public init(alternate: Bool, cols: Int, cursorVisible: Bool, cursorX: Int, cursorY: Int, history: Int, position: Int, rows: Int, text: String) {
    self.alternate = alternate
    self.cols = cols
    self.cursorVisible = cursorVisible
    self.cursorX = cursorX
    self.cursorY = cursorY
    self.history = history
    self.position = position
    self.rows = rows
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case alternate
    case cols
    case cursorVisible = "cursor_visible"
    case cursorX = "cursor_x"
    case cursorY = "cursor_y"
    case history
    case position
    case rows
    case text
  }
}

/// Une phrase trouvée. Les trois morceaux se lisent à la suite ; `matched` est ce qui correspond.
public struct SearchHit: Codable, Hashable, Sendable {
  public var after: String
  public var atMs: Int?
  public var before: String
  public var matched: String
  public var speaker: Speaker

  public init(after: String, atMs: Int? = nil, before: String, matched: String, speaker: Speaker) {
    self.after = after
    self.atMs = atMs
    self.before = before
    self.matched = matched
    self.speaker = speaker
  }

  enum CodingKeys: String, CodingKey {
    case after
    case atMs = "at_ms"
    case before
    case matched
    case speaker
  }
}

/// `GET /v1/search?q=…`. Majuscules et accents ne comptent pas ; tous les mots doivent être présents.
public struct SearchResults: Codable, Hashable, Sendable {
  /// La plus récente d'abord.
  public var conversations: [FoundConversation]
  /// Vrai si la recherche s'est arrêtée avant les conversations les plus anciennes.
  public var partial: Bool

  public init(conversations: [FoundConversation], partial: Bool) {
    self.conversations = conversations
    self.partial = partial
  }
}

/// Message envoyé : `POST /v1/sessions/{id}/chat/messages`.
///
/// Erreur `request_pending` (409) tant qu'une demande attend : le texte y répondrait par accident.
public struct SendMessage: Codable, Hashable, Sendable {
  /// Fichiers déposés par `POST /v1/sessions/{id}/files` : leurs chemins suivent le texte.
  public var files: [String]
  /// Images déposées par `POST /v1/sessions/{id}/images`, dans l'ordre.
  public var images: [String]
  /// Peut être vide si une image ou un fichier est joint.
  public var text: String

  public init(files: [String] = [], images: [String] = [], text: String) {
    self.files = files
    self.images = images
    self.text = text
  }

  enum CodingKeys: String, CodingKey {
    case files
    case images
    case text
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    files = try box.decodeIfPresent([String].self, forKey: .files) ?? []
    images = try box.decodeIfPresent([String].self, forKey: .images) ?? []
    text = try box.decode(String.self, forKey: .text)
  }
}

/// Message reçu sur `/v1/events`.
public enum ServerEvent: Codable, Hashable, Sendable {
  /// Premier message, ou client trop en retard : tout recharger.
  case resync
  case changed(Changed)
  case job(JobBody)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Changed: Codable, Hashable, Sendable, Identifiable {
    /// Cette session n'existe plus.
    public var gone: Bool
    public var id: String?
    public var session: Session?
    public var topic: Topic

    public init(gone: Bool = false, id: String? = nil, session: Session? = nil, topic: Topic) {
      self.gone = gone
      self.id = id
      self.session = session
      self.topic = topic
    }

    enum CodingKeys: String, CodingKey {
      case gone
      case id
      case session
      case topic
    }

    public init(from decoder: any Decoder) throws {
      let box = try decoder.container(keyedBy: CodingKeys.self)
      gone = try box.decodeIfPresent(Bool.self, forKey: .gone) ?? false
      id = try box.decodeIfPresent(String.self, forKey: .id)
      session = try box.decodeIfPresent(Session.self, forKey: .session)
      topic = try box.decode(Topic.self, forKey: .topic)
    }
  }

  public struct JobBody: Codable, Hashable, Sendable {
    public var job: Job

    public init(job: Job) {
      self.job = job
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "resync": self = .resync
    case "changed": self = .changed(try Changed(from: decoder))
    case "job": self = .job(try JobBody(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .resync: try box.encode("resync", forKey: .type)
    case .changed(let value):
      try box.encode("changed", forKey: .type)
      try value.encode(to: encoder)
    case .job(let value):
      try box.encode("job", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public enum ServerMessage: Codable, Hashable, Sendable {
  /// Premier message. `resumed` : la suite exacte arrive, sans instantané.
  case hello(Hello)
  /// La prochaine trame binaire est un instantané : vider le terminal avant de l'écrire.
  case snapshot(Snapshot)
  case resized(Resized)
  /// La session est terminée ou interrompue. Le serveur ferme ensuite la connexion.
  case ended(Ended)
  /// Forme d'un agent plus récent.
  case unknown

  public struct Hello: Codable, Hashable, Sendable {
    public var cols: Int
    /// Change quand la numérotation repart de zéro. À renvoyer avec `since`.
    public var epoch: String
    public var resumed: Bool
    public var rows: Int
    public var sessionId: String

    public init(cols: Int, epoch: String, resumed: Bool, rows: Int, sessionId: String) {
      self.cols = cols
      self.epoch = epoch
      self.resumed = resumed
      self.rows = rows
      self.sessionId = sessionId
    }

    enum CodingKeys: String, CodingKey {
      case cols
      case epoch
      case resumed
      case rows
      case sessionId = "session_id"
    }
  }

  public struct Snapshot: Codable, Hashable, Sendable {
    public var cols: Int
    public var rows: Int

    public init(cols: Int, rows: Int) {
      self.cols = cols
      self.rows = rows
    }
  }

  public struct Resized: Codable, Hashable, Sendable {
    public var cols: Int
    public var rows: Int

    public init(cols: Int, rows: Int) {
      self.cols = cols
      self.rows = rows
    }
  }

  public struct Ended: Codable, Hashable, Sendable {
    public var interrupted: Bool

    public init(interrupted: Bool) {
      self.interrupted = interrupted
    }
  }

  private enum Tag: String, CodingKey { case type }

  public init(from decoder: any Decoder) throws {
    switch try decoder.container(keyedBy: Tag.self).decode(String.self, forKey: .type) {
    case "hello": self = .hello(try Hello(from: decoder))
    case "snapshot": self = .snapshot(try Snapshot(from: decoder))
    case "resized": self = .resized(try Resized(from: decoder))
    case "ended": self = .ended(try Ended(from: decoder))
    default: self = .unknown
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var box = encoder.container(keyedBy: Tag.self)
    switch self {
    case .hello(let value):
      try box.encode("hello", forKey: .type)
      try value.encode(to: encoder)
    case .snapshot(let value):
      try box.encode("snapshot", forKey: .type)
      try value.encode(to: encoder)
    case .resized(let value):
      try box.encode("resized", forKey: .type)
      try value.encode(to: encoder)
    case .ended(let value):
      try box.encode("ended", forKey: .type)
      try value.encode(to: encoder)
    case .unknown: try box.encode("unknown", forKey: .type)
    }
  }
}

public struct ServiceInfo: Codable, Hashable, Sendable {
  /// Vrai si le service survit à la fermeture de toutes les connexions de l'utilisateur.
  public var linger: Bool?
  public var mode: ServiceMode

  public init(linger: Bool? = nil, mode: ServiceMode) {
    self.linger = linger
    self.mode = mode
  }
}

public enum ServiceMode: String, Codable, Hashable, Sendable, CaseIterable {
  case systemd
  case detached
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Session: Codable, Hashable, Sendable, Identifiable {
  public var accountId: String?
  public var agent: LiveAgent?
  /// Sous-agents au travail, et ceux qui viennent de finir. Du plus ancien au plus récent.
  public var agents: [SessionAgent]
  /// Outil du catalogue, pour le genre `assistant`.
  public var assistant: String?
  public var cols: Int
  /// Session dont celle-ci continue le travail.
  public var continues: String?
  /// Identifiant de la conversation, quand il est connu avec certitude.
  public var conversationId: String?
  public var createdAtMs: Int
  public var cwd: String
  /// Effort de raisonnement, lu de la même façon.
  public var effort: String?
  /// Programme au premier plan, d'après tmux.
  public var foreground: String?
  public var id: String
  public var kind: SessionKind
  public var lastActivityMs: Int?
  /// Session qui dirige celle-ci, quand elle fait partie d'une équipe.
  public var lead: String?
  /// Le compte a refusé la dernière demande : sa limite d'utilisation est atteinte.
  public var limited: Bool
  /// Modèle de la dernière réponse d'après l'outil, sinon celui demandé à l'ouverture.
  public var model: String?
  public var name: String
  public var permissionMode: PermissionMode?
  /// Même dossier dans le dépôt principal, quand la session travaille dans une copie du projet.
  public var projectPath: String?
  public var queueHold: QueueHold?
  /// Demandes à la suite, celle qui part comprise.
  public var queued: Int
  /// Une reprise s'écrit ou attend d'être relue. Capacité `sessions.recap`.
  public var recap: Bool
  public var rows: Int
  public var state: SessionState
  /// Peut lancer d'autres agents, chacun dans sa copie du projet.
  public var team: Bool
  /// Tâche en cours, annoncée dans le titre du terminal. Absent si l'utilisateur a choisi le nom
  /// de la session, ou si le titre ne dit rien d'utile (nom de la machine, dossier).
  public var title: String?
  /// L'outil de cette session a rendu la main : il ne reste que le shell. Toujours faux pour une
  /// session `shell`.
  public var toolLeft: Bool
  /// Un changement de sujet attend une décision. Capacité `sessions.topic`.
  public var topic: Bool
  /// Clients reliés en ce moment au terminal.
  public var viewers: Int
  /// Une question ou une autorisation attend l'utilisateur.
  public var waiting: Bool
  public var waitingKind: WaitingKind?
  /// Depuis quand.
  public var waitingSinceMs: Int?
  /// Attentes en cours : la session n'a pas fini.
  public var waits: Int
  /// L'outil travaille ou non, d'après lui-même. Absent quand il ne le dit pas : terminal, outil du
  /// catalogue, session que l'agent vient de retrouver.
  public var working: Bool?

  public init(accountId: String? = nil, agent: LiveAgent? = nil, agents: [SessionAgent] = [], assistant: String? = nil, cols: Int, continues: String? = nil, conversationId: String? = nil, createdAtMs: Int, cwd: String, effort: String? = nil, foreground: String? = nil, id: String, kind: SessionKind, lastActivityMs: Int? = nil, lead: String? = nil, limited: Bool = false, model: String? = nil, name: String, permissionMode: PermissionMode? = nil, projectPath: String? = nil, queueHold: QueueHold? = nil, queued: Int = 0, recap: Bool = false, rows: Int, state: SessionState, team: Bool = false, title: String? = nil, toolLeft: Bool = false, topic: Bool = false, viewers: Int, waiting: Bool = false, waitingKind: WaitingKind? = nil, waitingSinceMs: Int? = nil, waits: Int = 0, working: Bool? = nil) {
    self.accountId = accountId
    self.agent = agent
    self.agents = agents
    self.assistant = assistant
    self.cols = cols
    self.continues = continues
    self.conversationId = conversationId
    self.createdAtMs = createdAtMs
    self.cwd = cwd
    self.effort = effort
    self.foreground = foreground
    self.id = id
    self.kind = kind
    self.lastActivityMs = lastActivityMs
    self.lead = lead
    self.limited = limited
    self.model = model
    self.name = name
    self.permissionMode = permissionMode
    self.projectPath = projectPath
    self.queueHold = queueHold
    self.queued = queued
    self.recap = recap
    self.rows = rows
    self.state = state
    self.team = team
    self.title = title
    self.toolLeft = toolLeft
    self.topic = topic
    self.viewers = viewers
    self.waiting = waiting
    self.waitingKind = waitingKind
    self.waitingSinceMs = waitingSinceMs
    self.waits = waits
    self.working = working
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case agent
    case agents
    case assistant
    case cols
    case continues
    case conversationId = "conversation_id"
    case createdAtMs = "created_at_ms"
    case cwd
    case effort
    case foreground
    case id
    case kind
    case lastActivityMs = "last_activity_ms"
    case lead
    case limited
    case model
    case name
    case permissionMode = "permission_mode"
    case projectPath = "project_path"
    case queueHold = "queue_hold"
    case queued
    case recap
    case rows
    case state
    case team
    case title
    case toolLeft = "tool_left"
    case topic
    case viewers
    case waiting
    case waitingKind = "waiting_kind"
    case waitingSinceMs = "waiting_since_ms"
    case waits
    case working
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decodeIfPresent(String.self, forKey: .accountId)
    agent = try box.decodeIfPresent(LiveAgent.self, forKey: .agent)
    agents = try box.decodeIfPresent([SessionAgent].self, forKey: .agents) ?? []
    assistant = try box.decodeIfPresent(String.self, forKey: .assistant)
    cols = try box.decode(Int.self, forKey: .cols)
    continues = try box.decodeIfPresent(String.self, forKey: .continues)
    conversationId = try box.decodeIfPresent(String.self, forKey: .conversationId)
    createdAtMs = try box.decode(Int.self, forKey: .createdAtMs)
    cwd = try box.decode(String.self, forKey: .cwd)
    effort = try box.decodeIfPresent(String.self, forKey: .effort)
    foreground = try box.decodeIfPresent(String.self, forKey: .foreground)
    id = try box.decode(String.self, forKey: .id)
    kind = try box.decode(SessionKind.self, forKey: .kind)
    lastActivityMs = try box.decodeIfPresent(Int.self, forKey: .lastActivityMs)
    lead = try box.decodeIfPresent(String.self, forKey: .lead)
    limited = try box.decodeIfPresent(Bool.self, forKey: .limited) ?? false
    model = try box.decodeIfPresent(String.self, forKey: .model)
    name = try box.decode(String.self, forKey: .name)
    permissionMode = try box.decodeIfPresent(PermissionMode.self, forKey: .permissionMode)
    projectPath = try box.decodeIfPresent(String.self, forKey: .projectPath)
    queueHold = try box.decodeIfPresent(QueueHold.self, forKey: .queueHold)
    queued = try box.decodeIfPresent(Int.self, forKey: .queued) ?? 0
    recap = try box.decodeIfPresent(Bool.self, forKey: .recap) ?? false
    rows = try box.decode(Int.self, forKey: .rows)
    state = try box.decode(SessionState.self, forKey: .state)
    team = try box.decodeIfPresent(Bool.self, forKey: .team) ?? false
    title = try box.decodeIfPresent(String.self, forKey: .title)
    toolLeft = try box.decodeIfPresent(Bool.self, forKey: .toolLeft) ?? false
    topic = try box.decodeIfPresent(Bool.self, forKey: .topic) ?? false
    viewers = try box.decode(Int.self, forKey: .viewers)
    waiting = try box.decodeIfPresent(Bool.self, forKey: .waiting) ?? false
    waitingKind = try box.decodeIfPresent(WaitingKind.self, forKey: .waitingKind)
    waitingSinceMs = try box.decodeIfPresent(Int.self, forKey: .waitingSinceMs)
    waits = try box.decodeIfPresent(Int.self, forKey: .waits) ?? 0
    working = try box.decodeIfPresent(Bool.self, forKey: .working)
  }
}

/// Sous-agent, tel qu'on le montre sous sa session. Le détail est dans le fil de la conversation.
public struct SessionAgent: Codable, Hashable, Sendable, Identifiable {
  public var endedAtMs: Int?
  public var id: String
  public var kind: String?
  public var startedAtMs: Int?
  public var state: ToolState
  public var title: String?

  public init(endedAtMs: Int? = nil, id: String, kind: String? = nil, startedAtMs: Int? = nil, state: ToolState, title: String? = nil) {
    self.endedAtMs = endedAtMs
    self.id = id
    self.kind = kind
    self.startedAtMs = startedAtMs
    self.state = state
    self.title = title
  }

  enum CodingKeys: String, CodingKey {
    case endedAtMs = "ended_at_ms"
    case id
    case kind
    case startedAtMs = "started_at_ms"
    case state
    case title
  }
}

/// Effort d'une session en cours : `GET /v1/sessions/{id}/effort`.
public struct SessionEffort: Codable, Hashable, Sendable {
  public var cache: CacheEffect
  public var current: String?
  public var levels: [EffortLevel]
  public var scope: EffortScope

  public init(cache: CacheEffect, current: String? = nil, levels: [EffortLevel], scope: EffortScope) {
    self.cache = cache
    self.current = current
    self.levels = levels
    self.scope = scope
  }
}

public enum SessionKind: String, Codable, Hashable, Sendable, CaseIterable {
  case shell
  case claude
  case codex
  case assistant
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum SessionState: String, Codable, Hashable, Sendable, CaseIterable {
  case running
  case interrupted
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Sujet proposé à part. Texte écrit par une IA : à montrer tel quel, sans l'interpréter.
public struct SessionTopic: Codable, Hashable, Sendable {
  public var createdAtMs: Int
  /// La demande à traiter, 8 000 caractères au plus.
  public var request: String
  /// 80 caractères au plus, sur une ligne.
  public var title: String

  public init(createdAtMs: Int, request: String, title: String) {
    self.createdAtMs = createdAtMs
    self.request = request
    self.title = title
  }

  enum CodingKeys: String, CodingKey {
    case createdAtMs = "created_at_ms"
    case request
    case title
  }
}

public struct SessionUsage: Codable, Hashable, Sendable {
  /// Fin de vie du cache de la conversation, d'après sa dernière réponse.
  public var cacheExpiresAtMs: Int?
  /// Tokens que la conversation fait relire à chaque message.
  public var contextTokens: Int?
  /// Part de la fenêtre de contexte occupée, si la CLI la donne.
  public var contextUsedPercent: Double?
  public var conversationId: String
  /// Estimation en dollars faite par la CLI au tarif public.
  public var costUsd: Double?
  public var model: String?
  public var observedAtMs: Int?
  public var sessionId: String
  public var tokens: TokenUsage?

  public init(cacheExpiresAtMs: Int? = nil, contextTokens: Int? = nil, contextUsedPercent: Double? = nil, conversationId: String, costUsd: Double? = nil, model: String? = nil, observedAtMs: Int? = nil, sessionId: String, tokens: TokenUsage? = nil) {
    self.cacheExpiresAtMs = cacheExpiresAtMs
    self.contextTokens = contextTokens
    self.contextUsedPercent = contextUsedPercent
    self.conversationId = conversationId
    self.costUsd = costUsd
    self.model = model
    self.observedAtMs = observedAtMs
    self.sessionId = sessionId
    self.tokens = tokens
  }

  enum CodingKeys: String, CodingKey {
    case cacheExpiresAtMs = "cache_expires_at_ms"
    case contextTokens = "context_tokens"
    case contextUsedPercent = "context_used_percent"
    case conversationId = "conversation_id"
    case costUsd = "cost_usd"
    case model
    case observedAtMs = "observed_at_ms"
    case sessionId = "session_id"
    case tokens
  }
}

/// Ce qui est coupé pour un outil dans un projet, en entier : une liste vide rétablit tout.
/// Vaut pour les sessions ouvertes ou rouvertes ensuite.
public struct SetCuts: Codable, Hashable, Sendable {
  public var accountId: String?
  public var mcp: [String]
  public var skills: [String]
  public var tool: String

  public init(accountId: String? = nil, mcp: [String] = [], skills: [String] = [], tool: String) {
    self.accountId = accountId
    self.mcp = mcp
    self.skills = skills
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case mcp
    case skills
    case tool
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accountId = try box.decodeIfPresent(String.self, forKey: .accountId)
    mcp = try box.decodeIfPresent([String].self, forKey: .mcp) ?? []
    skills = try box.decodeIfPresent([String].self, forKey: .skills) ?? []
    tool = try box.decode(String.self, forKey: .tool)
  }
}

/// `POST /v1/sessions/{id}/effort`. Refus : `effort_unavailable`, `invalid_effort`, `session_busy`,
/// `effort_needs_default`, `effort_unchanged_screen`.
public struct SetEffort: Codable, Hashable, Sendable {
  /// Accord pour que ce niveau devienne le réglage par défaut de l'outil.
  public var asDefault: Bool
  public var level: String

  public init(asDefault: Bool = false, level: String) {
    self.asDefault = asDefault
    self.level = level
  }

  enum CodingKeys: String, CodingKey {
    case asDefault = "as_default"
    case level
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    asDefault = try box.decodeIfPresent(Bool.self, forKey: .asDefault) ?? false
    level = try box.decode(String.self, forKey: .level)
  }
}

public struct SetQueue: Codable, Hashable, Sendable {
  public var paused: Bool

  public init(paused: Bool) {
    self.paused = paused
  }
}

public struct SetVoice: Codable, Hashable, Sendable {
  /// Absente : garder celle déjà enregistrée pour ce même service.
  public var key: String?
  public var language: String?
  public var model: String?
  public var service: VoiceService
  /// Pour `own` seulement, vue depuis le serveur : `http://127.0.0.1:8080`.
  public var url: String?

  public init(key: String? = nil, language: String? = nil, model: String? = nil, service: VoiceService, url: String? = nil) {
    self.key = key
    self.language = language
    self.model = model
    self.service = service
    self.url = url
  }
}

/// Port ouvert sur le serveur par un programme de l'utilisateur lancé dans un projet, et qui répond en
/// HTTP : l'app en développement d'un dépôt ou d'un de ses worktrees.
public struct Site: Codable, Hashable, Sendable {
  /// Branche de ce dossier. `None` hors de Git ou détaché.
  public var branch: String?
  /// Racine du projet ou du worktree où il a été lancé.
  public var folder: String
  /// Adresse à joindre depuis le serveur lui-même : `127.0.0.1` ou `::1`.
  public var host: String
  /// Vrai si l'accueil est une page. Sinon, sans doute une API.
  public var page: Bool
  public var port: Int
  /// Programme qui écoute, par exemple `node`.
  public var program: String
  public var projectId: String

  public init(branch: String? = nil, folder: String, host: String, page: Bool, port: Int, program: String, projectId: String) {
    self.branch = branch
    self.folder = folder
    self.host = host
    self.page = page
    self.port = port
    self.program = program
    self.projectId = projectId
  }

  enum CodingKeys: String, CodingKey {
    case branch
    case folder
    case host
    case page
    case port
    case program
    case projectId = "project_id"
  }
}

public struct Skill: Codable, Hashable, Sendable {
  public var accountId: String?
  public var description: String?
  public var name: String
  public var path: String
  public var projectPath: String?
  public var scope: Scope
  public var tool: ToolId

  public init(accountId: String? = nil, description: String? = nil, name: String, path: String, projectPath: String? = nil, scope: Scope, tool: ToolId) {
    self.accountId = accountId
    self.description = description
    self.name = name
    self.path = path
    self.projectPath = projectPath
    self.scope = scope
    self.tool = tool
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case description
    case name
    case path
    case projectPath = "project_path"
    case scope
    case tool
  }
}

public struct SkillFile: Codable, Hashable, Sendable {
  public var path: String
  /// Programme que l'agent pourrait lancer.
  public var program: Bool
  public var sizeBytes: Int

  public init(path: String, program: Bool, sizeBytes: Int) {
    self.path = path
    self.program = program
    self.sizeBytes = sizeBytes
  }

  enum CodingKeys: String, CodingKey {
    case path
    case program
    case sizeBytes = "size_bytes"
  }
}

/// Tout ce qui serait installé.
public struct SkillPreview: Codable, Hashable, Sendable {
  public var commit: String
  /// `SKILL.md` en entier, ou son début.
  public var content: String
  public var description: String?
  public var files: [SkillFile]
  /// Licence reconnue, `null` si aucune ne l'est.
  public var license: String?
  /// Nom du dossier à créer.
  public var name: String
  public var path: String
  public var source: String
  public var tree: String
  public var truncated: Bool
  public var warnings: [SkillWarning]

  public init(commit: String, content: String, description: String? = nil, files: [SkillFile], license: String? = nil, name: String, path: String, source: String, tree: String, truncated: Bool, warnings: [SkillWarning]) {
    self.commit = commit
    self.content = content
    self.description = description
    self.files = files
    self.license = license
    self.name = name
    self.path = path
    self.source = source
    self.tree = tree
    self.truncated = truncated
    self.warnings = warnings
  }
}

/// Ce qu'il faut savoir avant d'accepter une skill.
public enum SkillWarning: String, Codable, Hashable, Sendable, CaseIterable {
  case programs
  case runsOnLoad = "runs_on_load"
  case skipsPermission = "skips_permission"
  case hooks
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Skills: Codable, Hashable, Sendable {
  public var problems: [ConfigProblem]
  public var skills: [Skill]

  public init(problems: [ConfigProblem], skills: [Skill]) {
    self.problems = problems
    self.skills = skills
  }
}

public enum Speaker: String, Codable, Hashable, Sendable, CaseIterable {
  case user
  case assistant
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Confie un ticket à un agent, dans une copie du projet : `POST /v1/projects/{id}/issues/{number}/start`.
/// Il ouvre la pull request ; personne d'autre que l'utilisateur ne la fusionne.
public struct StartIssue: Codable, Hashable, Sendable {
  public var accountId: String?
  public var effort: String?
  /// Claude ou Codex.
  public var kind: SessionKind
  /// Modèle et effort, dans les mots de l'outil. Capacité `sessions.advice`.
  public var model: String?
  /// Consignes ajoutées par l'utilisateur.
  public var note: String?

  public init(accountId: String? = nil, effort: String? = nil, kind: SessionKind, model: String? = nil, note: String? = nil) {
    self.accountId = accountId
    self.effort = effort
    self.kind = kind
    self.model = model
    self.note = note
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case effort
    case kind
    case model
    case note
  }
}

/// Continuer une conversation avec un autre compte du même outil : `POST /v1/sessions/{id}/account`.
public struct SwitchAccount: Codable, Hashable, Sendable {
  public var accountId: String

  public init(accountId: String) {
    self.accountId = accountId
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
  }
}

public enum TaskState: String, Codable, Hashable, Sendable, CaseIterable {
  case pending
  case active
  case done
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Ticket: Codable, Hashable, Sendable {
  public var assignees: [String]
  public var author: String?
  public var comments: Int?
  public var createdAtMs: Int?
  public var labels: [IssueLabel]
  /// Confié au compte connecté.
  public var mine: Bool
  public var number: Int
  /// Pull requests ouvertes qui le fermeraient.
  public var pulls: [Int]
  /// Session que Merja a ouverte pour lui, tant qu'elle existe.
  public var sessionId: String?
  public var title: String
  public var updatedAtMs: Int?
  public var url: String

  public init(assignees: [String], author: String? = nil, comments: Int? = nil, createdAtMs: Int? = nil, labels: [IssueLabel], mine: Bool, number: Int, pulls: [Int], sessionId: String? = nil, title: String, updatedAtMs: Int? = nil, url: String) {
    self.assignees = assignees
    self.author = author
    self.comments = comments
    self.createdAtMs = createdAtMs
    self.labels = labels
    self.mine = mine
    self.number = number
    self.pulls = pulls
    self.sessionId = sessionId
    self.title = title
    self.updatedAtMs = updatedAtMs
    self.url = url
  }

  enum CodingKeys: String, CodingKey {
    case assignees
    case author
    case comments
    case createdAtMs = "created_at_ms"
    case labels
    case mine
    case number
    case pulls
    case sessionId = "session_id"
    case title
    case updatedAtMs = "updated_at_ms"
    case url
  }
}

public struct TmuxInfo: Codable, Hashable, Sendable {
  /// Vrai si Merja utilise son propre binaire tmux.
  public var bundled: Bool
  public var running: Bool
  public var version: String?

  public init(bundled: Bool, running: Bool, version: String? = nil) {
    self.bundled = bundled
    self.running = running
    self.version = version
  }
}

public struct TokenUsage: Codable, Hashable, Sendable {
  public var cacheRead: Int
  public var cacheWrite: Int
  /// Jetons d'entrée hors cache.
  public var input: Int
  public var output: Int

  public init(cacheRead: Int, cacheWrite: Int, input: Int, output: Int) {
    self.cacheRead = cacheRead
    self.cacheWrite = cacheWrite
    self.input = input
    self.output = output
  }

  enum CodingKeys: String, CodingKey {
    case cacheRead = "cache_read"
    case cacheWrite = "cache_write"
    case input
    case output
  }
}

public struct Tool: Codable, Hashable, Sendable, Identifiable {
  public var id: ToolId
  /// Commande qui serait exécutée pour l'installation.
  public var installCommand: String
  public var installed: Bool
  /// Dernière version publiée. `null` si elle n'a pas pu être vérifiée.
  public var latestVersion: String?
  public var method: InstallMethod?
  public var name: String
  /// Autres copies trouvées, que Merja n'utilise pas.
  public var otherPaths: [String]
  public var path: String?
  public var updateAvailable: Bool?
  /// Commande qui serait exécutée pour la mise à jour.
  public var updateCommand: String?
  public var version: String?

  public init(id: ToolId, installCommand: String, installed: Bool, latestVersion: String? = nil, method: InstallMethod? = nil, name: String, otherPaths: [String], path: String? = nil, updateAvailable: Bool? = nil, updateCommand: String? = nil, version: String? = nil) {
    self.id = id
    self.installCommand = installCommand
    self.installed = installed
    self.latestVersion = latestVersion
    self.method = method
    self.name = name
    self.otherPaths = otherPaths
    self.path = path
    self.updateAvailable = updateAvailable
    self.updateCommand = updateCommand
    self.version = version
  }

  enum CodingKeys: String, CodingKey {
    case id
    case installCommand = "install_command"
    case installed
    case latestVersion = "latest_version"
    case method
    case name
    case otherPaths = "other_paths"
    case path
    case updateAvailable = "update_available"
    case updateCommand = "update_command"
    case version
  }
}

/// Ce que fait un outil, pour choisir son icône et sa phrase.
public enum ToolAction: String, Codable, Hashable, Sendable, CaseIterable {
  case command
  case read
  case edit
  case search
  case web
  case agent
  case tasks
  case question
  case plan
  case mcp
  case other
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// CLI d'agent IA prise en charge.
public enum ToolId: String, Codable, Hashable, Sendable, CaseIterable {
  case claude
  case codex
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum ToolState: String, Codable, Hashable, Sendable, CaseIterable {
  case running
  case done
  case failed
  case denied
  case stopped
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct ToolUsage: Codable, Hashable, Sendable {
  public var tokens: TokenUsage
  public var tool: ToolId

  public init(tokens: TokenUsage, tool: ToolId) {
    self.tokens = tokens
    self.tool = tool
  }
}

/// Sujet dont l'état a changé : le client recharge la ressource correspondante.
public enum Topic: String, Codable, Hashable, Sendable, CaseIterable {
  case sessions
  case projects
  case tools
  case accounts
  case usage
  case chat
  case devices
  case update
  case mcp
  case routines
  case prompts
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum TopicAction: String, Codable, Hashable, Sendable, CaseIterable {
  case open
  case stay
  case close
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct TopicOutcome: Codable, Hashable, Sendable {
  public var session: Session?

  public init(session: Session? = nil) {
    self.session = session
  }
}

public struct TopicState: Codable, Hashable, Sendable {
  public var topic: SessionTopic?

  public init(topic: SessionTopic? = nil) {
    self.topic = topic
  }
}

public struct Transcript: Codable, Hashable, Sendable {
  /// Vide si rien n'a été dit.
  public var text: String

  public init(text: String) {
    self.text = text
  }
}

/// Approbation des dossiers ouverts depuis Merja : `GET` et `PUT /v1/folders/trust`.
public struct TrustFolders: Codable, Hashable, Sendable {
  /// Répondre oui à la place de l'utilisateur quand un outil demande s'il peut travailler dans un
  /// dossier. Les fichiers d'un dossier approuvé peuvent lancer du code.
  public var enabled: Bool

  public init(enabled: Bool) {
    self.enabled = enabled
  }
}

public struct UnsavedFile: Codable, Hashable, Sendable {
  public var added: Int
  /// Morceaux au format unifié (`@@ … @@`, puis ` `, `+`, `-`), sans en-tête de fichier.
  public var patch: String
  /// Relatif au dossier de la session quand le fichier s'y trouve.
  public var path: String
  public var removed: Int
  public var truncated: Bool
  public var change: ChangeKind
  /// Ancien chemin d'un fichier renommé.
  public var from: String?
  /// Change avec le contenu. À rendre dans `CommitChanges`, pour n'enregistrer que ce qui a été lu.
  public var stamp: String

  public init(added: Int, patch: String, path: String, removed: Int, truncated: Bool, change: ChangeKind, from: String? = nil, stamp: String) {
    self.added = added
    self.patch = patch
    self.path = path
    self.removed = removed
    self.truncated = truncated
    self.change = change
    self.from = from
    self.stamp = stamp
  }
}

public enum UpdatePhase: String, Codable, Hashable, Sendable, CaseIterable {
  case idle
  case restarting
  case succeeded
  case rolledBack = "rolled_back"
  case failed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct UpdateStatus: Codable, Hashable, Sendable {
  public var from: String?
  public var phase: UpdatePhase
  /// Raison du retour à l'ancienne version.
  public var reason: String?
  public var to: String?
  public var updatedAtMs: Int?

  public init(from: String? = nil, phase: UpdatePhase, reason: String? = nil, to: String? = nil, updatedAtMs: Int? = nil) {
    self.from = from
    self.phase = phase
    self.reason = reason
    self.to = to
    self.updatedAtMs = updatedAtMs
  }

  enum CodingKeys: String, CodingKey {
    case from
    case phase
    case reason
    case to
    case updatedAtMs = "updated_at_ms"
  }
}

public struct Usage: Codable, Hashable, Sendable {
  public var accounts: [AccountUsage]
  /// Nombre de jours couverts par les totaux.
  public var days: Int
  /// Vrai tant que la première lecture des journaux n'est pas terminée.
  public var indexing: Bool
  /// Du plus gros au plus petit.
  public var projects: [ProjectUsage]
  public var sessions: [SessionUsage]

  public init(accounts: [AccountUsage], days: Int, indexing: Bool, projects: [ProjectUsage] = [], sessions: [SessionUsage]) {
    self.accounts = accounts
    self.days = days
    self.indexing = indexing
    self.projects = projects
    self.sessions = sessions
  }

  enum CodingKeys: String, CodingKey {
    case accounts
    case days
    case indexing
    case projects
    case sessions
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    accounts = try box.decode([AccountUsage].self, forKey: .accounts)
    days = try box.decode(Int.self, forKey: .days)
    indexing = try box.decode(Bool.self, forKey: .indexing)
    projects = try box.decodeIfPresent([ProjectUsage].self, forKey: .projects) ?? []
    sessions = try box.decode([SessionUsage].self, forKey: .sessions)
  }
}

public enum UsageSource: String, Codable, Hashable, Sendable, CaseIterable {
  case transcript
  case statusline
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Service choisi. Sa clé ne se relit jamais.
public struct Voice: Codable, Hashable, Sendable {
  public var hasKey: Bool
  /// Langue parlée, sur deux lettres. Absente : le service la devine.
  public var language: String?
  public var model: String?
  public var service: VoiceService
  /// Adresse complète appelée par l'agent.
  public var url: String

  public init(hasKey: Bool, language: String? = nil, model: String? = nil, service: VoiceService, url: String) {
    self.hasKey = hasKey
    self.language = language
    self.model = model
    self.service = service
    self.url = url
  }

  enum CodingKeys: String, CodingKey {
    case hasKey = "has_key"
    case language
    case model
    case service
    case url
  }
}

public enum VoiceService: String, Codable, Hashable, Sendable, CaseIterable {
  case openai
  case groq
  case wispr
  case own
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct VoiceStatus: Codable, Hashable, Sendable {
  public var voice: Voice?

  public init(voice: Voice? = nil) {
    self.voice = voice
  }
}

public struct Wait: Codable, Hashable, Sendable, Identifiable {
  public var createdAtMs: Int
  public var event: WaitEvent
  public var id: String
  public var note: String?
  /// À montrer : numéro de la PR, port, nom de la session ou commande.
  public var target: String
  /// Échéance.
  public var untilMs: Int

  public init(createdAtMs: Int, event: WaitEvent, id: String, note: String? = nil, target: String, untilMs: Int) {
    self.createdAtMs = createdAtMs
    self.event = event
    self.id = id
    self.note = note
    self.target = target
    self.untilMs = untilMs
  }

  enum CodingKeys: String, CodingKey {
    case createdAtMs = "created_at_ms"
    case event
    case id
    case note
    case target
    case untilMs = "until_ms"
  }
}

/// Une attente enregistrée, ou son résultat si c'était déjà fait.
public struct WaitAnswer: Codable, Hashable, Sendable {
  public var result: String?
  public var wait: Wait?

  public init(result: String? = nil, wait: Wait? = nil) {
    self.result = result
    self.wait = wait
  }
}

public enum WaitEvent: String, Codable, Hashable, Sendable, CaseIterable {
  case checks
  case port
  case session
  case command
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// Ce que l'outil attend de l'utilisateur.
public enum WaitingKind: String, Codable, Hashable, Sendable, CaseIterable {
  case question
  case permission
  case startup
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Waits: Codable, Hashable, Sendable {
  /// De la plus ancienne à la plus récente.
  public var items: [Wait]

  public init(items: [Wait]) {
    self.items = items
  }
}

public enum Weekday: String, Codable, Hashable, Sendable, CaseIterable {
  case monday
  case tuesday
  case wednesday
  case thursday
  case friday
  case saturday
  case sunday
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct Weight: Codable, Hashable, Sendable {
  public var accountId: String?
  public var first: FirstReply?
  public var measuredAtMs: Int?
  public var parts: [WeightPart]
  /// Sessions de ce projet relues pour `used`, sur 30 jours.
  public var sessions: Int?
  public var state: WeightState
  /// `claude`, `codex`, ou un outil du catalogue.
  public var tool: String
  public var total: WeightAmount?

  public init(accountId: String? = nil, first: FirstReply? = nil, measuredAtMs: Int? = nil, parts: [WeightPart], sessions: Int? = nil, state: WeightState, tool: String, total: WeightAmount? = nil) {
    self.accountId = accountId
    self.first = first
    self.measuredAtMs = measuredAtMs
    self.parts = parts
    self.sessions = sessions
    self.state = state
    self.tool = tool
    self.total = total
  }

  enum CodingKeys: String, CodingKey {
    case accountId = "account_id"
    case first
    case measuredAtMs = "measured_at_ms"
    case parts
    case sessions
    case state
    case tool
    case total
  }
}

public enum WeightAdvice: String, Codable, Hashable, Sendable, CaseIterable {
  case neverUsed = "never_used"
  case duplicate
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct WeightAmount: Codable, Hashable, Sendable {
  public var source: WeightSource
  public var tokens: Int

  public init(source: WeightSource, tokens: Int) {
    self.source = source
    self.tokens = tokens
  }
}

public struct WeightItem: Codable, Hashable, Sendable {
  public var advice: WeightAdvice?
  public var amount: WeightAmount?
  public var canCut: Bool
  public var name: String
  /// Coupé pour ce projet. `amount` est alors le dernier poids connu.
  public var off: Bool
  public var path: String?
  /// Sessions de ce projet qui s'en sont servies, parmi `sessions`. `null` : inconnu.
  public var used: Int?

  public init(advice: WeightAdvice? = nil, amount: WeightAmount? = nil, canCut: Bool, name: String, off: Bool, path: String? = nil, used: Int? = nil) {
    self.advice = advice
    self.amount = amount
    self.canCut = canCut
    self.name = name
    self.off = off
    self.path = path
    self.used = used
  }

  enum CodingKeys: String, CodingKey {
    case advice
    case amount
    case canCut = "can_cut"
    case name
    case off
    case path
    case used
  }
}

public enum WeightKind: String, Codable, Hashable, Sendable, CaseIterable {
  case system
  case tools
  case instructions
  case skills
  case mcp
  case other
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct WeightPart: Codable, Hashable, Sendable {
  public var amount: WeightAmount?
  /// Du plus lourd au plus léger.
  public var items: [WeightItem]
  public var kind: WeightKind

  public init(amount: WeightAmount? = nil, items: [WeightItem], kind: WeightKind) {
    self.amount = amount
    self.items = items
    self.kind = kind
  }
}

public enum WeightSource: String, Codable, Hashable, Sendable, CaseIterable {
  case measured
  case estimated
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public enum WeightState: String, Codable, Hashable, Sendable, CaseIterable {
  case ready
  case measuring
  case missing
  case needsSession = "needs_session"
  case unavailable
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

public struct WorkingProcess: Codable, Hashable, Sendable {
  public var name: String
  public var pid: Int

  public init(name: String, pid: Int) {
    self.name = name
    self.pid = pid
  }
}

public struct Worktree: Codable, Hashable, Sendable {
  public var branch: String?
  public var head: String?
  public var main: Bool
  public var path: String

  public init(branch: String? = nil, head: String? = nil, main: Bool, path: String) {
    self.branch = branch
    self.head = head
    self.main = main
    self.path = path
  }
}

public struct WorktreeDetail: Codable, Hashable, Sendable {
  public var branch: String?
  public var head: String?
  public var main: Bool
  public var path: String
  /// Fichiers pas encore enregistrés. `null` si Git n'a pas pu le dire.
  public var changes: Int?
  public var lastActivityMs: Int?
  public var locked: Bool
  /// Son dossier a disparu.
  public var missing: Bool
  public var name: String?
  public var note: String?
  /// Sa branche a été créée par Merja.
  public var ours: Bool
  /// Processus dont le dossier courant est dans ce worktree.
  public var processes: [WorkingProcess]
  public var pull: WorktreePull?
  /// Sessions dont le dossier est dans ce worktree.
  public var sessions: [String]

  public init(branch: String? = nil, head: String? = nil, main: Bool, path: String, changes: Int? = nil, lastActivityMs: Int? = nil, locked: Bool = false, missing: Bool = false, name: String? = nil, note: String? = nil, ours: Bool = false, processes: [WorkingProcess] = [], pull: WorktreePull? = nil, sessions: [String] = []) {
    self.branch = branch
    self.head = head
    self.main = main
    self.path = path
    self.changes = changes
    self.lastActivityMs = lastActivityMs
    self.locked = locked
    self.missing = missing
    self.name = name
    self.note = note
    self.ours = ours
    self.processes = processes
    self.pull = pull
    self.sessions = sessions
  }

  enum CodingKeys: String, CodingKey {
    case branch
    case head
    case main
    case path
    case changes
    case lastActivityMs = "last_activity_ms"
    case locked
    case missing
    case name
    case note
    case ours
    case processes
    case pull
    case sessions
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    branch = try box.decodeIfPresent(String.self, forKey: .branch)
    head = try box.decodeIfPresent(String.self, forKey: .head)
    main = try box.decode(Bool.self, forKey: .main)
    path = try box.decode(String.self, forKey: .path)
    changes = try box.decodeIfPresent(Int.self, forKey: .changes)
    lastActivityMs = try box.decodeIfPresent(Int.self, forKey: .lastActivityMs)
    locked = try box.decodeIfPresent(Bool.self, forKey: .locked) ?? false
    missing = try box.decodeIfPresent(Bool.self, forKey: .missing) ?? false
    name = try box.decodeIfPresent(String.self, forKey: .name)
    note = try box.decodeIfPresent(String.self, forKey: .note)
    ours = try box.decodeIfPresent(Bool.self, forKey: .ours) ?? false
    processes = try box.decodeIfPresent([WorkingProcess].self, forKey: .processes) ?? []
    pull = try box.decodeIfPresent(WorktreePull.self, forKey: .pull)
    sessions = try box.decodeIfPresent([String].self, forKey: .sessions) ?? []
  }
}

/// `PUT /v1/projects/{id}/worktrees/label` : remplace les deux, `null` ou vide efface.
public struct WorktreeLabel: Codable, Hashable, Sendable {
  public var name: String?
  public var note: String?

  public init(name: String? = nil, note: String? = nil) {
    self.name = name
    self.note = note
  }
}

/// La pull request la plus récente de la branche, même fusionnée ou fermée.
public struct WorktreePull: Codable, Hashable, Sendable {
  public var number: Int
  public var state: WorktreePullState
  public var title: String
  public var url: String

  public init(number: Int, state: WorktreePullState, title: String, url: String) {
    self.number = number
    self.state = state
    self.title = title
    self.url = url
  }
}

public enum WorktreePullState: String, Codable, Hashable, Sendable, CaseIterable {
  case open
  case draft
  case merged
  case closed
  /// Valeur d'un agent plus récent.
  case unknown

  public init(from decoder: any Decoder) throws {
    self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
  }
}

/// `GET /v1/projects/{id}/worktrees` : capacité `projects.worktrees`.
public struct Worktrees: Codable, Hashable, Sendable {
  /// Faux si GitHub n'a pas pu être interrogé : un `pull` absent ne prouve alors rien.
  public var pullsKnown: Bool
  public var worktrees: [WorktreeDetail]

  public init(pullsKnown: Bool = false, worktrees: [WorktreeDetail]) {
    self.pullsKnown = pullsKnown
    self.worktrees = worktrees
  }

  enum CodingKeys: String, CodingKey {
    case pullsKnown = "pulls_known"
    case worktrees
  }

  public init(from decoder: any Decoder) throws {
    let box = try decoder.container(keyedBy: CodingKeys.self)
    pullsKnown = try box.decodeIfPresent(Bool.self, forKey: .pullsKnown) ?? false
    worktrees = try box.decode([WorktreeDetail].self, forKey: .worktrees)
  }
}
