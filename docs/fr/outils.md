# Ce que Merja fait avec chaque outil

[English](../en/tools.md) · [Documentation](README.md)

Une fonction est d'abord cherchée dans Merja, autour de l'outil, pour servir avec tous. Un outil qui ne sait pas faire quelque chose
n'en montre pas l'option.

- **Natif** : l'outil le permet, Merja s'en sert.
- **Par commande** : l'agent passe par une commande courte de Merja, dans son terminal.
- **Indisponible** : l'option n'est pas montrée.

| Fonction | Claude Code | Codex | Gemini CLI | Mistral Vibe | Autres, en terminal |
|---|---|---|---|---|---|
| Choisir le modèle à l'ouverture | natif | natif | natif | natif | indisponible |
| Choisir la réflexion à l'ouverture | natif | natif | indisponible | natif | indisponible |
| Niveau conseillé d'après la demande | oui | oui | indisponible | oui | indisponible |
| Changer la réflexion en cours de session | natif, pour la session | natif, au message suivant | indisponible | natif, change aussi votre réglage | indisponible |
| Garder la réflexion en rouvrant | oui | oui | indisponible | non, Vibe reprend votre réglage | indisponible |

## La réflexion de l'IA

Les outils parlent d'« effort », de « reasoning » ou de « thinking » : le temps que le modèle passe à réfléchir. Plus de réflexion
aide sur un problème difficile, et coûte du temps et des jetons pour rien sur un petit changement.

Merja lit auprès de l'outil ses modèles, leurs niveaux et votre réglage enregistré, sans appeler de modèle. Le conseil vient des mots
de votre demande, par des règles simples, sans IA.

| Niveau | Conseillé pour |
|---|---|
| Léger (low) | un petit changement, un brouillon, une question courte |
| Moyen (medium) | une fonction bien définie |
| Poussé (high) | un bug, des cas limites, du code à réorganiser, des tests |
| Très poussé (xhigh) | une architecture, la sécurité, une lenteur, plusieurs parties à la fois |
| Maximal (max) | jamais conseillé |

- **Votre réglage passe avant.** Un niveau enregistré dans l'outil reste choisi ; le conseil s'affiche à côté. Le conseil n'est choisi
  d'office que si rien n'est enregistré.
- Dans le doute, aucun conseil : le modèle garde son niveau habituel.
- **Changer en cours de session** ne touche pas à vos réglages avec Claude Code et Codex. Vibe enregistre toujours le nouveau niveau
  pour la suite : l'app demande votre accord.
- Sur les anciens modèles de Claude, changer fait relire toute la conversation, donc la compte de nouveau : l'app le dit avant. Codex
  et Vibe ne documentent pas ce point.
- Vibe refuse un modèle ou un niveau en reprenant une conversation : il applique votre réglage enregistré.

Lecture des modèles et des niveaux essayée avec les vrais Claude Code, Codex, Gemini CLI et Mistral Vibe. Changement en cours de session
essayé avec les vrais Claude Code et Vibe, et avec le service de Codex. À prouver : ce changement depuis l'app dans une vraie session Codex.
