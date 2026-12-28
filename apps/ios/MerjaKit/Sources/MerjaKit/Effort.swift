/// La « réflexion de l'IA » : les mots qui la disent et ce qu'on envoie à l'agent.
public enum Effort {
  public static let title = "Réflexion de l’IA"
  public static let cacheLost = "Changer maintenant fait relire toute la conversation."
  public static let becomesDefault = "Vibe gardera aussi ce niveau pour vos prochaines sessions."
  public static let reopened = "Vibe reprend une conversation avec votre réglage enregistré."

  /// Comme l'agent : la place d'un nom d'outil. `Session.effort` n'en dit pas plus.
  public static func step(of level: String) -> EffortStep? {
    switch level {
    case "off", "none": .off
    case "low": .light
    case "medium": .medium
    case "high": .strong
    case "xhigh": .stronger
    case "max": .max
    default: nil
    }
  }

  public static func plainName(_ step: EffortStep?) -> String? {
    switch step {
    case .off: "Sans réflexion"
    case .light: "Léger"
    case .medium: "Moyen"
    case .strong: "Poussé"
    case .stronger: "Très poussé"
    case .max: "Maximal"
    case .unknown, nil: nil
    }
  }

  /// « Moyen (medium) » ; le vrai nom seul quand sa place est inconnue.
  public static func name(_ level: String, step: EffortStep? = nil) -> String {
    guard let plain = plainName(step ?? self.step(of: level)) else { return level }
    return "\(plain) (\(level))"
  }

  public static func words(_ reason: AdviceReason) -> String? {
    switch reason {
    case .smallChange: "un petit changement"
    case .draft: "un brouillon"
    case .question: "une question courte"
    case .feature: "une fonction bien définie"
    case .bug: "un bug à comprendre"
    case .edgeCases: "des cas limites à vérifier"
    case .refactor: "du code à réorganiser"
    case .tests: "des tests à écrire"
    case .design: "une architecture à choisir"
    case .security: "une question de sécurité"
    case .performance: "une lenteur à trouver"
    case .large: "plusieurs parties à la fois"
    case .unknown: nil
    }
  }

  /// La phrase d'un niveau touché, la même que sur le Mac.
  static func phrase(_ step: EffortStep?) -> String {
    switch step {
    case .off: "répond directement, au moindre coût"
    case .light: "rapide et économe"
    case .medium: "équilibré pour le travail courant"
    case .strong: "prend le temps de vérifier"
    case .stronger: "plus lent, consomme davantage"
    case .max: "le plus lent et le plus gourmand"
    case .unknown, nil: "le niveau choisi"
    }
  }
}

extension LaunchEffort {
  private func step(_ level: String) -> EffortStep? { levels.first { $0.id == level }?.step }
  private func plain(_ level: String) -> String { Effort.plainName(step(level)) ?? level }
  /// Un niveau touché que ce modèle n'a pas ne compte plus.
  public func kept(_ touched: String?) -> String? { touched.flatMap { wanted in levels.contains { $0.id == wanted } ? wanted : nil } }

  /// Le réglage enregistré reste choisi : le conseil ne l'est que si rien n'est enregistré.
  public func selected(touched: String?) -> String? { kept(touched) ?? saved ?? advice?.level ?? chosen.level }

  /// `nil` : l'outil applique de lui-même son réglage.
  public func sent(touched: String?) -> String? { kept(touched) ?? (chosen.from == .advice ? chosen.level : nil) }

  /// Le conseil à proposer à côté d'un réglage enregistré différent.
  public func offered(touched: String?) -> EffortAdvice? {
    guard kept(touched) == nil, let saved, let advice, advice.level != saved else { return nil }
    return advice
  }

  public func line(touched: String?, tool: String) -> String {
    if let level = kept(touched) { return "\(plain(level)) : \(Effort.phrase(step(level)))." }
    if let advice = offered(touched: nil) {
      return "Votre réglage. Merja conseillerait \(plain(advice.level))\(Effort.words(advice.reason).map { " : \($0)" } ?? "")."
    }
    if saved != nil { return "Votre réglage dans \(tool)." }
    if let advice { return "\(plain(advice.level))\(Effort.words(advice.reason).map { " : \($0)" } ?? "")." }
    return "Le niveau habituel de ce modèle."
  }
}

/// Ce qui a été choisi pour une session à ouvrir, et la dernière réponse de l'agent, gardée pendant
/// qu'il relit.
public struct LaunchPick: Equatable, Sendable {
  public private(set) var options: LaunchOptions?
  /// Ce à quoi la réponse répond, sans la demande.
  private var answered: LaunchRequest?
  /// Le nom du modèle pris quand on n'en choisit pas.
  public private(set) var usual: String?
  /// Modèle choisi dans le menu. Les niveaux sont les siens : le choix touché ne vaut plus.
  public var model: String? {
    didSet { if model != oldValue { touched = nil } }
  }
  /// Niveau touché : il ne change plus avec le texte.
  public var touched: String?

  public init(model: String? = nil, touched: String? = nil) {
    self.model = model
    self.touched = touched
  }

  public func request(kind: SessionKind, assistant: String? = nil, account: String?, folder: String?, text: String) -> LaunchRequest {
    let written = text.trimmingCharacters(in: .whitespacesAndNewlines)
    return LaunchRequest(accountId: account, assistant: assistant, cwd: folder, kind: kind, model: model, text: written.isEmpty ? nil : written)
  }

  private func subject(_ request: LaunchRequest) -> LaunchRequest {
    var subject = request
    subject.text = nil
    return subject
  }

  public mutating func read(_ options: LaunchOptions, for request: LaunchRequest) {
    self.options = options
    answered = subject(request)
    if request.model == nil { usual = options.models.first { $0.id == options.model }?.name ?? options.model }
  }

  /// Le niveau à joindre à l'ouverture. Une réponse lue pour autre chose ne dit rien de celle-ci.
  public func effort(for request: LaunchRequest) -> String? {
    guard answered == subject(request), let effort = options?.effort else { return touched }
    return effort.sent(touched: touched)
  }
}
