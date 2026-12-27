//! Écran d'un terminal rendu en texte, pour qui ne tient pas de flux ouvert.

use std::time::Duration;

use relay_protocol::sessions::ScreenText;

use super::server::Tmux;
use crate::run;

const LIMIT: Duration = Duration::from_secs(10);
/// tmux n'en garde pas davantage.
pub const MAX_HISTORY: u32 = 10_000;
const STATE: &str = "#{cursor_x} #{cursor_y} #{cursor_flag} #{alternate_on} #{pane_width} \
                     #{pane_height}";

/// Lit l'écran et ses `history` dernières lignes passées. État et texte viennent du même envoi : le
/// curseur est donc celui de cet écran. `position` doit être lue avant l'appel.
pub async fn read(
    tmux: &Tmux,
    session: &str,
    colors: bool,
    history: u32,
    position: u64,
) -> Option<ScreenText> {
    let target = format!("={session}:");
    let from = format!("-{}", history.min(MAX_HISTORY));
    let mut command = tmux.command();
    command.args(["display-message", "-p", "-t", &target, STATE, ";"]);
    command.args(["capture-pane", "-p", "-t", &target]);
    if colors {
        command.arg("-e");
    }
    if history > 0 {
        command.args(["-S", &from]);
    }
    let output = run::capture(&mut command, LIMIT).await.ok()?;
    if !output.success {
        return None;
    }
    parse(&output.text(), position)
}

fn parse(output: &str, position: u64) -> Option<ScreenText> {
    let (state, text) = output.split_once('\n')?;
    let state: Vec<u16> = state.split(' ').filter_map(|value| value.parse().ok()).collect();
    let [cursor_x, cursor_y, visible, alternate, cols, rows] = state[..] else { return None };
    let mut lines: Vec<&str> = text.strip_suffix('\n').unwrap_or(text).split('\n').collect();
    let above = lines.len().saturating_sub(usize::from(rows));
    let alternate = alternate == 1;
    // Une application plein écran n'a pas d'historique : ce qui précède est celui du shell.
    if alternate {
        lines.drain(..above);
    }
    let lines: Vec<String> =
        lines.into_iter().map(|line| styled(line).trim_end_matches(' ').to_owned()).collect();
    Some(ScreenText {
        text: lines.join("\n"),
        history: if alternate { 0 } else { u32::try_from(above).unwrap_or(u32::MAX) },
        cols,
        rows,
        cursor_x,
        cursor_y,
        cursor_visible: visible == 1,
        alternate,
        position,
    })
}

/// Garde les couleurs et les styles, et retire tout le reste : liens, jeux de caractères, commandes.
fn styled(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(char) = chars.next() {
        if char != '\x1b' {
            if !char.is_control() || char == '\t' {
                out.push(char);
            }
            continue;
        }
        match chars.next() {
            Some('[') => {
                let mut body = String::new();
                let last = loop {
                    match chars.next() {
                        Some(byte @ '\x40'..='\x7e') => break Some(byte),
                        Some(byte) => body.push(byte),
                        None => break None,
                    }
                };
                let plain = body.chars().all(|c| c.is_ascii_digit() || matches!(c, ';' | ':'));
                if last == Some('m') && plain {
                    out.push_str(&format!("\x1b[{body}m"));
                }
            }
            // Chaîne : jusqu'à BEL ou ESC \.
            Some(']' | 'P' | '_' | '^' | 'X') => {
                while let Some(char) = chars.next() {
                    if char == '\x07' {
                        break;
                    }
                    if char == '\x1b' {
                        chars.next();
                        break;
                    }
                }
            }
            Some('(' | ')' | '*' | '+') => {
                chars.next();
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_is_separated_from_its_history() {
        let output = "2 1 1 0 80 2\nvieux\nligne   \n$ \n";
        let screen = parse(output, 7).unwrap();
        assert_eq!(screen.text, "vieux\nligne\n$");
        assert_eq!((screen.history, screen.cols, screen.rows), (1, 80, 2));
        assert_eq!((screen.cursor_x, screen.cursor_y, screen.position), (2, 1, 7));
        assert!(screen.cursor_visible && !screen.alternate);
    }

    #[test]
    fn a_full_screen_program_has_no_history() {
        let screen = parse("0 0 0 1 80 1\n$ vim\nfichier\n", 0).unwrap();
        assert_eq!((screen.text.as_str(), screen.history), ("fichier", 0));
        assert!(screen.alternate && !screen.cursor_visible);
        assert_eq!(parse("rien", 0), None);
    }

    #[test]
    fn only_styles_are_kept() {
        let line =
            "\x1b[1;38:5:2mvert\x1b[0m\x1b]8;;http://x\x1b\\lien\x1b]8;;\x07\x0e\x1b(0q\x1b[2J.";
        assert_eq!(styled(line), "\x1b[1;38:5:2mvert\x1b[0mlienq.");
        assert_eq!(styled("fin\x1b[3"), "fin");
    }
}
