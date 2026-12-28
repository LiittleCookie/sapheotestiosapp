//! Effort conseillé d'après le texte d'une demande : des mots, sans IA ni réseau. Dans le doute,
//! rien.

use merja_protocol::launch::{AdviceReason, EffortStep};

use AdviceReason::{
    Bug, Design, Draft, EdgeCases, Feature, Large, Performance, Question, Refactor, Security,
    SmallChange, Tests,
};

/// Au-delà, une demande n'est plus un détail parce qu'elle cite une couleur.
const LONG: usize = 60;
const QUESTION: usize = 25;

/// Mots qui disent à eux seuls ce qui est demandé.
const CLEAR: &[(AdviceReason, &[&str])] = &[
    (
        SmallChange,
        &[
            "renomme",
            "renommer",
            "renommez",
            "rename",
            "faute",
            "fautes",
            "typo",
            "typos",
            "orthographe",
        ],
    ),
    (Draft, &["brouillon", "draft", "ebauche"]),
    (
        Bug,
        &[
            "bug",
            "bugs",
            "bogue",
            "bogues",
            "plante",
            "plantage",
            "crash",
            "crashes",
            "broken",
            "ne marche pas",
            "ne marche plus",
            "ne fonctionne pas",
            "ne fonctionne plus",
            "doesn t work",
            "does not work",
            "not working",
        ],
    ),
    (
        EdgeCases,
        &[
            "cas limite",
            "cas limites",
            "cas particuliers",
            "edge case",
            "edge cases",
            "corner case",
            "corner cases",
        ],
    ),
    (
        Refactor,
        &[
            "refactorise",
            "refactoriser",
            "refactorisez",
            "refactorisation",
            "refactor",
            "refactoring",
            "migration",
            "migre",
            "migrer",
            "migrate",
        ],
    ),
    (Tests, &["test", "tests", "teste", "tester", "testez"]),
    (
        Design,
        &["architecture", "architecturer", "architect", "concevoir", "concois", "system design"],
    ),
    (
        Security,
        &[
            "securite",
            "securise",
            "securiser",
            "security",
            "secure",
            "vulnerabilite",
            "vulnerability",
            "faille",
            "failles",
        ],
    ),
    (
        Performance,
        &[
            "performance",
            "performances",
            "optimise",
            "optimiser",
            "optimisez",
            "optimize",
            "latence",
            "latency",
        ],
    ),
    (
        Large,
        &[
            "plusieurs fichiers",
            "plusieurs parties",
            "plusieurs modules",
            "plusieurs services",
            "toute l application",
            "tout le projet",
            "de zero",
            "de bout en bout",
            "from scratch",
            "end to end",
            "entire",
            "whole project",
            "whole app",
            "multiple files",
            "refonte",
            "rewrite",
            "reecris",
            "reecrire",
        ],
    ),
];

/// Mots qui orientent sans suffire : deux d'entre eux qui se contredisent ne disent rien.
const WEAK: &[(AdviceReason, &[&str])] = &[
    (
        SmallChange,
        &["texte", "couleur", "couleurs", "libelle", "wording", "color", "colour", "label"],
    ),
    (
        Feature,
        &[
            "ajoute",
            "ajouter",
            "ajoutez",
            "add",
            "cree",
            "creer",
            "creez",
            "create",
            "implemente",
            "implementer",
            "implement",
            "fonction",
            "fonctionnalite",
            "function",
            "feature",
        ],
    ),
    (Performance, &["lent", "lente", "slow"]),
];

/// Des noms d'objets, et non ce qui est demandé.
const NAMES: &[&str] =
    &["bug tracker", "bugtracker", "bug tracking", "suivi de bugs", "suivi des bugs"];

fn step(reason: AdviceReason) -> EffortStep {
    match reason {
        SmallChange | Draft | Question => EffortStep::Light,
        Feature => EffortStep::Medium,
        Bug | EdgeCases | Refactor | Tests => EffortStep::Strong,
        Design | Security | Performance | Large => EffortStep::Stronger,
    }
}

/// Minuscules sans accents, mot par mot.
fn words(text: &str) -> Vec<String> {
    let plain: String = text
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    plain.split_whitespace().map(str::to_owned).collect()
}

/// Où cette expression commence, mots entiers.
fn places(words: &[String], phrase: &str) -> Vec<usize> {
    let phrase: Vec<&str> = phrase.split(' ').collect();
    let found = words.windows(phrase.len()).enumerate();
    found.filter(|(_, window)| window.iter().eq(phrase.iter())).map(|(at, _)| at).collect()
}

/// « Dans le module de sécurité » dit où, pas quoi ; « sans tests » dit ce qui n'est pas demandé.
fn aside(words: &[String], at: usize) -> bool {
    let before = |count: usize| at.checked_sub(count).map(|index| words[index].as_str());
    let place = |word: Option<&str>| matches!(word, Some("dans" | "in"));
    let article = matches!(
        before(1),
        Some("le" | "la" | "les" | "l" | "un" | "une" | "the" | "a" | "mes" | "nos")
    );
    place(before(1))
        || article && place(before(2))
        || matches!(before(1), Some("sans" | "without" | "no"))
        || matches!((before(2), before(1)), (Some("pas"), Some("de" | "d")))
}

fn found(words: &[String], table: &[(AdviceReason, &[&str])]) -> Vec<AdviceReason> {
    let has = |phrase: &str| places(words, phrase).into_iter().any(|at| !aside(words, at));
    let cited = table.iter().filter(|(_, phrases)| phrases.iter().any(|phrase| has(phrase)));
    cited.map(|(reason, _)| *reason).collect()
}

/// Niveau relatif et raison, ou rien.
#[must_use]
pub fn advise(text: &str) -> Option<(EffortStep, AdviceReason)> {
    let mut words = words(text);
    if words.len() < 2 {
        return None;
    }
    for name in NAMES {
        for at in places(&words, name).into_iter().rev() {
            words.drain(at..at + name.split(' ').count());
        }
    }
    // Entre deux signaux nets, le plus exigeant l'emporte.
    let clear = found(&words, CLEAR);
    if let Some(reason) =
        clear.into_iter().reduce(|best, next| if step(next) > step(best) { next } else { best })
    {
        return Some((step(reason), reason));
    }
    let weak = found(&words, WEAK);
    if let Some(&reason) = weak.first() {
        let agreed = weak.iter().all(|other| step(*other) == step(reason));
        let detail = step(reason) == EffortStep::Light && words.len() > LONG;
        return (agreed && !detail).then(|| (step(reason), reason));
    }
    const ASKS: [&str; 12] = [
        "pourquoi", "comment", "quel", "quelle", "quels", "quelles", "est", "ou", "what", "how",
        "why", "where",
    ];
    let asked = text.trim_end().ends_with('?') && ASKS.contains(&words.first()?.as_str());
    (asked && words.len() <= QUESTION).then_some((EffortStep::Light, Question))
}

#[cfg(test)]
mod tests {
    use super::*;
    use EffortStep::{Light, Medium, Strong, Stronger};

    #[test]
    fn a_request_gets_the_level_its_words_call_for() {
        let cases = [
            ("Renomme la variable total", Some((Light, SmallChange))),
            ("fix the typo in the README", Some((Light, SmallChange))),
            ("Change la couleur du bouton", Some((Light, SmallChange))),
            ("Fais un brouillon de mail au client", Some((Light, Draft))),
            ("Pourquoi ce dossier est vide ?", Some((Light, Question))),
            ("what does this script do?", Some((Light, Question))),
            ("Ajoute un bouton d'export en CSV", Some((Medium, Feature))),
            ("Il y a un bug quand le panier est vide", Some((Strong, Bug))),
            ("Le formulaire ne marche plus", Some((Strong, Bug))),
            ("Pense aux cas limites du calcul", Some((Strong, EdgeCases))),
            ("REFACTORISE ce module", Some((Strong, Refactor))),
            ("Écris des tests pour le panier", Some((Strong, Tests))),
            ("Prépare la migration de la base", Some((Strong, Refactor))),
            ("Propose une architecture pour les notifications", Some((Stronger, Design))),
            ("Vérifie la sécurité de la connexion", Some((Stronger, Security))),
            ("Optimise les requêtes du tableau de bord", Some((Stronger, Performance))),
            ("La page est très lente", Some((Stronger, Performance))),
            ("Refonte de la facturation sur plusieurs fichiers", Some((Stronger, Large))),
        ];
        for (text, expected) in cases {
            assert_eq!(advise(text), expected, "{text}");
        }
    }

    #[test]
    fn the_most_demanding_clear_signal_wins() {
        assert_eq!(advise("Renomme la fonction et ajoute des tests"), Some((Strong, Tests)));
        assert_eq!(advise("Corrige ce bug de sécurité"), Some((Stronger, Security)));
    }

    #[test]
    fn a_word_naming_a_place_or_an_object_is_not_the_task() {
        for text in [
            "corrige la faute dans le bug tracker",
            "Corrige la faute dans les tests",
            "fix a typo in the security page",
            "renomme ce champ du suivi des bugs",
            "corrige la faute, sans tests",
        ] {
            assert_eq!(advise(text), Some((Light, SmallChange)), "{text}");
        }
    }

    #[test]
    fn doubt_gives_no_advice() {
        let long = "change la couleur ".to_owned() + &"et regarde aussi le reste ".repeat(15);
        for text in [
            "",
            "   ",
            "bug",
            "Fais ce qui est prévu",
            "Ajoute de la couleur",
            "Le serveur est à quel endroit",
            "débogage des attestations",
            long.as_str(),
        ] {
            assert_eq!(advise(text), None, "{text}");
        }
    }
}
