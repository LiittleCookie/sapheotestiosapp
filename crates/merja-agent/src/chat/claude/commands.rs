//! Commandes « / » : demandées à un `claude` sans terminal, qui répond sans appeler le modèle et
//! sans écrire de journal. Sa réponse décrit aussi le compte : elle n'est ni gardée ni journalisée.

use std::path::Path;
use std::time::Duration;

use merja_protocol::chat::ChatCommand;
use serde_json::{Value, json};

use crate::{launch, run};

const LIMIT: Duration = Duration::from_secs(20);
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

/// Ce qu'un `claude` sans terminal répond à ces demandes de contrôle.
pub(crate) async fn control(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    model: Option<&str>,
    subtypes: &[&str],
) -> Option<Answers> {
    let mut args: Vec<String> = ["-c", PROBE].map(str::to_owned).into();
    args.push(program.to_string_lossy().into_owned());
    args.extend(
        [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--strict-mcp-config",
            "--no-session-persistence",
        ]
        .map(str::to_owned),
    );
    if let Some(model) = model {
        args.extend(["--model".to_owned(), model.to_owned()]);
    }
    let line = launch::program(&launch::login_shell(), Path::new("/bin/sh"), &args);
    let (first, rest) = line.split_first()?;
    let mut command = run::command(first);
    command.args(rest).current_dir(cwd);
    run::forget_ai_session(&mut command);
    command.envs(environment);
    let mut talk = run::Talk::start(command)?;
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
