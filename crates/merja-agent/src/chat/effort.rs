//! Effort d'une session en marche, changé à l'écran : chaque étape est relue, et au moindre écart
//! rien d'autre n'est saisi.

use std::time::Duration;

use super::{Chats, KEY_PAUSE, PASTE_PAUSE, SETTLED, dialog, tmux};
use crate::error::{ApiError, ApiResult};

const LOOKS: u32 = 20;
const LOOK_EVERY: Duration = Duration::from_millis(200);
const NAMES: [&str; 8] = ["off", "none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// Le curseur d'effort de Claude Code.
#[derive(Debug, PartialEq, Eq)]
struct Slider {
    levels: Vec<String>,
    at: usize,
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect()
}

fn slider(screen: &str) -> Option<Slider> {
    let lines: Vec<&str> = screen.lines().filter(|line| !line.trim().is_empty()).collect();
    // Son pied, tout en bas : plus haut, ce serait un texte cité par la conversation.
    let foot = squeeze(&lines[lines.len().saturating_sub(3)..].concat());
    if !foot.contains("stousethissessiononly") || !foot.contains("esctocancel") {
        return None;
    }
    let row = lines.iter().rposition(|line| line.contains('▲'))?;
    let mut marks = lines[row].chars().enumerate().filter(|(_, c)| *c == '▲');
    let (mark, None) = (marks.next()?.0, marks.next()) else { return None };
    // Les niveaux, sous le repère ; d'autres mots peuvent suivre sur la même ligne.
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut column = 0;
    for word in lines.get(row + 1)?.split(' ') {
        let length = word.chars().count();
        if NAMES.contains(&word) {
            found.push((word.to_owned(), column * 2 + length));
        }
        column += length + 1;
    }
    if found.len() < 2 {
        return None;
    }
    // Colonnes doublées : un milieu tombe parfois entre deux caractères.
    let distance = |(_, middle): &(String, usize)| middle.abs_diff(mark * 2 + 1);
    let (at, nearest) = found.iter().enumerate().min_by_key(|(_, level)| distance(level))?;
    if distance(nearest) > 8 {
        return None;
    }
    Some(Slider { at, levels: found.into_iter().map(|(level, _)| level).collect() })
}

/// Dernière confirmation écrite à l'écran : le niveau, et s'il ne vaut que pour la session.
fn confirmed(screen: &str, level: &str) -> bool {
    let shown = squeeze(screen);
    let wanted = format!("Seteffortlevelto{level}(thissessiononly)");
    shown.rfind("Seteffortlevelto").is_some_and(|at| shown[at..].starts_with(&wanted))
}

/// Ce que la zone de saisie contient, d'après l'écran avec ses styles. `None` : pas de zone de
/// saisie en vue. Un texte proposé en grisé n'est pas un brouillon.
fn draft(screen: &str) -> Option<String> {
    let lines: Vec<Vec<(char, bool, bool)>> = screen.lines().map(styled).collect();
    let plain = |line: &[(char, bool, bool)]| line.iter().map(|(c, ..)| *c).collect::<String>();
    let body = |line: &[(char, bool, bool)]| {
        let start = line.iter().position(|(c, ..)| !matches!(c, ' ' | '│' | '┃'))?;
        matches!(line[start].0, '>' | '❯' | '›').then_some(start + 1)
    };
    let (row, from) =
        lines.iter().enumerate().rev().find_map(|(row, line)| Some((row, body(line)?)))?;
    let mut typed: Vec<(char, bool, bool)> = lines[row][from..].to_vec();
    // Les lignes suivantes du même cadre continuent la saisie.
    for line in &lines[row + 1..] {
        let text = plain(line);
        let text = text.trim();
        if text.starts_with(['─', '━', '╰', '└', '⏵', '⏸', '?']) {
            break;
        }
        typed.extend_from_slice(line);
    }
    typed.retain(|(c, ..)| !c.is_whitespace() && !matches!(c, '│' | '┃'));
    let dim = typed.iter().filter(|(_, dim, _)| *dim).count();
    // Le curseur d'un texte grisé en couvre la première lettre.
    let cursor = usize::from(dim > 0 && typed.first().is_some_and(|(_, _, inverse)| *inverse));
    if dim + cursor == typed.len() {
        return Some(String::new());
    }
    Some(typed.iter().filter(|(_, dim, _)| !dim).map(|(c, ..)| *c).collect())
}

/// Chaque caractère d'une ligne, avec grisé et inversé.
fn styled(line: &str) -> Vec<(char, bool, bool)> {
    let (mut dim, mut inverse) = (false, false);
    let mut found = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            found.push((c, dim, inverse));
            continue;
        }
        if chars.next() != Some('[') {
            continue;
        }
        let code: String = chars.by_ref().take_while(|c| !c.is_ascii_alphabetic()).collect();
        let mut codes = code.split(';');
        while let Some(one) = codes.next() {
            match one {
                "" | "0" => (dim, inverse) = (false, false),
                "2" => dim = true,
                "22" => dim = false,
                "7" => inverse = true,
                "27" => inverse = false,
                // Les nombres d'une couleur ne sont pas des styles.
                "38" | "48" => {
                    let count = if codes.next() == Some("5") { 1 } else { 3 };
                    codes.by_ref().take(count).for_each(drop);
                }
                _ => {}
            }
        }
    }
    found
}

fn unexpected() -> ApiError {
    ApiError::conflict("effort_unchanged_screen", "the screen was not the expected one")
}

fn busy() -> ApiError {
    ApiError::conflict("session_busy", "the tool is still working")
}

impl Chats {
    async fn held(&self, id: &str) -> ApiResult<()> {
        if self.0.sessions.holds_terminal(id).await {
            Ok(())
        } else {
            Err(ApiError::conflict("tool_closed", "the tool has left the terminal"))
        }
    }

    /// Referme ce qui a été ouvert, et dit que rien n'a changé.
    async fn give_up<T>(&self, id: &str) -> ApiResult<T> {
        self.held(id).await?;
        self.0.press(id, "Escape").await?;
        Err(unexpected())
    }

    /// Relit l'écran jusqu'à ce qu'il montre ce qui est attendu.
    async fn awaits<T>(&self, id: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        for _ in 0..LOOKS {
            tokio::time::sleep(LOOK_EVERY).await;
            if let Some(found) = self.0.capture(id).await.as_deref().and_then(&read) {
                return Some(found);
            }
        }
        None
    }

    /// Saisit une commande dans une zone de saisie vide : un brouillon serait perdu ou envoyé.
    async fn command(&self, id: &str, command: &str) -> ApiResult<()> {
        self.held(id).await?;
        let screen = self.0.capture(id).await.ok_or_else(unexpected)?;
        if dialog::waits(&screen) {
            return Err(busy());
        }
        let server = self.0.sessions.tmux().ok_or_else(unexpected)?;
        let target = format!("={id}:");
        let styled = tmux(server, &["capture-pane", "-p", "-e", "-t", &target]).await;
        if styled.as_deref().and_then(draft).is_none_or(|typed| !typed.is_empty()) {
            return Err(unexpected());
        }
        self.0.type_text(id, command, true).await?;
        tokio::time::sleep(PASTE_PAUSE).await;
        self.held(id).await?;
        self.0.press(id, "Enter").await
    }

    /// `/effort` seul ouvre un curseur, et `s` ne vaut que pour la session. `/effort niveau`
    /// l'enregistrerait comme réglage par défaut : jamais envoyé.
    pub async fn claude_effort(&self, id: &str, level: &str) -> ApiResult<()> {
        let _turn = self.0.sending.lock().await;
        self.command(id, "/effort").await?;
        let Some(shown) = self.awaits(id, slider).await else { return self.give_up(id).await };
        let Some(wanted) = shown.levels.iter().position(|one| one == level) else {
            return self.give_up(id).await;
        };
        if wanted == shown.at {
            // Déjà là : le curseur se referme sans rien écrire.
            self.held(id).await?;
            return self.0.press(id, "Escape").await;
        }
        let key = if wanted > shown.at { "Right" } else { "Left" };
        for _ in 0..wanted.abs_diff(shown.at) {
            self.held(id).await?;
            self.0.press(id, key).await?;
            tokio::time::sleep(KEY_PAUSE).await;
        }
        let moved = |screen: &str| {
            slider(screen).filter(|one| one.at == wanted && one.levels == shown.levels)
        };
        if self.awaits(id, moved).await.is_none() {
            return self.give_up(id).await;
        }
        self.held(id).await?;
        self.0.press(id, "s").await?;
        let done =
            |screen: &str| (slider(screen).is_none() && confirmed(screen, level)).then_some(());
        match self.awaits(id, done).await {
            Some(()) => Ok(()),
            None => self.give_up(id).await,
        }
    }

    /// Vibe enregistre aussi ce niveau comme réglage par défaut : l'accord est pris avant.
    pub async fn vibe_effort(&self, id: &str, level: &str) -> ApiResult<()> {
        let _turn = self.0.sending.lock().await;
        self.command(id, &format!("/thinking {level}")).await?;
        let wanted = format!("Applied:thinking{level}.");
        // La dernière seulement : une plus ancienne est peut-être encore à l'écran.
        let done = |screen: &str| {
            let shown = squeeze(screen);
            let at = shown.rfind("Applied:thinking")?;
            shown[at..].starts_with(&wanted).then_some(())
        };
        // Une confirmation plus ancienne est peut-être encore là : l'écran se pose d'abord.
        tokio::time::sleep(SETTLED).await;
        match self.awaits(id, done).await {
            Some(()) => Ok(()),
            None => self.give_up(id).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relevé sur Claude Code 2.1.358.
    const SLIDER: &str = "  Effort
                        Faster                             Smarter
                        ──────────▲───────────────────────────────      Ultracode  off
                        low     medium     high     xhigh      max      tab to toggle
  ←/→ to adjust · s to use this session only · enter to save · esc to cancel";

    #[test]
    fn the_slider_is_read_where_the_mark_points() {
        let shown = slider(SLIDER).unwrap();
        assert_eq!(shown.levels, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(shown.at, 1);
        let at = |column: usize| {
            let mark = format!("{}▲", " ".repeat(column));
            slider(&SLIDER.replace(
                "                        ──────────▲───────────────────────────────",
                &mark,
            ))
            .map(|one| one.at)
        };
        assert_eq!((at(25), at(44), at(53), at(64)), (Some(0), Some(2), Some(3), Some(4)));
        assert_eq!(at(80), None);
        assert_eq!(slider(&SLIDER.replace("s to use this session only", "")), None);
        // Cité plus haut dans la conversation, ce n'est pas un curseur ouvert.
        assert_eq!(slider(&format!("{SLIDER}\n\n> a\nb\nc\nd")), None);
    }

    #[test]
    fn only_the_last_confirmation_of_this_session_counts() {
        let screen = "⎿ Set effort level to low (this session only): Quick\n";
        assert!(confirmed(screen, "low"));
        assert!(!confirmed(screen, "high"));
        assert!(!confirmed(&format!("{screen}⎿ Set effort level to high and saved"), "low"));
        assert!(!confirmed("Set effort level to low", "low"));
    }

    #[test]
    fn a_draft_is_told_from_a_suggestion() {
        let typed =
            |input: &str| draft(&format!("> ancien\n────\n{input}\n────\n  ? for shortcuts"));
        for empty in [
            "❯ ",
            "\x1b[38;5;208m> \x1b[0;7m\x1b[48;5;0m \x1b[0m",
            "❯ \x1b[7mT\x1b[0;2mry \"fix\"\x1b[0m",
        ] {
            assert_eq!(typed(empty).as_deref(), Some(""), "{empty:?}");
        }
        for (input, found) in
            [("❯ abc", "abc"), ("❯ \x1b[7ma\x1b[0m", "a"), ("❯ \n  suite", "suite")]
        {
            assert_eq!(typed(input).as_deref(), Some(found), "{input:?}");
        }
        assert_eq!(draft("aucune saisie ici"), None);
    }
}
