//! Une ligne de commande, lue comme le shell la découpe : quels contrôles elle lance, et ce que vaut
//! son code de sortie pour chacun.

use std::iter::Peekable;
use std::path::{Component, Path, PathBuf};
use std::str::Chars;

use merja_protocol::proofs::ProofKind;

const LABEL: usize = 80;
/// Commandes l'une dans l'autre (`bash -c`), au plus.
const NESTED: u8 = 3;

#[derive(Debug, Default, Clone, PartialEq)]
struct Simple {
    words: Vec<String>,
    /// Fichiers où la sortie est redirigée.
    outputs: Vec<String>,
    heredoc: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Run(Simple),
    And,
    Or,
    Then,
    Pipe,
    Background,
    Open,
    Close,
}

struct Lexer<'a> {
    chars: Peekable<Chars<'a>>,
    nodes: Vec<Node>,
    command: Simple,
    word: Option<String>,
    /// Le prochain mot est la cible d'une redirection.
    target: Option<Target>,
    /// Délimiteurs des textes joints, dont le corps commence à la ligne suivante.
    pending: Vec<String>,
}

#[derive(Clone, Copy)]
enum Target {
    Output,
    Ignored,
    Heredoc,
}

impl Lexer<'_> {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else { return };
        match self.target.take() {
            Some(Target::Output) => self.command.outputs.push(word),
            Some(Target::Heredoc) => self.pending.push(word),
            Some(Target::Ignored) => {}
            None => self.command.words.push(word),
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        let command = std::mem::take(&mut self.command);
        if !command.words.is_empty() || !command.outputs.is_empty() {
            self.nodes.push(Node::Run(command));
        }
    }

    fn operator(&mut self, node: Node) {
        self.end_command();
        // Un saut de ligne après un opérateur, ou un `;` en trop, ne sépare rien.
        let after_command = matches!(self.nodes.last(), Some(Node::Run(_) | Node::Close));
        if matches!(node, Node::Open | Node::Close) || after_command {
            if node == Node::Close && self.nodes.last() == Some(&Node::Then) {
                self.nodes.pop();
            }
            self.nodes.push(node);
        }
    }

    /// Le corps d'un texte joint n'est pas une commande.
    fn skip_bodies(&mut self) {
        for end in std::mem::take(&mut self.pending) {
            loop {
                let mut line = String::new();
                let mut more = false;
                for c in self.chars.by_ref() {
                    if c == '\n' {
                        more = true;
                        break;
                    }
                    line.push(c);
                }
                if line.trim() == end || !more {
                    break;
                }
            }
        }
    }

    /// `$(…)` et `` `…` `` : avalés dans le mot, ce qu'ils lancent ne prouve rien.
    fn substitution(&mut self) {
        let mut inner = Lexer {
            chars: std::mem::replace(&mut self.chars, "".chars().peekable()),
            nodes: Vec::new(),
            command: Simple::default(),
            word: None,
            target: None,
            pending: Vec::new(),
        };
        inner.run(true);
        self.chars = inner.chars;
        self.push('$');
    }

    fn run(&mut self, inside: bool) {
        let mut depth = 0_u32;
        while let Some(c) = self.chars.next() {
            match c {
                '\'' => {
                    self.word.get_or_insert_with(String::new);
                    while let Some(c) = self.chars.next().filter(|c| *c != '\'') {
                        self.push(c);
                    }
                }
                '"' => {
                    self.word.get_or_insert_with(String::new);
                    while let Some(c) = self.chars.next().filter(|c| *c != '"') {
                        if c == '\\' {
                            match self.chars.next() {
                                Some('\n') => {}
                                Some(next @ ('"' | '\\' | '$' | '`')) => self.push(next),
                                Some(next) => {
                                    self.push('\\');
                                    self.push(next);
                                }
                                None => {}
                            }
                        } else if c == '$' && self.chars.next_if_eq(&'(').is_some() {
                            self.substitution();
                        } else {
                            self.push(c);
                        }
                    }
                }
                '\\' => {
                    if let Some(next) = self.chars.next().filter(|next| *next != '\n') {
                        self.push(next);
                    }
                }
                '$' if self.chars.next_if_eq(&'(').is_some() => self.substitution(),
                '`' => {
                    while self.chars.next().is_some_and(|c| c != '`') {}
                    self.push('$');
                }
                '#' if self.word.is_none() => while self.chars.next_if(|c| *c != '\n').is_some() {},
                ' ' | '\t' | '\r' => self.end_word(),
                '\n' => {
                    self.operator(Node::Then);
                    self.skip_bodies();
                }
                ';' => self.operator(Node::Then),
                '&' if self.chars.next_if_eq(&'&').is_some() => self.operator(Node::And),
                '&' if self.chars.peek() == Some(&'>') => self.end_word(),
                '&' => self.operator(Node::Background),
                '|' if self.chars.next_if_eq(&'|').is_some() => self.operator(Node::Or),
                '|' => {
                    let _ = self.chars.next_if_eq(&'&');
                    self.operator(Node::Pipe);
                }
                '(' => {
                    depth += 1;
                    self.operator(Node::Open);
                }
                ')' if depth == 0 && inside => break,
                ')' => {
                    depth = depth.saturating_sub(1);
                    self.operator(Node::Close);
                }
                '>' | '<' => {
                    if self.word.as_ref().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())) {
                        self.word = None;
                    }
                    self.end_word();
                    let mut target = if c == '>' { Target::Output } else { Target::Ignored };
                    if c == '<' && self.chars.next_if_eq(&'<').is_some() {
                        if self.chars.next_if_eq(&'<').is_none() {
                            let _ = self.chars.next_if_eq(&'-');
                            self.command.heredoc = true;
                            target = Target::Heredoc;
                        }
                    } else if self.chars.next_if_eq(&'&').is_some() {
                        target = Target::Ignored;
                    } else {
                        let _ = self.chars.next_if(|c| matches!(c, '>' | '|'));
                    }
                    while self.chars.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
                    self.target = Some(target);
                }
                c => self.push(c),
            }
        }
        self.end_command();
    }
}

fn lex(line: &str) -> Vec<Node> {
    let mut lexer = Lexer {
        chars: line.chars().peekable(),
        nodes: Vec::new(),
        command: Simple::default(),
        word: None,
        target: None,
        pending: Vec::new(),
    };
    lexer.run(false);
    if lexer.nodes.last() == Some(&Node::Then) {
        lexer.nodes.pop();
    }
    lexer.nodes
}

/// Un contrôle lancé par la ligne.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub kind: ProofKind,
    pub label: String,
    /// Le lanceur et son script (`npm test`, `cargo test`) : l'un ne répond pas pour l'autre.
    pub runner: String,
    pub partial: bool,
    /// `None` : dossier qu'on ne sait pas suivre.
    pub dir: Option<PathBuf>,
    /// Un code 0 de la ligne prouve que ce contrôle a réussi.
    pub ok: bool,
    /// Un code non nul de la ligne est celui de ce contrôle.
    pub ko: bool,
    /// Ce qui entoure le code qu'un `echo $?` affiche juste après lui, et s'il en est la preuve.
    pub echo: Option<(String, String)>,
    /// Lancé par `via-merja`, qui annonce le code en tête d'une sortie longue.
    pub launcher: bool,
    /// La même ligne écrit dans le dépôt après lui.
    pub written_after: bool,
    pub pytest: bool,
}

fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Les mots sans ce qui ne fait qu'habiller la commande. `true` : passée par `via-merja`.
/// `None` : détachée, sa fin ne sera jamais celle de la ligne.
fn bare(mut words: &[String]) -> Option<(&[String], bool)> {
    let mut launcher = false;
    loop {
        let Some(first) = words.first() else { return Some((words, launcher)) };
        let skip_flags = |words: &[String], valued: &[&str]| {
            let mut at = 1;
            while let Some(word) = words.get(at).filter(|word| word.starts_with('-')) {
                at += if valued.contains(&word.as_str()) { 2 } else { 1 };
            }
            at
        };
        let second = words.get(1).map(String::as_str);
        let skipped = match base(first) {
            _ if assignment(first) => 1,
            "time" | "command" | "exec" | "nohup" | "{" => 1,
            "nice" => skip_flags(words, &["-n"]),
            "ionice" => skip_flags(words, &["-c", "-n"]),
            "stdbuf" | "env" => skip_flags(words, &["-u"]),
            // La durée suit les options.
            "timeout" => skip_flags(words, &["-k", "-s", "--signal", "--kill-after"]) + 1,
            "xvfb-run" => skip_flags(words, &["-s", "-n", "-e", "-f", "-p", "-w"]),
            "npx" | "bunx" => skip_flags(words, &["-p", "--package"]),
            "pnpm" | "yarn" if matches!(second, Some("exec" | "dlx")) => 2,
            "npm" if second == Some("exec") => {
                2 + usize::from(words.get(2).is_some_and(|word| word == "--"))
            }
            "uv" | "poetry" | "pipenv" if second == Some("run") => 2,
            "via-merja" => {
                launcher = true;
                let mut at = 1;
                while let Some(word) = words.get(at).filter(|word| word.starts_with('-')) {
                    if word == "--later" {
                        return None;
                    }
                    at += if word == "--minutes" { 2 } else { 1 };
                }
                at
            }
            _ => return Some((words, launcher)),
        };
        words = words.get(skipped..).unwrap_or_default();
    }
}

/// Ce qui ne lance rien, ou ne se termine pas.
const NOT_A_RUN: [&str; 17] = [
    "--help",
    "-h",
    "--version",
    "-V",
    "--init",
    "--list",
    "--listTests",
    "--list-tests",
    "--listFiles",
    "--listFilesOnly",
    "--showConfig",
    "--collect-only",
    "--co",
    "--no-run",
    "--dry-run",
    "--watch",
    "--watchAll",
];

const CODE: [&str; 14] = [
    ".js", ".mjs", ".cjs", ".jsx", ".ts", ".mts", ".cts", ".tsx", ".py", ".rs", ".go", ".swift",
    ".vue", ".svelte",
];

/// Un argument qui désigne un seul fichier.
fn one_file(word: &str) -> bool {
    !word.starts_with('-')
        && !word.contains(['*', '{'])
        && (CODE.iter().any(|end| word.ends_with(end)) || word.contains("::"))
}

/// Arguments qui ne sont ni des options ni leurs valeurs.
fn positional<'a>(args: &'a [String], valued: &[&str]) -> Vec<&'a str> {
    let mut kept = Vec::new();
    let mut skip = false;
    for word in args {
        if std::mem::take(&mut skip) || word == "--" {
            continue;
        }
        if word.starts_with('-') {
            skip = valued.contains(&word.as_str());
        } else {
            kept.push(word.as_str());
        }
    }
    kept
}

fn flagged(args: &[String], flags: &[&str]) -> bool {
    args.iter().any(|word| flags.iter().any(|flag| word.split('=').next() == Some(*flag)))
}

const TEST_FILTERS: [&str; 19] = [
    "-t",
    "-k",
    "-g",
    "-m",
    "--grep",
    "--testNamePattern",
    "--test-name-pattern",
    "--testPathPattern",
    "--filter",
    "--shard",
    "--project",
    "--lf",
    "--last-failed",
    "--changed",
    "--only-changed",
    "--onlyChanged",
    "--onlyFailures",
    "--findRelatedTests",
    "-o",
];
const TEST_VALUES: [&str; 8] = [
    "--reporter",
    "--reporters",
    "--config",
    "-c",
    "--root",
    "--maxWorkers",
    "--timeout",
    "--test-reporter",
];

struct Found {
    kind: ProofKind,
    runner: String,
    partial: bool,
    dir: Option<String>,
}

fn found(kind: ProofKind, partial: bool) -> Option<Found> {
    Some(Found { kind, runner: String::new(), partial, dir: None })
}

/// Le script d'un gestionnaire de paquets. Un nom qu'on ne connaît pas n'est pas deviné.
fn script(name: &str) -> Option<(ProofKind, bool)> {
    const NOT: [&str; 9] =
        ["watch", "update", "ui", "debug", "dev", "snapshot", "clean", "setup", "install"];
    if name.split([':', '-', '.']).any(|part| NOT.contains(&part)) {
        return None;
    }
    let exact = [
        ("typecheck", ProofKind::Types),
        ("type-check", ProofKind::Types),
        ("check-types", ProofKind::Types),
        ("check:types", ProofKind::Types),
        ("types", ProofKind::Types),
        ("tsc", ProofKind::Types),
        ("test", ProofKind::Tests),
        ("tests", ProofKind::Tests),
        ("e2e", ProofKind::Tests),
        ("unit", ProofKind::Tests),
        ("lint", ProofKind::Lint),
        ("build", ProofKind::Build),
    ];
    exact.iter().find_map(|(known, kind)| {
        let rest = name.strip_prefix(known)?;
        // `test:unit` n'est qu'une partie des tests.
        (rest.is_empty() || rest.starts_with([':', '-', '.'])).then_some((*kind, !rest.is_empty()))
    })
}

fn package(manager: &str, args: &[String]) -> Option<Found> {
    let (mut at, mut partial, mut dir) = (0, false, None);
    while let Some(word) = args.get(at) {
        let (flag, joined) =
            word.split_once('=').map_or((word.as_str(), None), |(f, v)| (f, Some(v)));
        match flag {
            "--prefix" | "-C" | "--dir" | "--cwd" => {
                dir = joined.map(str::to_owned).or_else(|| args.get(at + 1).cloned());
                at += usize::from(joined.is_none());
            }
            "--filter" | "-F" | "--workspace" | "-w" => {
                partial = true;
                at += usize::from(joined.is_none());
            }
            "workspace" if manager == "yarn" => {
                partial = true;
                at += 1;
            }
            _ if flag.starts_with('-') => {}
            "run" | "run-script" => {}
            _ => break,
        }
        at += 1;
    }
    let name = args.get(at)?;
    let rest = &args[at + 1..];
    if manager == "bun" && name == "test" && args.first().is_some_and(|first| first == "test") {
        return tool("jest", rest);
    }
    let named = match name.as_str() {
        "t" | "tst" if manager == "npm" => Some((ProofKind::Tests, false)),
        name => script(name),
    };
    let Some((kind, suffix)) = named else {
        // `pnpm eslint`, `yarn tsc` : le programme lui-même.
        return (manager != "npm").then(|| tool(name, rest)).flatten();
    };
    if flagged(rest, &NOT_A_RUN) || flagged(args, &["--if-present"]) {
        return None;
    }
    // Ce qui suit le script lui est passé : un nom ou un fichier réduit ce qui tourne.
    let narrowed = flagged(rest, &["--filter", "-w", "--workspace"])
        || (kind == ProofKind::Tests && flagged(rest, &TEST_FILTERS))
        || !positional(rest, &TEST_VALUES).is_empty();
    let runner = format!("{manager} {}", name.split([':', '-', '.']).next().unwrap_or(name));
    Some(Found { kind, runner, partial: partial || suffix || narrowed, dir })
}

fn cargo(args: &[String]) -> Option<Found> {
    let args = match args.first() {
        Some(toolchain) if toolchain.starts_with('+') => &args[1..],
        _ => args,
    };
    let (mut sub, mut rest) = (args.first()?.as_str(), &args[1..]);
    if sub == "nextest" && rest.first().is_some_and(|word| word == "run") {
        (sub, rest) = ("test", &rest[1..]);
    }
    let kind = match sub {
        "test" | "t" => ProofKind::Tests,
        "check" | "c" => ProofKind::Types,
        "clippy" => ProofKind::Lint,
        "build" | "b" => ProofKind::Build,
        _ => return None,
    };
    const VALUES: [&str; 13] = [
        "--features",
        "-F",
        "--target",
        "--manifest-path",
        "--profile",
        "--target-dir",
        "-j",
        "--jobs",
        "--color",
        "--message-format",
        "--test-threads",
        "-D",
        "-W",
    ];
    let narrowed = flagged(
        rest,
        &[
            "-p",
            "--package",
            "--exclude",
            "--lib",
            "--bin",
            "--test",
            "--example",
            "--doc",
            "--bench",
            "--skip",
            "--exact",
            "--ignored",
        ],
    ) || (kind == ProofKind::Tests
        && !positional(rest, &[&VALUES[..], &["-A"]].concat()).is_empty());
    let manifest = rest.iter().position(|word| word == "--manifest-path");
    let dir = manifest
        .and_then(|at| rest.get(at + 1))
        .map(|path| Path::new(path).parent().unwrap_or(Path::new("")).display().to_string());
    Some(Found { kind, runner: format!("cargo {sub}"), partial: narrowed, dir })
}

/// Un outil lancé sans script.
fn tool(name: &str, args: &[String]) -> Option<Found> {
    let name = base(name);
    if flagged(args, &NOT_A_RUN) {
        return None;
    }
    let first = args.first().map(String::as_str);
    let after = args.get(1..).unwrap_or_default();
    let file = args.iter().any(|word| one_file(word));
    let tests = |args: &[String]| {
        let narrowed = flagged(args, &TEST_FILTERS) || !positional(args, &TEST_VALUES).is_empty();
        found(ProofKind::Tests, narrowed)
    };
    match (name, first) {
        ("cargo", _) => cargo(args),
        ("vitest", Some("watch" | "dev" | "bench" | "list" | "init")) => None,
        ("vitest" | "jest" | "mocha" | "ava" | "vitest.js", _) if flagged(args, &["-w"]) => None,
        ("vitest", Some("run")) => tests(after),
        ("vitest" | "jest" | "mocha" | "ava" | "pytest", _) => tests(args),
        ("playwright", Some("test")) => tests(after),
        ("node", _) if flagged(args, &["--test"]) => {
            let files = positional(args, &TEST_VALUES);
            let narrowed = flagged(args, &TEST_FILTERS) || files.iter().any(|file| one_file(file));
            found(ProofKind::Tests, narrowed)
        }
        ("python" | "python3", Some("-m")) => match args.get(1).map(String::as_str) {
            Some("pytest") => tests(&args[2..]),
            Some("unittest") => {
                let rest: Vec<String> =
                    args[2..].iter().filter(|word| *word != "discover").cloned().collect();
                tests(&rest)
            }
            Some("mypy") => found(ProofKind::Types, file),
            Some("ruff") => tool("ruff", &args[2..]),
            _ => None,
        },
        ("go", Some("test")) => {
            let all = after.iter().any(|word| word == "./...");
            found(ProofKind::Tests, !all || flagged(after, &["-run", "-short"]))
        }
        ("go", Some("build")) => found(ProofKind::Build, !after.iter().any(|w| w == "./...")),
        ("deno" | "swift" | "flutter" | "dotnet", Some("test")) => tests(after),
        ("deno", Some("check")) => found(ProofKind::Types, file),
        ("deno" | "flutter", Some("lint" | "analyze")) => found(ProofKind::Lint, file),
        ("swift" | "flutter" | "dotnet", Some("build")) => found(ProofKind::Build, false),
        ("tsc" | "vue-tsc", _) if flagged(args, &["-w"]) => None,
        ("tsc" | "vue-tsc" | "mypy" | "pyright" | "svelte-check", _) => {
            found(ProofKind::Types, file)
        }
        ("astro", Some("check")) => found(ProofKind::Types, false),
        ("eslint" | "oxlint" | "stylelint", _) => found(ProofKind::Lint, file),
        ("ruff", Some("check")) => found(ProofKind::Lint, file),
        ("biome", Some("check" | "lint" | "ci")) => found(ProofKind::Lint, file),
        ("next", Some("lint")) => found(ProofKind::Lint, false),
        ("next" | "vite" | "astro" | "nuxt" | "turbo", Some("build")) => {
            found(ProofKind::Build, flagged(after, &["--filter"]))
        }
        ("turbo", Some("run")) => {
            let (kind, suffix) = script(args.get(1)?)?;
            found(kind, suffix || flagged(args, &["--filter"]))
        }
        // `-i` ignore les échecs, `-n` ne lance rien.
        ("make" | "gmake" | "just", _) if !flagged(args, &["-i", "-n", "--ignore-errors"]) => {
            let targets = positional(args, &["-C", "-f", "-j", "--directory"]);
            let mut targets = targets.into_iter().filter(|word| !assignment(word));
            let (target, None) = (targets.next()?, targets.next()) else { return None };
            let (kind, partial) = script(target)?;
            let at = args.iter().position(|word| matches!(word.as_str(), "-C" | "--directory"));
            let dir = at.and_then(|at| args.get(at + 1)).cloned();
            Some(Found { kind, runner: String::new(), partial, dir })
        }
        _ => None,
    }
}

fn recognise(words: &[String]) -> Option<Found> {
    let (first, args) = words.split_first()?;
    match base(first) {
        manager @ ("npm" | "pnpm" | "yarn" | "bun") => package(manager, args),
        name => {
            let mut found = tool(first, args)?;
            if found.runner.is_empty() {
                let module = args.get(1).filter(|_| args.first().is_some_and(|a| a == "-m"));
                let program = module.map_or(name, String::as_str);
                let sub = args.first().filter(|_| matches!(name, "go" | "deno" | "swift"));
                found.runner =
                    sub.map_or_else(|| program.to_owned(), |sub| format!("{program} {sub}"));
            }
            Some(found)
        }
    }
}

/// `bash -c "…"`, ou la ligne entière que `via-merja` passe à un shell : le texte, et `pipefail`.
fn nested(words: &[String], launcher: bool) -> Option<(&str, bool)> {
    let (first, args) = words.split_first()?;
    if launcher && args.is_empty() && first.trim().contains(char::is_whitespace) {
        return Some((first, false));
    }
    if !matches!(base(first), "bash" | "sh" | "zsh") {
        return None;
    }
    let at =
        args.iter().position(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('c'))?;
    // `-n` : la syntaxe est lue, rien n'est lancé.
    if args[..=at]
        .iter()
        .any(|word| word.starts_with('-') && !word.starts_with("--") && word.contains('n'))
    {
        return Some(("", false));
    }
    let pipefail = args[..at].iter().any(|word| word == "pipefail");
    Some((args.get(at + 1)?, pipefail))
}

const CONTROL: [&str; 14] = [
    "if", "then", "else", "elif", "fi", "while", "until", "for", "do", "done", "case", "esac",
    "function", "trap",
];
/// Ne peuvent guère échouer : le code non nul d'une chaîne `&&` reste celui du contrôle.
const HARMLESS_BEFORE: [&str; 11] =
    ["cd", "export", "set", "source", ".", "echo", "printf", "true", "mkdir", "unset", "sleep"];
const HARMLESS_AFTER: [&str; 7] = ["echo", "printf", "true", "tail", "head", "cat", "tee"];

fn command(node: &Node) -> Option<&Simple> {
    match node {
        Node::Run(command) => Some(command),
        _ => None,
    }
}

fn first_word(node: &Node) -> Option<&str> {
    command(node)?.words.first().map(String::as_str)
}

/// Le shell peut ne pas lancer une commande, ou retourner son code : rien n'est prouvé.
fn opaque(nodes: &[Node]) -> bool {
    nodes.iter().enumerate().any(|(at, node)| {
        let Some(words) = command(node).map(|c| &c.words) else { return false };
        let first = words.first().map_or("", String::as_str);
        let zero =
            words.get(1).is_none_or(|code| code.parse() == Ok(0_u8) || code.starts_with('$'));
        CONTROL.contains(&first)
            || first == "!"
            || (matches!(first, "exit" | "return") && zero && at + 1 < nodes.len())
            // Définition de fonction.
            || (nodes.get(at + 1) == Some(&Node::Open) && nodes.get(at + 2) == Some(&Node::Close))
    })
}

/// Options du shell au moment où la commande `at` est lancée.
fn pipefail_at(nodes: &[Node], at: usize, mut on: bool) -> bool {
    let mut depth = 0_u32;
    for node in &nodes[..at] {
        match node {
            Node::Open => depth += 1,
            Node::Close => depth = depth.saturating_sub(1),
            Node::Run(command)
                if depth == 0 && command.words.first().is_some_and(|w| w == "set") =>
            {
                for pair in command.words.windows(2) {
                    if pair[1] == "pipefail" && pair[0].contains('o') {
                        on = pair[0].starts_with('-');
                    }
                }
            }
            _ => {}
        }
    }
    on
}

/// Un `||` peut sauter la commande `at` sans que le code le dise. Rend aussi : rien avant elle, dans
/// sa chaîne `&&`, ne risque d'échouer.
fn before(nodes: &[Node], at: usize) -> (bool, bool) {
    let (mut depth, mut skipping, mut harmless) = (0_u32, false, true);
    for node in nodes[..at].iter().rev() {
        match node {
            Node::Close => depth += 1,
            Node::Open if depth > 0 => depth -= 1,
            Node::Open => skipping = false,
            _ if skipping => {}
            Node::Or if depth == 0 => return (false, false),
            Node::Then | Node::Background if depth == 0 => skipping = true,
            Node::Run(command) => {
                let first = command.words.iter().find(|w| !assignment(w));
                harmless &= first.is_none_or(|w| HARMLESS_BEFORE.contains(&w.as_str()));
            }
            _ => {}
        }
    }
    (true, harmless)
}

/// Le code de la ligne est-il un succès prouvé, et un échec attribuable ?
fn trust(nodes: &[Node], at: usize, pipefail: bool) -> (bool, bool) {
    let (reached, mut own) = before(nodes, at);
    if !reached || opaque(nodes) {
        return (false, false);
    }
    for node in &nodes[at + 1..] {
        match node {
            Node::And | Node::Close | Node::Open => {}
            Node::Pipe if pipefail => {}
            Node::Run(_) => {
                own &= first_word(node).is_some_and(|w| HARMLESS_AFTER.contains(&w));
            }
            _ => return (false, false),
        }
    }
    (true, own)
}

/// `cmd; echo "code $?"`, en fin de ligne : ce qui entoure le code affiché.
fn echoed(nodes: &[Node], at: usize) -> Option<(String, String)> {
    let [Node::Then, Node::Run(echo)] = &nodes[at + 1..] else { return None };
    let (first, rest) = echo.words.split_first()?;
    if first != "echo" || !echo.outputs.is_empty() || opaque(nodes) || !before(nodes, at).0 {
        return None;
    }
    let shown: Vec<&str> =
        rest.iter().map(String::as_str).filter(|w| !matches!(*w, "-e" | "-n")).collect();
    let shown = shown.join(" ");
    let (start, end) = shown.split_once("$?")?;
    let plain = !start.contains('$') && !end.contains('$');
    plain.then(|| (start.to_owned(), end.to_owned()))
}

/// La commande change-t-elle des fichiers de code ? Large exprès : la date des fichiers tranche.
fn writes(command: &Simple) -> bool {
    let Some((words, _)) = bare(&command.words) else { return false };
    let redirected = command.outputs.iter().any(|path| {
        !path.starts_with("/dev/") && ![".log", ".txt", ".md"].iter().any(|e| path.ends_with(e))
    });
    let Some((first, args)) = words.split_first() else { return redirected };
    let in_place =
        args.iter().any(|a| a.starts_with("-i") || a.starts_with("-pi") || a == "--in-place");
    redirected
        || match base(first) {
            "sed" | "perl" => in_place,
            "tee" | "mv" | "cp" | "rm" | "patch" => true,
            "git" => args.first().is_some_and(|sub| {
                [
                    "apply",
                    "checkout",
                    "restore",
                    "reset",
                    "stash",
                    "merge",
                    "pull",
                    "revert",
                    "cherry-pick",
                    "rebase",
                    "mv",
                    "rm",
                    "switch",
                ]
                .contains(&sub.as_str())
            }),
            "python" | "python3" | "node" | "ruby" => {
                command.heredoc || flagged(args, &["-c", "-e"])
            }
            _ => flagged(args, &["--fix", "--write"]),
        }
}

/// La ligne écrit-elle dans des fichiers ?
#[must_use]
pub fn edits(line: &str) -> bool {
    lex(line).iter().filter_map(command).any(writes)
}

/// Dossier après un `cd`, sans rien lire sur le disque.
fn joined(from: Option<&Path>, to: &str, home: Option<&Path>) -> Option<PathBuf> {
    // Dossier inconnu : gardé tel qu'il est écrit, pour ne pas le confondre avec un autre.
    if to.contains(['$', '*', '?']) || to == "-" {
        return Some(PathBuf::from(to));
    }
    let path = match to.strip_prefix('~') {
        Some(rest) => home?.join(rest.trim_start_matches('/')),
        None => from?.join(to),
    };
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(clean.pop()),
            Component::CurDir => {}
            part => clean.push(part),
        }
    }
    Some(clean)
}

/// Un nom de programme ou de script qui annonce des contrôles, sans dire lesquels.
fn telling(name: &str) -> bool {
    const NAMES: [&str; 9] =
        ["test", "tests", "ci", "verify", "validate", "lint", "types", "build", "e2e"];
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| NAMES.contains(&part) || part.ends_with("check") || part.ends_with("checks"))
}

/// La commande de la ligne qui a pu lancer des contrôles sans qu'on puisse dire lesquels : `devcheck`,
/// `./scripts/test.sh`, ou des tests lancés dans un conteneur.
#[must_use]
pub fn suspect(line: &str) -> Option<String> {
    lex(line).iter().filter_map(command).find_map(|simple| {
        let (words, launcher) = bare(&simple.words)?;
        if let Some((text, _)) = nested(words, launcher) {
            return suspect(text);
        }
        let (first, args) = words.split_first()?;
        let args_tell = || args.iter().any(|word| !word.starts_with('-') && telling(word));
        let found = match base(first) {
            _ if recognise(words).is_some() || flagged(args, &NOT_A_RUN) => false,
            "test" => false,
            "npm" | "pnpm" | "yarn" | "bun" => {
                matches!(args, [run, name, ..] if run == "run" && telling(name))
            }
            "bash" | "sh" | "zsh" | "python" | "python3" | "node" | "make" | "gmake" | "just" => {
                positional(args, &["-C", "-f"]).first().is_some_and(|word| telling(base(word)))
            }
            "docker" | "podman" | "kubectl" | "ssh" => args_tell(),
            name => telling(name),
        };
        found.then(|| label(words))
    })
}

fn label(words: &[String]) -> String {
    let text = words.join(" ");
    let mut label: String = text.chars().take(LABEL).collect();
    if label.len() < text.len() {
        label.push('…');
    }
    label
}

/// Les contrôles que lance cette ligne, partie de `cwd`.
#[must_use]
pub fn checks(line: &str, cwd: Option<&Path>, home: Option<&Path>) -> Vec<Check> {
    read(line, cwd, home, false, 0)
}

fn read(
    line: &str,
    cwd: Option<&Path>,
    home: Option<&Path>,
    pipefail: bool,
    depth: u8,
) -> Vec<Check> {
    let nodes = lex(line);
    let mut dir = cwd.map(Path::to_path_buf);
    let mut outer = Vec::new();
    let mut all = Vec::new();
    for (at, node) in nodes.iter().enumerate() {
        match node {
            Node::Open => outer.push(dir.clone()),
            Node::Close => {
                if let Some(back) = outer.pop() {
                    dir = back;
                }
            }
            _ => {}
        }
        let Some(simple) = command(node) else { continue };
        let Some((words, launcher)) = bare(&simple.words) else { continue };
        if words.first().is_some_and(|word| word == "cd") {
            let to = positional(&words[1..], &[]).first().copied().unwrap_or("~");
            dir = joined(dir.as_deref(), to, home);
            continue;
        }
        let failing = pipefail_at(&nodes, at, pipefail);
        let (ok, ko) = trust(&nodes, at, failing);
        let written_after = nodes[at + 1..].iter().filter_map(command).any(writes);
        if let Some((inner, inner_pipefail)) = nested(words, launcher) {
            if depth < NESTED {
                for mut check in read(inner, dir.as_deref(), home, inner_pipefail, depth + 1) {
                    check.ok &= ok;
                    check.ko &= ko;
                    check.echo = None;
                    check.launcher |= launcher && check.ok;
                    check.written_after |= written_after;
                    all.push(check);
                }
            }
            continue;
        }
        let Some(found) = recognise(words) else { continue };
        let pytest = words.iter().take(3).any(|word| base(word) == "pytest");
        let forced = flagged(words, &["--exit-zero"]);
        let header_allowed = before(&nodes, at) == (true, true)
            && nodes[..at].iter().filter_map(|n| first_word(n)).all(|w| w == "cd" || w == "export");
        all.push(Check {
            kind: found.kind,
            label: label(words),
            runner: found.runner,
            partial: found.partial,
            dir: match &found.dir {
                Some(to) => joined(dir.as_deref(), to, home),
                None => dir.clone(),
            },
            ok: ok && !forced,
            ko: ko && !forced,
            echo: echoed(&nodes, at).filter(|_| !forced),
            launcher: launcher && header_allowed && !forced,
            written_after,
            pytest,
        });
    }
    all
}
