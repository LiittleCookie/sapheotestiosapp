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
| Attendre sans boucle (contrôles d'une PR, port, autre session) | natif | natif | par commande, à prouver | par commande | indisponible |
| Être prévenu de la fin d'une commande longue | natif, sans Merja | par commande, à prouver | par commande, à prouver | par commande | indisponible |
| Sortie courte des tests et des builds | natif, sans Merja | par commande | par commande, à prouver | par commande | indisponible |
| Écrire une reprise pour une autre session | oui | oui | oui, à prouver | oui | indisponible |
| Partir d'une reprise | oui | oui | oui, à prouver | oui | indisponible |
| Signaler un changement de sujet | natif | natif | par commande, à prouver | par commande | indisponible |
| Lire le texte d'un PDF joint | oui | oui | oui, à prouver | oui | indisponible |
| Voir ce qui a été contrôlé après une modification | oui | oui | oui, à prouver | oui | indisponible |
| Voir ce que pèse une session au départ | mesuré | estimé | indisponible | estimé, après une session | indisponible |
| Couper une skill pour un projet | natif | natif | indisponible | natif | indisponible |
| Couper un serveur MCP pour un projet | natif | natif, s'il est dans vos réglages | indisponible | indisponible, il n'y pèse que son nom | indisponible |

## Attendre sans boucle

Un agent qui attend relit toute sa conversation à chaque vérification. Avec Merja, il dit ce qu'il attend et rend la main ; Merja
surveille depuis votre serveur, puis lui écrit « Reprends où tu en étais. »

- **Ce qui peut être attendu** : la fin des contrôles d'une pull request, un port qui répond, une autre session qui rend la main, la fin
  d'une commande longue. Une heure par défaut, douze au plus.
- **Vous voyez l'attente** au-dessus de la saisie, avec son heure limite, et **Ne plus attendre** l'arrête. La session affiche
  « Reprendra seul ». Une attente survit à un redémarrage de l'agent.
- Claude Code et Codex ont pour cela un outil MCP, `notify_when`. Gemini CLI et Mistral Vibe ont la commande `merja`, dont une courte
  note leur parle au premier message ; elle n'apparaît pas dans le fil.
- Les contrôles d'une pull request demandent `gh`, connecté à GitHub. Merja attend la fin des workflows entiers, pas seulement celle des
  étapes déjà affichées.

**`via-merja commande`** lance des tests ou un build, garde le journal complet dans un fichier et ne rend que le code de sortie, les
erreurs, la fin et le chemin du journal. Le code de sortie d'origine est conservé. La commande passe par le terminal de l'outil, donc
par ses autorisations. Merja ne propose jamais de l'autoriser pour toujours : cela ouvrirait toutes les commandes. Dans le terminal, cette
option vient de l'outil : ne la prenez pas pour `via-merja`. `merja`, lui, ne lance rien.

Gemini CLI et Mistral Vibe n'entendent parler de `via-merja` que dans une session qui lance ses commandes sans demander. Claude Code
abrège déjà ses sorties : Merja ne lui en parle pas.

Essayé avec les vrais Claude Code, Codex et Mistral Vibe : chacun attend un port sans boucle et reprend seul. Sur des tests bavards,
trois essais par cas, la conversation de Vibe tombe de 21 000 à 7 000 jetons en moyenne. À prouver : Gemini CLI.

## Continuer ailleurs

**Reprise.** L'agent écrit une reprise, vous la relisez, et une session neuve continue, avec le même outil ou un autre. Essayé avec de vrais
outils sur un petit module à finir, jugé par des tests cachés : commencé par Claude Code, il a été terminé par Codex, par Mistral Vibe et par
une autre session Claude Code, sans rien réexpliquer. Claude Code, Codex et Vibe écrivent leur reprise en moins de 30 secondes.

**Changement de sujet.** L'outil signale une demande sans rapport, par l'outil MCP `new_topic` ou la commande `merja topic`. Merja n'affiche
la carte que dans une conversation d'au moins 100 000 jetons. Mesuré avec Codex, sur la même demande : 121 000 jetons lus dans une session
neuve, contre 417 000 dans l'ancienne. La plupart sont relus du cache, bien moins cher : l'écart de coût est plus faible, et nul dans une
conversation deux fois plus courte. À prouver : Gemini CLI.

## Les PDF joints

Le serveur lit le PDF avant l'IA : elle reçoit son texte, page par page, puis l'original pour un tableau douteux ou un schéma. Aucun
programme à installer, et l'extraction n'envoie rien à un autre service. Les exposants qu'un tableau perd à la lecture y sont remis, ou
le tableau est signalé. Un scan, un PDF protégé ou abîmé part seul, et l'IA en est prévenue : il n'y a pas de reconnaissance de
caractères.

Mesuré sur un article de 15 pages et quatre questions, réponses justes dans tous les cas : l'IA répond en 6 à 8 secondes au lieu de 20 à
23, et Claude Code comme Codex relisent trois à cinq fois moins de contexte. Vibe n'y gagne que du temps. Sur un document de deux pages,
le gain est petit.

## Le poids de départ

Consignes, skills et serveurs MCP sont relus à chaque message, même quand ils ne servent pas. Merja lance l'outil sans lui écrire, lit ce
qu'il charge, et n'appelle aucun modèle.

- **Mesuré** : le nombre vient de l'outil, ou de la première réponse d'une vraie session. **Estimé** : calculé d'après la longueur du
  texte, ou après une coupure qu'aucune session n'a encore vérifiée. **Inconnu** : l'outil ne le dit pas.
- Lancé sans terminal, un outil ne charge pas tout ce qu'il charge dedans. Le total est donc calé sur la première réponse de vos cinq
  dernières sessions du projet, et l'écart paraît dans « Non détaillé ».
- Une coupure vaut pour un projet et passe par les options de lancement : vos fichiers de réglages ne sont pas modifiés. Elle ne vaut donc
  que pour les sessions ouvertes avec Merja. Les outils de Merja et les skills d'un plugin de Claude Code ne se coupent pas ici.
- Merja signale ce qui n'a pas servi dans les sessions du projet depuis 30 jours, à partir de cinq sessions et de 300 jetons. Il ne coupe
  rien de lui-même.

Essayé sur de vraies sessions, en comparant à leur première réponse : pour Claude Code, deux serveurs MCP et trois skills coupés font
baisser le départ de 12 %, à 1 % de ce que Merja annonçait ; pour Codex, dix skills coupées, 3 % de moins ; pour Vibe, une longue skill
coupée, 5 % de moins. À prouver : un serveur MCP coupé dans une conversation Codex. Gemini CLI ne donne pas ce détail.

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
