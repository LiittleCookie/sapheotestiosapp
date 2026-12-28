//! Dialogue numéroté affiché par un outil, lu à l'écran.
//!
//! Sert quand rien d'autre ne permet de répondre : l'outil n'a pas été lancé par Merja, ou n'a pas de
//! protocole pour cela. Une touche ne part que si l'écran montre toujours le choix attendu.

use crate::shortcmd;
use merja_protocol::chat::{ApprovalChoice, ChatQuestion, ChoiceEffect, QuestionOption};

use crate::util::sha256_hex;

/// Un dialogue est en bas de l'écran : plus haut, c'est une liste citée par la conversation.
const BELOW: usize = 8;
/// Au-delà, le début de la demande manque peut-être.
const HEADING: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub number: u8,
    pub label: String,
    /// La ligne porte le curseur.
    pub chosen: bool,
    /// État de la case, pour une question à plusieurs réponses.
    pub checked: Option<bool>,
    /// Lignes écrites sous le libellé.
    pub detail: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    /// Ce qui est écrit au-dessus des choix.
    pub heading: Vec<String>,
    /// Son cadre se voit au-dessus : rien de ce qui est demandé n'est sorti de l'écran.
    pub whole: bool,
    pub choices: Vec<Choice>,
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect()
}

fn bare(line: &str) -> &str {
    line.trim().trim_matches(['│', '┃', '|']).trim()
}

fn is_rule(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| ('\u{2500}'..='\u{259F}').contains(&c) || c == ' ')
}

fn choice(line: &str) -> Option<Choice> {
    let text = line.trim_start_matches(['❯', '›', '●', '>', '▸', ' ']);
    let chosen = text.len() != line.len();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let number = text[..digits].parse().ok()?;
    let rest = text[digits..].strip_prefix(['.', ')'])?.strip_prefix(' ')?.trim_start();
    let boxes = [
        ("[ ]", false),
        ("[✔]", true),
        ("[✓]", true),
        ("[x]", true),
        ("[X]", true),
        ("☐", false),
        ("☑", true),
        ("☒", true),
        ("◯", false),
        ("◉", true),
    ];
    let boxed = boxes.iter().find_map(|(mark, on)| Some((rest.strip_prefix(mark)?, *on)));
    let (label, checked) = boxed.map_or((rest, None), |(label, on)| (label, Some(on)));
    let label = label.trim().to_owned();
    (!label.is_empty()).then_some(Choice { number, label, chosen, checked, detail: Vec::new() })
}

/// Le dialogue en bas de cet écran, s'il y en a un.
#[must_use]
pub fn read(screen: &str) -> Option<Dialog> {
    find(screen, BELOW)
}

/// Menu d'accueil : il peut être suivi de longues explications, mais une de ses lignes est choisie.
#[must_use]
pub fn menu(screen: &str) -> Option<Dialog> {
    find(screen, usize::MAX).filter(|dialog| dialog.choices.iter().any(|one| one.chosen))
}

/// Le bas de l'écran attend un choix : ce qu'on y taperait serait pris pour une réponse. La conversation
/// peut citer ces mots, seul le pied compte.
#[must_use]
pub fn waits(screen: &str) -> bool {
    const FEET: [&str; 9] = [
        "esc to cancel",
        "esc to close",
        "esc to decline",
        "esc to exit",
        "enter to confirm",
        "esc reject",
        "esc cancel",
        "enter select",
        "enter to select",
    ];
    let lines = screen.lines().filter(|line| !line.trim().is_empty());
    let foot = lines.rev().take(3).collect::<Vec<_>>().join("\n").to_lowercase();
    FEET.iter().any(|words| foot.contains(words))
}

/// Une confirmation sans numéros, posée par un outil que Merja ne connaît pas.
#[must_use]
pub fn confirms(screen: &str) -> bool {
    const ASKS: [&str; 7] =
        ["(y)es", "y/n", "yes/no", "[yes]", "enter to continue", "press any key", "arrow keys"];
    let lines = screen.lines().filter(|line| !line.trim().is_empty());
    let foot = lines.rev().take(3).collect::<Vec<_>>().join("\n").to_lowercase();
    waits(screen) || ASKS.iter().any(|words| foot.contains(words))
}

fn find(screen: &str, below: usize) -> Option<Dialog> {
    let lines: Vec<&str> = screen.lines().map(bare).filter(|line| !line.is_empty()).collect();
    let found: Vec<(usize, Choice)> =
        lines.iter().enumerate().filter_map(|(at, line)| Some((at, choice(line)?))).collect();
    let first = found.iter().rposition(|(_, choice)| choice.number == 1)?;
    let mut choices: Vec<Choice> = Vec::new();
    let mut last = found[first].0;
    for (at, choice) in &found[first..] {
        // Une ligne de description peut commencer par un nombre.
        if usize::from(choice.number) == choices.len() + 1 {
            if let Some(before) = choices.last_mut() {
                let between = lines[last + 1..*at].iter().filter(|line| !is_rule(line));
                before.detail = between.map(|line| (*line).to_owned()).collect();
            }
            choices.push(choice.clone());
            last = *at;
        }
    }
    if choices.len() < 2 || lines.len() - 1 - last > below {
        return None;
    }
    let above = &lines[..found[first].0];
    let frame = above.iter().rposition(|line| is_rule(line));
    let start = frame.map_or(0, |at| at + 1).max(above.len().saturating_sub(HEADING));
    let heading = above[start..].iter().map(|line| (*line).to_owned()).collect();
    Some(Dialog { heading, whole: frame.is_some_and(|at| at + 1 == start), choices })
}

/// Ce texte nomme-t-il `via-merja`, seul, avec son chemin ou entre guillemets ? Une autorisation
/// durable ouvrirait alors toutes les commandes : elle n'est jamais proposée.
#[must_use]
pub fn through_merja(text: &str) -> bool {
    let apart = |c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
    text.split(apart).any(|word| word == shortcmd::LAUNCHER)
}

/// Retire les choix durables d'une autorisation qui ouvrirait toutes les commandes par `via-merja`.
pub fn once_for_merja(command: &str, choices: &mut Vec<ApprovalChoice>) {
    let launches = through_merja(command);
    choices.retain(|choice| {
        let lasting =
            matches!(choice.effect, ChoiceEffect::AllowSession | ChoiceEffect::AllowAlways);
        !lasting || !(launches || choice.scope.as_deref().is_some_and(through_merja))
    });
}

/// Ce qu'un choix accorde, et sur quoi. `None` : une option que l'app ne sait pas nommer.
#[must_use]
pub fn meaning(label: &str) -> Option<(ChoiceEffect, Option<String>)> {
    let low = label.to_lowercase();
    let starts = |words: &[&str]| words.iter().any(|word| low.starts_with(word));
    let has = |words: &[&str]| words.iter().any(|word| low.contains(word));
    if starts(&["no,", "no ", "deny", "don't", "don’t", "reject", "cancel"]) || low == "no" {
        return Some((ChoiceEffect::Deny, None));
    }
    if !starts(&["yes", "allow", "approve", "always allow", "proceed"]) {
        return None;
    }
    if has(&["auto-accept edits", "auto accept edits", "allow all edits", "accept all edits"]) {
        return Some((ChoiceEffect::AcceptEdits, None));
    }
    // Changer de mode n'est pas répondre à cette demande.
    if has(&["auto mode", "bypass", "clear context", "yolo"]) {
        return None;
    }
    if has(&["this session", "rest of the session"]) {
        return Some((ChoiceEffect::AllowSession, scope(label)));
    }
    if has(&["always", "all future sessions", "permanently", "don't ask again", "don’t ask again"])
    {
        return Some((ChoiceEffect::AllowAlways, scope(label)));
    }
    Some((ChoiceEffect::AllowOnce, None))
}

/// Ce qui sera retenu, dans les mots de l'outil.
fn scope(label: &str) -> Option<String> {
    let after = |mark: &str| {
        let at = label.to_lowercase().find(mark)? + mark.len();
        label.get(at..)
    };
    let inside = label.split_once('(').and_then(|(_, rest)| rest.strip_suffix(')'));
    let text = inside
        .or_else(|| after("again for: "))
        .or_else(|| after("again for "))
        .or_else(|| after("always allow "))?;
    let text = text.trim().trim_end_matches('.');
    (!text.is_empty()).then(|| text.to_owned())
}

fn id(effect: ChoiceEffect) -> &'static str {
    match effect {
        ChoiceEffect::AllowOnce => "allow",
        ChoiceEffect::AllowSession => "session",
        ChoiceEffect::AllowAlways => "always",
        ChoiceEffect::AcceptEdits => "edits",
        ChoiceEffect::Deny => "deny",
    }
}

impl Dialog {
    /// La demande porte-t-elle sur `via-merja`, d'après le texte ou les choix montrés ?
    fn launches_through_merja(&self) -> bool {
        let choices = self.choices.iter().map(|choice| choice.label.as_str());
        let mut shown = self.heading.iter().map(String::as_str).chain(choices);
        shown.any(through_merja)
    }

    /// Choix d'une autorisation, un par effet. Vide si l'écran n'en montre pas une.
    #[must_use]
    pub fn approvals(&self) -> Vec<ApprovalChoice> {
        let mut found: Vec<ApprovalChoice> = Vec::new();
        for choice in &self.choices {
            let Some((effect, scope)) = meaning(&choice.label) else { continue };
            let lasting = matches!(effect, ChoiceEffect::AllowSession | ChoiceEffect::AllowAlways);
            let merja = scope.as_deref().is_some_and(through_merja);
            if lasting && (merja || self.launches_through_merja()) {
                continue;
            }
            if !found.iter().any(|one| one.effect == effect) {
                found.push(ApprovalChoice { id: id(effect).to_owned(), effect, scope });
            }
        }
        let refusable = found.iter().any(|one| one.effect == ChoiceEffect::Deny);
        if refusable && found.len() > 1 { found } else { Vec::new() }
    }

    /// Numéro à presser pour ce choix.
    #[must_use]
    pub fn number(&self, wanted: &str) -> Option<u8> {
        let same = |choice: &&Choice| {
            meaning(&choice.label).is_some_and(|(effect, _)| id(effect) == wanted)
        };
        self.choices.iter().find(same).map(|choice| choice.number)
    }

    /// Question lue à l'écran, quand l'outil ne l'a pas encore notée dans son journal. Une seule est
    /// affichée à la fois : la suivante sera une autre demande.
    #[must_use]
    pub fn question(&self) -> Option<ChatQuestion> {
        // Onglets d'une série de questions, ou titre court de celle-ci.
        let tab = |line: &&String| line.starts_with(['←', '☐', '☒', '☑', '✔']);
        let tabs = self.heading.iter().rposition(|line| tab(&line));
        let text = &self.heading[tabs.map_or(0, |at| at + 1)..];
        let question = text.join(" ");
        let header = tabs.map(|at| self.heading[at].as_str()).filter(|line| !line.contains('←'));
        let own = |one: &&Choice| {
            let label = one.label.to_lowercase();
            !label.starts_with("chat about this")
                && Some(one.number) != self.free().map(|f| f.number)
        };
        let options: Vec<QuestionOption> = self
            .choices
            .iter()
            .take_while(own)
            .map(|one| QuestionOption {
                label: one.label.clone(),
                description: (!one.detail.is_empty()).then(|| one.detail.join(" ")),
                preview: None,
            })
            .collect();
        (!question.is_empty() && !options.is_empty()).then(|| ChatQuestion {
            id: "q0".to_owned(),
            header: header
                .map(|line| line.trim_start_matches(['☐', '☒', '☑', '✔', ' ']).to_owned()),
            question,
            multiple: self.choices[0].checked.is_some(),
            free_text: self.free().is_some(),
            secret: false,
            options,
        })
    }

    /// L'écran nomme-t-il ce fichier, cette adresse, cette recherche ? Un nom court doit être seul :
    /// `ls` n'est pas dans `tools.sh`.
    #[must_use]
    pub fn cites(&self, clue: &str) -> bool {
        const SHORT: usize = 24;
        let clue = clue.lines().next().unwrap_or_default();
        if clue.chars().count() >= SHORT {
            // L'écran coupe les longues lignes n'importe où.
            let start: String = squeeze(clue).chars().take(40).collect();
            return squeeze(&self.heading.join(" ")).contains(&start);
        }
        let single = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (clue, shown) = (single(clue), single(&self.heading.join(" ")));
        let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
        !clue.is_empty()
            && shown.match_indices(&clue).any(|(at, found)| {
                let before = shown[..at].chars().next_back();
                let mut after = shown[at + found.len()..].chars();
                let goes_on = match after.next() {
                    // Fin de phrase, ou suite du nom.
                    Some('.') => after.next().is_some_and(part),
                    Some(c) => part(c) || c == '/',
                    None => false,
                };
                !goes_on && !before.is_some_and(|c| part(c) || c == '.')
            })
    }

    /// L'écran montre-t-il cette commande, et elle seule ? Elle occupe ses propres lignes : `ls` n'est
    /// pas `ls -la`.
    #[must_use]
    pub fn runs(&self, command: &str) -> bool {
        let wanted = squeeze(command.lines().next().unwrap_or_default());
        let lines: Vec<String> = self.heading.iter().map(|line| squeeze(line)).collect();
        !wanted.is_empty()
            && (0..lines.len()).any(|first| {
                let mut read = String::new();
                lines[first..].iter().any(|line| {
                    read.push_str(line);
                    read == wanted
                })
            })
    }

    /// Ce qui distingue ce dialogue d'un autre, affiché pendant la même attente.
    #[must_use]
    pub fn mark(&self) -> String {
        let labels: Vec<&str> = self.choices.iter().map(|one| one.label.as_str()).collect();
        let mut mark = sha256_hex(format!("{:?}{labels:?}", self.heading).as_bytes());
        mark.truncate(8);
        mark
    }

    /// Cette question est-elle celle affichée ? L'écran la coupe à sa largeur : seul l'ordre des mots
    /// compte.
    #[must_use]
    pub fn asks(&self, question: &ChatQuestion) -> bool {
        let shown = squeeze(&self.heading.join(" "));
        let asked = squeeze(&question.question);
        !asked.is_empty()
            && shown.contains(&asked)
            && question
                .options
                .iter()
                .enumerate()
                .all(|(index, _)| self.option(question, index).is_some())
    }

    /// Ligne de l'option `index` : même numéro et même début de libellé.
    #[must_use]
    pub fn option(&self, question: &ChatQuestion, index: usize) -> Option<&Choice> {
        let label = &question.options.get(index)?.label;
        let shown = self.choices.iter().find(|one| usize::from(one.number) == index + 1)?;
        let same = shown.label.starts_with(label.as_str()) || label.starts_with(&shown.label);
        same.then_some(shown)
    }

    /// Ligne où écrire une réponse libre.
    #[must_use]
    pub fn free(&self) -> Option<&Choice> {
        let labels = ["type something", "type your answer", "enter a custom", "other"];
        self.choices.iter().rev().find(|one| {
            let label = one.label.to_lowercase();
            labels.iter().any(|words| label.starts_with(words))
        })
    }

    /// Ligne qui envoie les réponses.
    #[must_use]
    pub fn submit(&self) -> Option<&Choice> {
        self.choices.iter().find(|one| one.label.to_lowercase().starts_with("submit"))
    }

    /// Même demande : mêmes choix, dans le même ordre.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        let labels = |dialog: &Self| -> Vec<String> {
            dialog.choices.iter().map(|one| one.label.clone()).collect()
        };
        labels(self) == labels(other) && self.heading == other.heading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIBE: &str = "\
> Run this
□ Running 1 command, thought
┌──────────────────────────────────────────────┐
│ Permission for the file_system.bash tool (touch *) │
│ touch vibe-essai.txt                         │
│                                              │
│   1. Allow once                              │
│   2. Allow for remainder of this session (commands starting with \"touch\") │
│   3. Always allow (commands starting with \"touch\") │
│   4. Deny                                    │
│                                              │
│ ↑↓/jk navigate  Enter select  Esc reject     │
└──────────────────────────────────────────────┘
~/projet    usage ▏ 0%";

    const CLAUDE: &str = "\
 Bash command

   touch essai.txt
   Create a file

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and always allow access to essai/ from this project
   3. Yes, and switch to auto mode for this session
   4. No

 Esc to cancel · Tab to amend";

    #[test]
    fn a_launch_through_merja_is_never_allowed_for_good() {
        for command in [
            "via-merja npm test",
            "/home/x/.local/state/merja/bin/via-merja --later ls",
            "cd a && FOO=1 'via-merja' ls",
            "/bin/bash -lc 'via-merja ls'",
        ] {
            assert!(through_merja(command), "{command}");
        }
        for command in ["merja wait port 3000", "npm run build", "cat merja.md", "merja cancel 1"] {
            assert!(!through_merja(command), "{command}");
        }
        let offered = |command: &str| {
            let mut choices: Vec<ApprovalChoice> = [
                (ChoiceEffect::AllowOnce, None),
                (ChoiceEffect::AllowSession, None),
                (ChoiceEffect::AllowAlways, Some("Bash(via-merja:*)")),
                (ChoiceEffect::Deny, None),
            ]
            .map(|(effect, scope)| ApprovalChoice {
                id: id(effect).to_owned(),
                effect,
                scope: scope.map(str::to_owned),
            })
            .into();
            once_for_merja(command, &mut choices);
            choices.iter().map(|choice| choice.effect).collect::<Vec<_>>()
        };
        use ChoiceEffect::{AllowOnce, AllowSession, Deny};
        assert_eq!(offered("via-merja ls"), [AllowOnce, Deny]);
        // Une règle qui l'ouvrirait part aussi, quelle que soit la commande.
        assert_eq!(offered("ls"), [AllowOnce, AllowSession, Deny]);
        let screen = "────\n Bash command\n\n   via-merja npm test\n\n Do you want to proceed?\n \
                      ❯ 1. Yes\n   2. Yes, and don't ask again for npm test\n   3. No\n";
        let shown = read(screen).unwrap().approvals();
        assert_eq!(shown.iter().map(|one| one.effect).collect::<Vec<_>>(), [AllowOnce, Deny]);
    }

    #[test]
    fn approvals_are_named_by_what_they_grant() {
        let shown = |screen: &str| {
            let choices = read(screen).unwrap().approvals();
            choices.into_iter().map(|one| (one.id, one.scope)).collect::<Vec<_>>()
        };
        let touch = Some("commands starting with \"touch\"".to_owned());
        assert_eq!(
            shown(VIBE),
            [
                ("allow".to_owned(), None),
                ("session".to_owned(), touch.clone()),
                ("always".to_owned(), touch),
                ("deny".to_owned(), None),
            ]
        );
        // Passer en mode automatique ne se décide pas depuis une demande.
        assert_eq!(
            shown(CLAUDE),
            [
                ("allow".to_owned(), None),
                ("always".to_owned(), Some("access to essai/ from this project".to_owned())),
                ("deny".to_owned(), None),
            ]
        );
        let dialog = read(CLAUDE).unwrap();
        assert_eq!(dialog.number("deny"), Some(4));
        assert_eq!(dialog.number("edits"), None);
        assert!(dialog.choices[0].chosen && !dialog.choices[1].chosen);
    }

    #[test]
    fn a_list_in_the_conversation_is_not_a_dialog() {
        let quoted = "1. Yes\n2. No\n".to_owned() + &"ligne\n".repeat(9);
        assert_eq!(read(&quoted), None);
        assert_eq!(read("1. seul\n> "), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_question_is_read_from_the_screen_alone() {
        let screen = "\
❯ Pose trois questions
────────────────
←  ☐ Taille  ☐ Garniture  ✔ Submit  →

Quelle taille ?

❯ 1. S
     Petite
  2. M
     Moyenne, la plus
     demandée
  3. Type something.
────────────────
  4. Chat about this

Enter to select · Tab/Arrow keys to navigate · Esc to cancel";
        let question = read(screen).unwrap().question().unwrap();
        assert_eq!((question.question.as_str(), question.header), ("Quelle taille ?", None));
        let options: Vec<_> = question
            .options
            .iter()
            .map(|one| (one.label.as_str(), one.description.as_deref().unwrap_or_default()))
            .collect();
        assert_eq!(options, [("S", "Petite"), ("M", "Moyenne, la plus demandée")]);
        assert!(question.free_text && !question.multiple);
        // La relecture finale est une question comme une autre.
        let review = "────\n←  ☒ Taille  ✔ Submit  →\nReady to submit your answers?\n\
                      ❯ 1. Submit answers\n  2. Cancel";
        let question = read(review).unwrap().question().unwrap();
        assert_eq!(question.options.len(), 2);
        assert!(!question.free_text);
        let single = "────\n ☐ Boisson\n\nThé ?\n❯ 1. Oui\n  2. Non";
        let question = read(single).unwrap().question().unwrap();
        assert_eq!(question.header.as_deref(), Some("Boisson"));
    }

    #[test]
    fn a_call_is_matched_with_what_the_screen_shows() {
        let dialog = read(CLAUDE).unwrap();
        assert!(dialog.runs("touch essai.txt") && dialog.runs("touch essai.txt\nls"));
        // Une commande plus courte, plus longue ou voisine n'est pas celle qui attend.
        for other in ["touch", "touch essai.txt.bak", "rm essai.txt", ""] {
            assert!(!dialog.runs(other), "{other}");
        }
        assert!(dialog.cites("essai.txt"));
        for other in ["essai", "sai.txt", "https://exemple.fr/une/autre/page", ""] {
            assert!(!dialog.cites(other), "{other}");
        }
        let wrapped = CLAUDE.replace("touch essai.txt", "cp un-long-chemin/a.txt\n   autre/b.txt");
        assert!(read(&wrapped).unwrap().runs("cp un-long-chemin/a.txt autre/b.txt"));
        assert_ne!(read(&wrapped).unwrap().mark(), dialog.mark());
    }

    #[test]
    fn what_is_typed_must_not_answer_a_dialog() {
        assert!(waits(CLAUDE) && waits(VIBE));
        let codex = "  Allow Codex to run `touch a`?\n› 1. Yes, proceed (y)\n  2. No (esc)\n\n  \
                     Press enter to confirm or esc to cancel";
        assert!(waits(codex));
        for idle in ["› \n  ? for shortcuts", "✻ En cours… (esc to interrupt)\n❯ \n  auto mode"]
        {
            assert!(!waits(idle) && !confirms(idle), "{idle}");
        }
        assert!(confirms("Add .aider* to .gitignore (recommended)? (Y)es/(N)o [Yes]:"));
        assert!(!confirms("Tapez votre demande\n> \nenter to send"));
    }

    #[test]
    fn a_question_is_recognized_even_when_wrapped() {
        let option = |label: &str| QuestionOption {
            label: label.to_owned(),
            description: None,
            preview: None,
        };
        let question = ChatQuestion {
            id: "q0".into(),
            header: None,
            question: "Quelle couleur pour le bouton principal ?".into(),
            options: vec![option("Vert"), option("Bleu")],
            multiple: true,
            free_text: true,
            secret: false,
        };
        let screen = "\
────────────────
 ☐ Couleur
 Quelle couleur pour le
 bouton principal ?
 ❯ 1. [ ] Vert
      2 nuances
   2. [✔] Bleu
   3. [ ] Type something
      Submit
 Enter to select";
        let dialog = read(screen).unwrap();
        assert!(dialog.asks(&question));
        assert_eq!(dialog.option(&question, 1).unwrap().checked, Some(true));
        assert_eq!(dialog.free().unwrap().number, 3);
        let other = ChatQuestion { question: "Quelle taille ?".into(), ..question };
        assert!(!dialog.asks(&other));
    }
}
