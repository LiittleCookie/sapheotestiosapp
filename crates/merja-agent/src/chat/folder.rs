//! Dossier à approuver au premier lancement d'un outil.
//!
//! Claude Code et Codex posent cette question avant tout hook et avant toute conversation : seul
//! l'écran la montre. Merja la lit, la présente dans le chat et répond au clavier, après avoir vérifié
//! que l'écran montre toujours la même chose.

use std::time::Duration;

use merja_protocol::chat::{ApprovalChoice, ChatReply, ChatRequest, ChoiceEffect, RequestContent};
use merja_protocol::sessions::ChatAccess;
use merja_protocol::system::Topic;

use super::dialog::{self, Dialog};
use super::outside::{from_screen, startup};
use super::{Inner, closed, lock, tmux, tmux_feed};
use crate::error::{ApiError, ApiResult};
use crate::present::{GEMINI, Tool, VIBE};
use crate::sessions::Watched;
use crate::util::{now_ms, random_hex};

pub const ALWAYS: &str = "always";
const ALLOW: &str = "allow";
const DENY: &str = "deny";
/// Le temps que l'outil redessine la ligne choisie.
const REDRAW: Duration = Duration::from_millis(120);
const TRIES: usize = 5;

/// Lignes à descendre (ou à monter) pour atteindre l'accord.
fn steps(screen: &str) -> Option<isize> {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    // Le pied d'abord : une conversation qui cite cette question n'en a pas.
    let foot = lines.last()?.to_lowercase();
    if !(foot.contains("enter") && foot.contains("esc")) {
        return None;
    }
    let asked = lines.iter().rposition(|line| {
        let line = line.to_lowercase();
        line.starts_with("trust this folder?") || line.starts_with("do you trust")
    })?;
    let after = &lines[asked + 1..lines.len() - 1];
    let chosen = after.iter().position(|line| line.starts_with(['❯', '›']))?;
    let accepts = |line: &&str| {
        let label = line.trim_start_matches(['❯', '›', ' ']);
        let label =
            label.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ' ']);
        let label = label.to_lowercase();
        ["yes, i trust", "yes, proceed", "yes, continue", "trust and continue"]
            .iter()
            .any(|words| label.starts_with(words))
    };
    let accepted = after.iter().position(accepts)?;
    Some(accepted.cast_signed() - chosen.cast_signed())
}

fn choice(id: &str, effect: ChoiceEffect) -> ApprovalChoice {
    ApprovalChoice { id: id.to_owned(), effect, scope: None }
}

fn request(info: &Watched) -> ChatRequest {
    ChatRequest {
        id: random_hex(8).unwrap_or_default(),
        at_ms: now_ms(),
        agent_id: None,
        terminal: false,
        content: RequestContent::Folder {
            path: info.cwd.to_string_lossy().into_owned(),
            choices: vec![
                choice(ALLOW, ChoiceEffect::AllowOnce),
                choice(ALWAYS, ChoiceEffect::AllowAlways),
                choice(DENY, ChoiceEffect::Deny),
            ],
        },
    }
}

/// Question de démarrage lue à l'écran.
#[derive(Debug, PartialEq, Eq)]
enum Opening {
    /// Dossier à approuver, d'une ligne choisie aux flèches.
    Steps(isize),
    /// Dossier à approuver, par un numéro : celui de l'accord, celui du refus.
    Numbers(u8, u8),
    /// Autre chose : avertissement, connexion, conditions d'utilisation.
    Other(Dialog),
}

fn question(screen: &str) -> Option<Opening> {
    if let Some(steps) = steps(screen) {
        return Some(Opening::Steps(steps));
    }
    let dialog = dialog::menu(screen)?;
    let low = |text: &str| text.to_lowercase();
    // En début de ligne : une commande à autoriser peut citer ces mots.
    let known = ["do you trust", "trust this folder", "quick safety check"];
    let about = dialog.heading.iter().any(|line| known.iter().any(|q| low(line).starts_with(q)));
    let find = |words: &[&str]| {
        let mut choices = dialog.choices.iter();
        choices.find(|one| words.iter().any(|word| low(&one.label).starts_with(word)))
    };
    // « Trust folder », jamais « Trust parent folder » : l'accord ne dépasse pas ce dossier.
    let (yes, no) = (
        find(&["trust folder", "trust this folder", "yes, trust", "yes"]),
        find(&["don't trust", "don’t trust", "no"]),
    );
    let about = about || yes.is_some_and(|yes| low(&yes.label).contains("trust this folder"));
    match (yes, no) {
        (Some(yes), Some(no)) if about => Some(Opening::Numbers(yes.number, no.number)),
        _ => Some(Opening::Other(dialog)),
    }
}

/// La question ne vient qu'au démarrage, avant que l'outil ait dit quoi que ce soit.
/// `worked` : il a déjà répondu depuis qu'il tourne, ou plusieurs conversations sont possibles.
fn opening(info: &Watched, worked: bool) -> bool {
    let silent = match info.tool {
        // Un Claude lancé hors de Merja a son fichier dès que le dossier est approuvé.
        Some(Tool::Claude) if !info.visitor => !info.started,
        Some(Tool::Claude | Tool::Codex) => info.conversation_id.is_none() && !worked,
        Some(Tool::Assistant(VIBE)) => info.journal.is_none(),
        // Gemini ouvre son journal avant même de demander la connexion.
        Some(Tool::Assistant(GEMINI)) => !worked,
        Some(Tool::Assistant(_)) | None => false,
    };
    silent && info.hub.is_some() && !info.quit
}

impl Inner {
    /// Dossier que cette session demande d'approuver.
    pub(super) fn folder(&self, session: &str) -> Option<ChatRequest> {
        lock(&self.folders).get(session).cloned()
    }

    fn set_folder(&self, session: &str, asked: Option<ChatRequest>) {
        let waiting = asked.as_ref().map(startup);
        let before = {
            let mut folders = lock(&self.folders);
            match asked {
                Some(asked) => folders.insert(session.to_owned(), asked),
                None => folders.remove(session),
            }
        };
        if waiting.is_some() || before.is_some() {
            self.sessions.set_waiting(session, waiting);
            self.events.changed(Topic::Chat, Some(session.to_owned()));
        }
    }

    pub(super) async fn capture(&self, session: &str) -> Option<String> {
        let target = format!("={session}:");
        tmux(self.sessions.tmux()?, &["capture-pane", "-p", "-t", &target]).await
    }

    /// Cherche la question sur les écrans des sessions qui démarrent.
    pub(super) async fn watch_folders(&self) {
        for session in self.sessions.list() {
            let info = self.sessions.watched(&session.id);
            let watch = lock(&self.watches).get(&session.id).cloned();
            let worked = watch
                .is_some_and(|watch| lock(&watch).outside.as_ref().is_some_and(|view| view.worked));
            let unsure = session.agent.as_ref().is_some_and(|a| a.chat == ChatAccess::Ambiguous);
            let worked = worked || unsure;
            let asked = match info.as_ref().filter(|info| opening(info, worked)) {
                Some(_) => self.capture(&session.id).await.and_then(|screen| question(&screen)),
                None => None,
            };
            let known = self.folder(&session.id);
            let (Some(info), Some(asked)) = (info, asked) else {
                self.set_folder(&session.id, None);
                continue;
            };
            if let Opening::Other(dialog) = asked {
                // Merja ne sait pas y répondre : la demande est montrée, et se règle au terminal.
                let same = known.is_some_and(|known| known.terminal);
                if !same {
                    let name = info.tool.map_or("", Tool::name);
                    let id = random_hex(8).unwrap_or_default();
                    let mut shown = from_screen(id, now_ms(), name, Some(dialog)).request;
                    shown.terminal = true;
                    if let RequestContent::Approval { choices, .. } = &mut shown.content {
                        choices.clear();
                    }
                    self.set_folder(&session.id, Some(shown));
                }
                continue;
            }
            let known = known.is_some_and(|known| !known.terminal);
            // Le réglage vaut pour les dossiers ouverts depuis Merja, pas pour un outil lancé à la main.
            let trusted = !info.visitor && self.config.get().trust_folders;
            if trusted && self.approve(&session.id).await.is_ok() {
                self.set_folder(&session.id, None);
            } else if !known {
                self.set_folder(&session.id, Some(request(&info)));
            }
        }
        let listed: Vec<String> = self.sessions.list().into_iter().map(|one| one.id).collect();
        lock(&self.folders).retain(|session, _| listed.contains(session));
    }

    /// Choisit l'accord à l'écran, puis valide. Entrée ne part que si la bonne ligne est choisie.
    async fn approve(&self, session: &str) -> ApiResult<()> {
        let _turn = self.sending.lock().await;
        if !self.sessions.holds_terminal(session).await {
            return Err(closed());
        }
        for _ in 0..TRIES {
            let screen = self.capture(session).await.ok_or_else(closed)?;
            let steps = match question(&screen).ok_or_else(closed)? {
                Opening::Steps(steps) => steps,
                Opening::Numbers(yes, _) => return self.press(session, &yes.to_string()).await,
                Opening::Other(_) => return Err(closed()),
            };
            if steps == 0 {
                return self.press(session, "Enter").await;
            }
            self.press(session, if steps > 0 { "Down" } else { "Up" }).await?;
            tokio::time::sleep(REDRAW).await;
        }
        Err(ApiError::internal("the folder could not be approved", "the choice did not move"))
    }

    /// Écrit un texte dans le terminal. `framed` : comme un collage, encadré si le programme le demande.
    pub(super) async fn type_text(&self, session: &str, text: &str, framed: bool) -> ApiResult<()> {
        let failed = || ApiError::internal("the text could not be sent", "tmux");
        if text.is_empty() {
            return Ok(());
        }
        let server = self.sessions.tmux().ok_or_else(failed)?;
        let (target, buffer) = (format!("={session}:"), format!("merja-{session}"));
        tmux_feed(server, &["load-buffer", "-b", &buffer, "-"], text).await.ok_or_else(failed)?;
        let mut paste = vec!["paste-buffer", "-d", "-b", &buffer, "-t", &target];
        paste.extend(framed.then_some("-p"));
        tmux(server, &paste).await.map(drop).ok_or_else(failed)
    }

    pub(super) async fn press(&self, session: &str, key: &str) -> ApiResult<()> {
        let failed = || ApiError::internal("the answer could not be sent", "tmux");
        let server = self.sessions.tmux().ok_or_else(failed)?;
        tmux(server, &["send-keys", "-t", &format!("={session}:"), key])
            .await
            .ok_or_else(failed)?;
        Ok(())
    }

    pub(super) async fn reply_folder(
        &self,
        session: &str,
        info: &Watched,
        reply: ChatReply,
    ) -> ApiResult<()> {
        let ChatReply::Choice { id, .. } = reply else {
            return Err(ApiError::invalid("invalid_reply", "this reply does not fit the request"));
        };
        match id.as_str() {
            ALLOW | ALWAYS => {
                self.approve(session).await?;
                if id == ALWAYS {
                    self.config
                        .update(|settings| settings.trust_folders = true)
                        .map_err(|error| ApiError::internal("cannot save the settings", error))?;
                }
            }
            DENY => {
                let screen = self.capture(session).await.ok_or_else(closed)?;
                let key = match question(&screen).ok_or_else(closed)? {
                    Opening::Numbers(_, no) => no.to_string(),
                    // Échap ramènerait Codex à son accueil, sans quitter.
                    _ if info.tool == Some(Tool::Codex) => "C-c".to_owned(),
                    _ => "Escape".to_owned(),
                };
                self.press(session, &key).await?;
            }
            _ => return Err(ApiError::invalid("invalid_reply", "unknown choice")),
        }
        self.set_folder(session, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Opening, question, steps};

    /// Écrans relevés sur Claude Code 2.1.357 et Codex 0.180.0.
    const CLAUDE: &str = "\
 Trust this folder?
 /home/camille/atelier-velo
 Files here can run code without asking. Learn more

 ❯ No, exit
   Yes, I trust this folder

 enter to confirm · esc to cancel
";
    const CODEX: &str = "\
  Folder access
  /home/camille/atelier-velo

  Trust this folder? Codex can read, edit, and run files here, subject to your permission settings.
  Your trust decision will be saved.

› 1. Trust and continue
  2. Back to Agent Command Center

  enter continue · esc back · ^c quit
";

    #[test]
    fn the_way_to_the_agreement_is_read_on_screen() {
        assert_eq!(steps(CLAUDE), Some(1));
        assert_eq!(steps(CODEX), Some(0));
        let moved = CLAUDE.replace("❯ No, exit", "  No, exit").replace("  Yes, I", "❯ Yes, I");
        assert_eq!(steps(&moved), Some(0));
        let older = "Do you trust the files in this folder?\n❯ 2. No, exit\n  1. Yes, proceed\n\
                     Enter to confirm · Esc to exit";
        assert_eq!(steps(older), Some(1));
    }

    #[test]
    fn a_numbered_question_is_answered_for_this_folder_only() {
        let gemini = "\
╭──────────────────────────────────────────╮
│ Do you trust the files in this folder?   │
│                                          │
│ Trusting a folder allows it to run code. │
│                                          │
│ ● 1. Trust folder (atelier-velo)         │
│   2. Trust parent folder (camille)       │
│   3. Don't trust                         │
╰──────────────────────────────────────────╯";
        assert_eq!(question(gemini), Some(Opening::Numbers(1, 3)));
        // Sans l'accord limité à ce dossier, rien n'est proposé.
        let wider = gemini.replace("1. Trust folder", "1. Trust drive");
        assert!(matches!(question(&wider), Some(Opening::Other(_))));
        assert_eq!(question(CLAUDE), Some(Opening::Steps(1)));
        let claude = "\
 Accessing workspace:

 /home/camille/atelier-velo

 Quick safety check: Is this a project you created or one you trust?

 Security guide

 ❯ 1. Yes, I trust this folder
   2. No, exit

 Enter to confirm · Esc to cancel";
        assert_eq!(question(claude), Some(Opening::Numbers(1, 2)));
        // Un avertissement est montré, jamais réglé à la place de l'utilisateur.
        let warning =
            "WARNING: running in Bypass Permissions mode\n❯ 1. No, exit\n  2. Yes, I accept";
        assert!(matches!(question(warning), Some(Opening::Other(_))));
        assert_eq!(question("Étapes :\n1. lire\n2. écrire"), None);
        // Une commande à autoriser qui cite la question n'est pas la question.
        let command = "Allow this command?\n$ echo do you trust this folder; rm -r x\n\
                       › 1. Yes, proceed (y)\n  2. No (esc)";
        assert!(matches!(question(command), Some(Opening::Other(_))));
    }

    #[test]
    fn nothing_is_approved_when_the_screen_says_something_else() {
        // Une conversation qui cite la question, un autre dialogue, une réponse inconnue.
        assert_eq!(steps(&format!("{CLAUDE}\n> \n  ? for shortcuts")), None);
        assert_eq!(
            steps("Use this MCP server?\n❯ Yes\n  No\nenter to confirm · esc to cancel"),
            None
        );
        assert_eq!(steps(&CLAUDE.replace("Yes, I trust this folder", "Maybe later")), None);
        assert_eq!(steps(""), None);
    }
}
