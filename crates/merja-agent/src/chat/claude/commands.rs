//! Commandes « / » : demandées à un `claude` sans terminal, qui répond sans appeler le modèle et
//! sans écrire de journal. Sa réponse décrit aussi le compte : elle n'est ni gardée ni journalisée.

use std::path::Path;
use std::time::{Duration, Instant};

use merja_protocol::chat::ChatCommand;
use serde_json::{Value, json};

use crate::{launch, run};

const LIMIT: Duration = Duration::from_secs(20);
/// Temps laissé aux serveurs MCP pour paraître, puis pour se connecter.
const SETTLE: Duration = Duration::from_secs(2);
const CONNECT: Duration = Duration::from_secs(15);
/// Dit cette seule variable d'environnement, puis laisse la place à l'outil.
const PROBE: &str = r#"printf 'merja-effort %s\n' "$CLAUDE_CODE_EFFORT_LEVEL"; exec "$0" "$@""#;
const MARK: &str = "merja-effort ";
/// Elles ouvrent un menu ou un écran dans le terminal.
const MENUS: [&str; 24] = [
    "add-dir",
    "agents",
    "bashes",
    "color",
    "config",
    "cost",
    "doctor",
    "effort",
    "export",
    "help",
    "hooks",
    "ide",
    "login",
    "logout",
    "mcp",
    "memory",
    "model",
    "output-style",
    "permissions",
    "plugin",
    "resume",
    "status",
    "theme",
    "usage",
];

/// `environment` choisit le compte, `cwd` les commandes du projet.
pub async fn list(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
) -> Option<Vec<ChatCommand>> {
    let answers = control(program, cwd, environment, None, &["initialize"]).await?;
    Some(parse(&answers.responses.first()?["commands"]))
}

/// Réponses d'un `claude` sans terminal.
pub(crate) struct Answers {
    /// Une par demande, dans l'ordre.
    pub responses: Vec<Value>,
    /// `CLAUDE_CODE_EFFORT_LEVEL` du shell de connexion, que les réglages ne montrent pas.
    pub effort_variable: Option<String>,
}

/// Un `claude` sans terminal ni session gardée, qui attend des demandes de contrôle.
fn start(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    own: &[&str],
) -> Option<run::Talk> {
    let mut args: Vec<String> = ["-c", PROBE].map(str::to_owned).into();
    args.push(program.to_string_lossy().into_owned());
    let common = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
    ];
    args.extend(common.iter().chain(own).map(|arg| (*arg).to_owned()));
    let line = launch::program(&launch::login_shell(), Path::new("/bin/sh"), &args);
    let (first, rest) = line.split_first()?;
    let mut command = run::command(first);
    command.args(rest).current_dir(cwd);
    run::forget_ai_session(&mut command);
    command.envs(environment);
    run::Talk::start(command)
}

/// La répartition du contexte au départ, donnée par l'outil sans appeler le modèle, une fois ses
/// serveurs MCP connectés ; et ces serveurs, chacun avec « pas encore connecté ».
pub(crate) async fn context(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    own: &[&str],
) -> Option<(Value, Vec<(String, bool)>)> {
    let mut talk = start(program, cwd, environment, own)?;
    let exchange = async {
        ask(&mut talk, "initialize", 0).await?;
        let begun = Instant::now();
        let mut turn = 0;
        let servers = loop {
            turn += 1;
            let status = ask(&mut talk, "mcp_status", turn).await?;
            let servers = status["mcpServers"].as_array().cloned().unwrap_or_default();
            let read = servers.iter().filter_map(|server| {
                Some((server["name"].as_str()?.to_owned(), server["status"] == "pending"))
            });
            let servers: Vec<(String, bool)> = read.collect();
            // Juste après le départ, la liste n'est pas encore complète.
            let connected = servers.iter().all(|(_, pending)| !pending);
            if (connected && begun.elapsed() >= SETTLE) || begun.elapsed() >= CONNECT {
                break servers;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        };
        Some((ask(&mut talk, "get_context_usage", 0).await?, servers))
    };
    tokio::time::timeout(CONNECT + LIMIT, exchange).await.ok()?
}

async fn ask(talk: &mut run::Talk, subtype: &str, turn: u32) -> Option<Value> {
    let id = format!("{subtype}-{turn}");
    let request = json!({ "subtype": subtype });
    talk.say(&json!({ "type": "control_request", "request_id": id, "request": request })).await?;
    loop {
        let (_, mut message) = talk.hear().await?;
        if message["type"] == "control_response" && message["response"]["request_id"] == *id {
            return Some(message["response"]["response"].take());
        }
    }
}

/// Ce qu'un `claude` sans terminal répond à ces demandes de contrôle.
pub(crate) async fn control(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    model: Option<&str>,
    subtypes: &[&str],
) -> Option<Answers> {
    let mut own = vec!["--strict-mcp-config"];
    own.extend(model.into_iter().flat_map(|model| ["--model", model]));
    let mut talk = start(program, cwd, environment, &own)?;
    let exchange = async {
        for subtype in subtypes {
            let request = json!({ "subtype": subtype });
            let message =
                json!({ "type": "control_request", "request_id": subtype, "request": request });
            talk.say(&message).await?;
        }
        let mut found: Vec<Option<Value>> = vec![None; subtypes.len()];
        let mut effort_variable = None;
        while found.iter().any(Option::is_none) {
            let (line, mut message) = talk.hear().await?;
            if let Some(value) = line.strip_prefix(MARK) {
                effort_variable = Some(value.trim().to_owned()).filter(|value| !value.is_empty());
            }
            if message["type"] != "control_response" {
                continue;
            }
            let response = &mut message["response"];
            // Une seule demande : toute réponse est la sienne.
            let at = subtypes.iter().position(|one| response["request_id"] == *one);
            if let Some(at) = at.or_else(|| (subtypes.len() == 1).then_some(0)) {
                found[at] = Some(response["response"].take());
            }
        }
        let responses = found.into_iter().flatten().collect();
        Some(Answers { responses, effort_variable })
    };
    // L'entrée reste ouverte jusqu'à la réponse ; le programme est tué en sortant.
    tokio::time::timeout(LIMIT, exchange).await.ok()?
}

fn parse(commands: &Value) -> Vec<ChatCommand> {
    let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let command = |command: &Value| {
        let name = text(&command["name"])?;
        // Les noms en `__` servent à l'outil lui-même.
        (!name.starts_with("__")).then(|| ChatCommand {
            description: text(&command["description"]),
            argument_hint: text(&command["argumentHint"]),
            terminal: MENUS.contains(&name.as_str()),
            name,
        })
    };
    commands.as_array().into_iter().flatten().filter_map(command).collect()
}
