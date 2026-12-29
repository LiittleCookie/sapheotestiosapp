# L'app Windows

[English](../en/windows.md) · [Index](README.md) · [L'app](app.md)

La version Windows est en préparation : elle n'est pas encore dans les Releases. C'est la même app que sur le Mac, avec le même
cœur et la même interface. Tout ce que décrit [la page de l'app](app.md) vaut aussi ici, sauf ce qui suit.

Il faut Windows 10 ou 11 en 64 bits et un serveur Linux joignable en SSH. WebView2, qui affiche l'interface, est déjà dans
Windows 11 ; l'installateur le télécharge s'il manque.

## Installer

L'installateur `Merja_…_x64-setup.exe` range l'app dans votre dossier personnel, sans droits d'administrateur. Il n'a pas de
certificat Microsoft : Windows peut afficher « Windows a protégé votre ordinateur ». Cliquez alors sur « Informations
complémentaires », puis « Exécuter quand même ».

## Ce qui change

| Sujet | Sur Windows |
|---|---|
| Raccourcis | Ctrl+Maj à la place de ⌘ : Ctrl+Maj+K, Ctrl+Maj+N… Ctrl seul reste au terminal. Mettre un message à la suite : Ctrl+Entrée |
| Chercher dans les conversations | par la palette, Ctrl+Maj+K : il n'y a pas d'équivalent de ⌘⇧F |
| Copier dans le terminal | Ctrl+C s'il y a une sélection, sinon la touche interrompt le programme ; Ctrl+Maj+C ne fait que copier |
| Coller dans le terminal | Ctrl+V ou Ctrl+Maj+V, images comprises |
| Icône | dans la zone de notification. Windows la range d'abord derrière la flèche ^ : faites-la glisser sur la barre des tâches pour la garder en vue |
| Clic droit sur l'icône | ouvrir, réglages, rechercher une mise à jour, quitter |
| Fermer la fenêtre | Merja continue près de l'horloge. Relancer l'app ramène la fenêtre |
| Mise à jour automatique | téléchargée en arrière-plan, puis installée quand vous choisissez « Relancer maintenant » : l'installateur doit fermer l'app |
| Clés SSH essayées | celles de l'agent OpenSSH de Windows, de Pageant (PuTTY), puis du dossier `.ssh` |

## Ce que l'app garde sur le PC

| Donnée | Emplacement |
|---|---|
| Clé SSH dédiée, jeton de l'agent, identités attendues du serveur | Gestionnaire d'identification de Windows, sur ce PC seulement |
| Adresse, utilisateur, empreintes, réglages | `%LOCALAPPDATA%\fr.hugoinformatique.merja` |
| Mot de passe du serveur | nulle part |

## Compiler

Sur un PC avec Node.js 22, Rust et les outils de compilation C++ de Visual Studio, les deux agents Linux étant dans
`dist/agent/` :

```bash
cd apps/desktop
npm ci
AWS_LC_SYS_PREBUILT_NASM=1 npx tauri build --bundles nsis   # dans Git Bash
```

Sans PC, `git push origin HEAD:refs/heads/ci/windows` compile, installe et ouvre l'app sur un Windows de GitHub, clique sur son
icône et garde les captures (`windows.yml`, `scripts/prove-windows.ps1`).

## Pas encore vérifié

- L'app utilisée à la main sur un vrai PC, de la configuration d'un serveur à une session.
- Le temps d'ouverture sur un vrai PC. Sur la machine de GitHub : 7 secondes au tout premier lancement, 1 seconde ensuite.
- Windows 10, un écran à 125 ou 150 %, plusieurs écrans, une barre des tâches en haut ou sur un côté.
- Le micro et la dictée, les sons, le choix d'une image depuis le panneau.
- L'agent OpenSSH, Pageant et Tailscale sur Windows.
- Le passage d'une version à la suivante.
- Les PC à processeur ARM.
