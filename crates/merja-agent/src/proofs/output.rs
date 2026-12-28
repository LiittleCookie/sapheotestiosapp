//! Ce que la sortie d'un contrôle dit : des comptes, des échecs annoncés, ou rien qui ait tourné.

use merja_protocol::proofs::ProofKind;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub passed: u32,
    pub failed: u32,
    pub skipped: u32,
}

/// Le nombre écrit juste avant l'un de ces mots.
fn before(line: &str, words: &[&str]) -> Option<u32> {
    let mut last = None;
    let mut total = None;
    for token in line.split_whitespace() {
        let word = token.trim_end_matches([',', ';', '|', ')', '.']);
        if let Some(count) = last.filter(|_| words.contains(&word)) {
            total = Some(total.unwrap_or(0_u32).saturating_add(count));
        }
        last = token.trim_start_matches('(').parse::<u32>().ok();
    }
    total
}

fn of(line: &str) -> Counts {
    Counts {
        passed: before(line, &["passed", "passing"]).unwrap_or(0),
        failed: before(line, &["failed", "failing", "error", "errors"]).unwrap_or(0),
        skipped: before(line, &["skipped", "ignored", "pending"]).unwrap_or(0),
    }
}

/// La ligne de bilan d'un lanceur de tests connu.
fn summary(line: &str) -> Option<Counts> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("test result: ") {
        return Some(of(rest));
    }
    // vitest « Tests  1 failed | 20 passed (21) », jest « Tests:  1 failed, 20 passed, 21 total ».
    if let Some(at) = line.find("Tests ").or_else(|| line.find("Tests:")) {
        let rest = line[at + 6..].trim_start();
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            return Some(of(rest));
        }
    }
    // pytest « === 3 passed in 0.12s === », playwright « 5 passed (10.2s) », mocha « 3 passing ».
    let bare = line.trim_matches('=').trim();
    let mut words = bare.split_whitespace();
    words.next()?.parse::<u32>().ok()?;
    let word = words.next()?.trim_end_matches(',');
    let rest: Vec<&str> = words.collect();
    // « in 0.12s », et non « 1 error in config ».
    let lasted = rest.first() == Some(&"in")
        && rest.get(1).is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    let timed = rest.is_empty()
        || rest.first().is_some_and(|w| w.starts_with('('))
        || lasted
        || rest.windows(2).any(|w| {
            w[0] == "in" && w[1].ends_with('s') && w[1].starts_with(|c: char| c.is_ascii_digit())
        });
    let known = ["passed", "failed", "passing", "failing", "skipped", "pending", "error", "errors"];
    (timed && known.contains(&word)).then(|| of(bare))
}

fn add(total: &mut Option<Counts>, more: Counts) {
    let total = total.get_or_insert_default();
    total.passed = total.passed.saturating_add(more.passed);
    total.failed = total.failed.saturating_add(more.failed);
    total.skipped = total.skipped.saturating_add(more.skipped);
}

/// `node --test` : « # pass 12 » ou « ℹ pass 12 ».
fn node(text: &str) -> Option<Counts> {
    let mut total = None;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some("#" | "ℹ"), Some(key), Some(count), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        let Ok(count) = count.parse::<u32>() else { continue };
        let mut one = Counts::default();
        match key {
            "pass" => one.passed = count,
            "fail" => one.failed = count,
            "skipped" => one.skipped = count,
            _ => continue,
        }
        add(&mut total, one);
    }
    total
}

/// `unittest` : « Ran 12 tests in 0.3s », puis « OK » ou « FAILED (failures=1) ».
fn unittest(text: &str) -> Option<Counts> {
    let ran = text.lines().find_map(|line| {
        let rest = line.strip_prefix("Ran ")?;
        rest.split_whitespace().next()?.parse::<u32>().ok().filter(|_| rest.contains(" in "))
    })?;
    let bad = text.lines().find(|line| line.starts_with("FAILED ("));
    let failed = bad.map_or(0, |line| {
        let parts = line.split(['(', ',', ')']).filter_map(|part| part.trim().split_once('='));
        let failures = parts.filter(|(name, _)| matches!(*name, "failures" | "errors"));
        failures.filter_map(|(_, count)| count.parse::<u32>().ok()).sum::<u32>().max(1)
    });
    let ok = text.lines().any(|line| line == "OK" || line.starts_with("OK ("));
    (ok || bad.is_some()).then(|| Counts { passed: ran.saturating_sub(failed), failed, skipped: 0 })
}

/// Bilan chiffré des tests. `None` : la sortie n'en donne pas, ou n'en garde qu'un bout où les tests
/// réussis ne sont pas comptés.
#[must_use]
pub fn counts(text: &str) -> Option<Counts> {
    let told = |line: &str| line.starts_with("# pass ") || line.starts_with("ℹ pass ");
    tally(text).filter(|_| node(text).is_none() || text.lines().any(told))
}

fn tally(text: &str) -> Option<Counts> {
    if let Some(found) = node(text) {
        return Some(found);
    }
    let mut total = None;
    text.lines().filter_map(summary).for_each(|one| add(&mut total, one));
    total.or_else(|| unittest(text))
}

/// La sortie annonce des échecs, quel que soit le code.
#[must_use]
pub fn failure(kind: ProofKind, text: &str) -> bool {
    let has = |mark: &str| text.contains(mark);
    let found = |words: &[&str]| {
        text.lines().any(|line| before(line, words).is_some_and(|count| count > 0))
    };
    let compile = has("error: could not compile") || has("error[E");
    match kind {
        ProofKind::Tests => {
            compile
                || tally(text).is_some_and(|counts| counts.failed > 0)
                || has("test result: FAILED")
                || text.lines().any(|line| {
                    // « 2 failed », sans la suite d'une phrase : « 2 failed logins » n'en est pas.
                    let line = line.trim().trim_end_matches('=').trim_end();
                    let ends = ["failed", "failing"].iter().any(|word| {
                        line.ends_with(word)
                            || [",", " |", " (", " in ", ";"]
                                .iter()
                                .any(|next| line.contains(&format!("{word}{next}")))
                    });
                    ends && before(line, &["failed", "failing"]).is_some_and(|count| count > 0)
                        || line.starts_with("--- FAIL")
                        || line.starts_with("FAIL\t")
                })
        }
        ProofKind::Types => compile || has("error TS") || found(&["error", "errors"]),
        ProofKind::Lint => {
            compile
                || has("error TS")
                || text.lines().any(|line| {
                    (line.contains("problem") || line.starts_with("Found "))
                        && before(line, &["error", "errors"]).is_some_and(|count| count > 0)
                })
        }
        ProofKind::Build => {
            compile || has("Failed to compile") || has("Build failed") || has("error TS")
        }
    }
}

/// Aucun test n'a tourné : un code 0 ne dit alors rien.
#[must_use]
pub fn nothing_ran(text: &str) -> bool {
    if let Some(counts) = tally(text) {
        return counts.passed == 0 && counts.failed == 0;
    }
    let low = text.to_lowercase();
    const NOTHING: [&str; 6] = [
        "no tests found",
        "no test files found",
        "no tests ran",
        "no tests to run",
        "running 0 tests",
        // `make test`, quand un dossier porte ce nom.
        "nothing to be done for",
    ];
    NOTHING.iter().any(|mark| low.contains(mark))
        || low.lines().any(|line| line.starts_with("make") && line.ends_with("is up to date."))
        || (low.contains("[no test files]") && !text.lines().any(|line| line.starts_with("ok ")))
}
