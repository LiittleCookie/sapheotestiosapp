/** Textes du réglage « Réflexion de l’IA », appelé effort dans les outils. */
export const effort = {
  title: "Réflexion de l’IA",
  names: {
    off: "Sans réflexion",
    light: "Léger",
    medium: "Moyen",
    strong: "Poussé",
    stronger: "Très poussé",
    max: "Maximal",
  },
  phrases: {
    off: "répond directement, au moindre coût",
    light: "rapide et économe",
    medium: "équilibré pour le travail courant",
    strong: "prend le temps de vérifier",
    stronger: "plus lent, consomme davantage",
    max: "le plus lent et le plus gourmand",
  },
  other: "le niveau choisi",
  reasons: {
    small_change: "un petit changement",
    draft: "un brouillon",
    question: "une question courte",
    feature: "une fonction bien définie",
    bug: "un bug à comprendre",
    edge_cases: "des cas limites à vérifier",
    refactor: "du code à réorganiser",
    tests: "des tests à écrire",
    design: "une architecture à choisir",
    security: "une question de sécurité",
    performance: "une lenteur à trouver",
    large: "plusieurs parties à la fois",
  },
  said: (level: string, why: string) => `${level} : ${why}.`,
  savedAdvice: (level: string, why: string) =>
    `Votre réglage. Merja conseillerait ${level} : ${why}.`,
  take: (level: string) => `Prendre ${level}`,
  saved: (tool: string) => `Votre réglage dans ${tool}.`,
  usual: "Le niveau habituel de ce modèle.",
  model: "Modèle",
  toolModel: (name: string | undefined) =>
    name ? `Celui de l’outil (${name})` : "Celui de l’outil",
  older: "Anciens modèles",
  prompt: "Première demande, facultative",
  promptHint: "Décrivez ce que vous voulez, par exemple : corrige la faute dans le titre",
  pill: (level: string) => `Réflexion : ${level}`,
  lost: "Changer maintenant fait relire toute la conversation.",
  keep: (tool: string) => `${tool} gardera aussi ce niveau pour vos prochaines sessions.`,
  change: "Changer",
  reading: "Lecture des niveaux",
  busy: "La session travaille encore. Vous pourrez changer dès qu’elle aura fini.",
  reopen: "Vibe reprend une conversation avec votre réglage enregistré.",
};

export const effortFailures = {
  effort_unavailable: {
    what: "Ce réglage n’est pas disponible ici",
    fix: "L’outil de cette session ne permet pas de le changer depuis Merja.",
  },
  invalid_effort: {
    what: "Ce niveau n’existe pas pour ce modèle",
    fix: "Refermez la liste, rouvrez-la et choisissez un des niveaux proposés.",
  },
  effort_unchanged_screen: {
    what: "Le niveau n’a pas changé",
    fix: "L’écran de l’outil n’était pas celui attendu, Merja n’a rien modifié. Ouvrez le terminal pour voir ce qu’il affiche, puis réessayez.",
  },
  effort_needs_default: {
    what: "Ce niveau deviendrait votre réglage",
    fix: "Confirmez le changement pour qu’il soit aussi gardé pour vos prochaines sessions.",
  },
  prompt_unavailable: {
    what: "Un terminal ne prend pas de demande",
    fix: "Videz la première demande, ou choisissez un agent.",
  },
};
