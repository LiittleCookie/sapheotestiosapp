import { plural } from "./plural";

/** Textes de la section « Au départ d'une session » d'un projet. */
export const weight = {
  title: "Au départ d’une session",
  tool: "Outil et compte",
  about:
    "Consignes, skills et serveurs MCP sont relus à chaque message. Mesurez ce qu’ils pèsent dans ce projet, sans rien dépenser.",
  measure: "Mesurer",
  again: "Mesurer de nouveau",
  measuring: "Mesure en cours",
  needsSession: (tool: string) => `${tool} ne donne son poids qu’après une session dans ce projet.`,
  changed: "Une coupure a changé depuis la mesure.",
  measured: (tokens: string) => `${tokens} tokens avant tout travail`,
  estimated: (tokens: string) => `Environ ${tokens} tokens avant tout travail`,
  first: (tokens: string, when: string) =>
    `Dernière session : ${tokens} tokens à sa première réponse, ${when}`,
  date: (when: string) => `Mesuré ${when}`,
  kinds: {
    system: "Consignes de l’outil",
    tools: "Outils intégrés",
    instructions: "Vos consignes",
    skills: "Skills",
    mcp: "Serveurs MCP",
    other: "Non détaillé",
  },
  about_amount: (tokens: string) => `environ ${tokens}`,
  unknown: "inconnu",
  sources: { measured: "mesuré", estimated: "estimé" },
  count: (count: number) => plural(count, "élément", "éléments"),
  cutCount: (count: number) => plural(count, "coupé", "coupés"),
  neverUsed: (name: string, sessions: number, tokens: string) =>
    `« ${name} » n’a servi dans aucune des ${sessions} dernières sessions : ${tokens} tokens à chaque départ.`,
  cut: "Couper ici",
  used: (used: number, sessions: number) =>
    used === 0
      ? `Jamais utilisé en ${plural(sessions, "session", "sessions")}`
      : `Utilisé dans ${plural(used, "session", "sessions")} sur ${sessions}`,
  duplicate: "Présent dans deux dossiers",
  off: "Coupé pour ce projet",
  load: (name: string) => `Charger ${name} dans ce projet`,
  more: (count: number) => `Voir les ${count} autres`,
  scope:
    "Une coupure vaut pour les prochaines sessions de ce projet ouvertes avec Merja. Vos réglages ne changent pas.",
};

export const weightFailures = {
  cannot_cut: {
    what: "Cet élément ne peut pas être coupé",
    fix: "L’outil de ce projet le charge toujours.",
  },
};
