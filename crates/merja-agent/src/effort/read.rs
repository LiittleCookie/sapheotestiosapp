//! Modèles, niveaux et réglage enregistré, demandés à chaque outil ou lus dans ses réglages.

use std::path::Path;
use std::time::Duration;

use merja_protocol::launch::ModelChoice;
use serde_json::{Value, json};

use crate::chat::claude::commands;
use crate::{launch, options, run};

const LIMIT: Duration = Duration::from_secs(20);
/// Ceux que Vibe documente, quand sa configuration ne les nomme pas.
const VIBE_LEVELS: [&str; 6] = ["off", "low", "medium", "high", "xhigh", "max"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub models: Vec<ModelChoice>,
    /// Celui qui sera pris.
    pub model: Option<String>,
    /// Son nom complet, quand l'outil le donne.
    pub resolved: Option<String>,
    /// Vide : pas de réglage, ou rien n'en est connu.
    pub levels: Vec<String>,
    pub current: Option<String>,
    pub saved: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

/// Un niveau deviendra un argument ou une saisie : un mot, ou rien.
fn level(value: &Value) -> Option<String> {
    options::word(value.as_str(), "effort").ok().flatten()
}

pub async fn claude(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    model: Option<&str>,
) -> Option<Reading> {
    let subtypes = ["initialize", "get_settings"];
    let answers = commands::control(program, cwd, environment, model, &subtypes).await?;
    let [initialize, settings] = answers.responses.as_slice() else { return None };
    claude_reading(initialize, settings, answers.effort_variable.as_deref(), model)
}

/// Des réglages, seuls `applied`, `effortLevel` et `modelSettings` sont lus : le reste peut contenir
/// des secrets.
fn claude_reading(
    initialize: &Value,
    settings: &Value,
    variable: Option<&str>,
    wanted: Option<&str>,
) -> Option<Reading> {
    let listed = initialize["models"].as_array()?;
    let applied = &settings["applied"];
    let applied_model = text(&applied["model"]);
    // `opus[1m]` est le même modèle qu'`opus`, avec plus de contexte.
    let bare = |name: &str| name.split('[').next().unwrap_or_default().to_owned();
    let resolved = applied_model.as_deref().map(bare);
    let runs =
        |one: &&Value| one["resolvedModel"].as_str().map(bare) == resolved && resolved.is_some();
    let named = |one: &&Value| one["value"] != "default";
    let chosen = wanted
        .and_then(|wanted| listed.iter().find(|one| one["value"] == wanted))
        .or_else(|| listed.iter().filter(named).find(runs))
        .or_else(|| listed.iter().find(runs));
    let models = listed
        .iter()
        .filter(named)
        .filter_map(|one| {
            let id = text(&one["value"])?;
            Some(ModelChoice {
                name: text(&one["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&one["description"]),
                older: one["overflow"] == true,
                id,
            })
        })
        .collect();
    let levels: Vec<String> = chosen
        .filter(|one| one["supportsEffort"] == true)
        .and_then(|one| one["supportedEffortLevels"].as_array())
        .map(|levels| levels.iter().filter_map(level).collect())
        .unwrap_or_default();
    let model = wanted.map(str::to_owned).or_else(|| {
        chosen.filter(named).and_then(|one| text(&one["value"])).or_else(|| applied_model.clone())
    });
    let current = level(&applied["effort"]);
    // Enregistré : un niveau écrit quelque part par l'utilisateur, et que l'outil applique bien.
    let sources = settings["sources"].as_array().into_iter().flatten();
    let written = std::iter::once(&settings["effective"])
        .chain(sources.map(|source| &source["settings"]))
        .flat_map(|one| {
            let of = |name: &Option<String>| {
                let name = name.as_deref().unwrap_or_default();
                &one["modelSettings"][name]["effortLevel"]
            };
            [of(&applied_model), of(&resolved), &one["effortLevel"]]
        })
        .filter_map(Value::as_str)
        .chain(variable);
    let saved = current.clone().filter(|current| written.into_iter().any(|one| one == current));
    Some(Reading { models, model, resolved: applied_model, levels, current, saved })
}

pub async fn codex(
    program: &Path,
    cwd: &Path,
    environment: Option<(String, String)>,
    model: Option<&str>,
) -> Option<Reading> {
    let line = launch::program(&launch::login_shell(), program, &["app-server".to_owned()]);
    let (first, rest) = line.split_first()?;
    let mut command = run::command(first);
    command.args(rest).current_dir(cwd).envs(environment);
    run::forget_ai_session(&mut command);
    let mut talk = run::Talk::start(command)?;
    let exchange = async {
        let client = json!({"name": "merja", "title": "Merja", "version": crate::app::VERSION});
        talk.say(&json!({"id": 1, "method": "initialize", "params": {"clientInfo": client}}))
            .await?;
        while talk.hear().await?.1["id"] != 1 {}
        talk.say(&json!({"method": "initialized"})).await?;
        talk.say(&json!({"id": 2, "method": "model/list", "params": {}})).await?;
        let params = json!({"cwd": cwd, "includeLayers": false});
        talk.say(&json!({"id": 3, "method": "config/read", "params": params})).await?;
        let (mut listed, mut config) = (None, None);
        while listed.is_none() || config.is_none() {
            let mut message = talk.hear().await?.1;
            // Sans la configuration, rien ne dit si un niveau est enregistré.
            match message["id"].as_u64() {
                Some(2) => listed = Some(message.get_mut("result")?.take()),
                Some(3) => config = Some(message.get_mut("result")?.take()),
                _ => {}
            }
        }
        codex_reading(&listed?, &config?, model)
    };
    tokio::time::timeout(LIMIT, exchange).await.ok()?
}

fn codex_reading(listed: &Value, config: &Value, wanted: Option<&str>) -> Option<Reading> {
    let listed = listed["data"].as_array()?;
    let config = &config["config"];
    let chosen = wanted
        .map(str::to_owned)
        .or_else(|| text(&config["model"]))
        .or_else(|| text(&listed.iter().find(|one| one["isDefault"] == true)?["id"]));
    let entry = chosen
        .as_deref()
        .and_then(|chosen| listed.iter().find(|one| one["id"] == chosen || one["model"] == chosen));
    let models = listed
        .iter()
        .filter(|one| one["hidden"] != true)
        .filter_map(|one| {
            let id = text(&one["id"])?;
            Some(ModelChoice {
                name: text(&one["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&one["description"]),
                older: false,
                id,
            })
        })
        .collect();
    let levels: Vec<String> = entry
        .and_then(|one| one["supportedReasoningEfforts"].as_array())
        .map(|levels| levels.iter().filter_map(|one| level(&one["reasoningEffort"])).collect())
        .unwrap_or_default();
    let saved = level(&config["model_reasoning_effort"]);
    let current =
        saved.clone().or_else(|| entry.and_then(|one| level(&one["defaultReasoningEffort"])));
    Some(Reading { models, model: chosen, resolved: None, levels, current, saved })
}

/// `config.toml` de Vibe, avec celui du projet s'il en a un.
pub fn vibe(dir: &Path, cwd: &Path, model: Option<&str>) -> Option<Reading> {
    let table = |path: &Path| std::fs::read_to_string(path).ok()?.parse::<toml::Table>().ok();
    let config = table(&dir.join("config.toml"))?;
    // Ce qu'un projet remplace n'est pas deviné.
    let project = cwd.join(".vibe/config.toml");
    if project != dir.join("config.toml")
        && table(&project).is_some_and(|local| {
            ["active_model", "models"].iter().any(|key| local.contains_key(*key))
        })
    {
        return None;
    }
    vibe_reading(&config, model)
}

fn vibe_reading(config: &toml::Table, wanted: Option<&str>) -> Option<Reading> {
    let listed: Vec<&toml::Table> = config
        .get("models")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        .collect();
    let word = |table: &toml::Table, key: &str| {
        let value = table.get(key).and_then(toml::Value::as_str);
        value.filter(|value| !value.is_empty()).map(str::to_owned)
    };
    let name = |one: &toml::Table| word(one, "alias").or_else(|| word(one, "name"));
    // Sans modèle actif écrit, une entrée unique est celle que Vibe a enregistrée.
    let active = wanted
        .map(str::to_owned)
        .or_else(|| word(config, "active_model"))
        .or_else(|| if let [only] = listed.as_slice() { name(only) } else { None });
    // Lequel de ces réglages vaut ? Dans le doute, aucun conseil ne doit passer par-dessus.
    if active.is_none() && listed.iter().any(|one| one.contains_key("thinking")) {
        return None;
    }
    let entry = listed.iter().copied().find(|one| {
        active.is_some() && (word(one, "alias") == active || word(one, "name") == active)
    });
    let named: Vec<String> = entry
        .and_then(|one| one.get("thinking_levels"))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|level| options::word(level.as_str(), "effort").ok().flatten())
        .collect();
    let levels = if named.is_empty() { VIBE_LEVELS.map(str::to_owned).to_vec() } else { named };
    let saved = entry.and_then(|one| word(one, "thinking"));
    let models = listed
        .iter()
        .filter_map(|one| name(one))
        .map(|id| ModelChoice { name: id.clone(), description: None, older: false, id })
        .collect();
    let current = saved.clone();
    Some(Reading { models, model: active, resolved: None, levels, current, saved })
}

/// Ce qu'écrit Gemini, lancé avec l'environnement de connexion : son Node n'est souvent que là.
async fn said(program: &Path, cwd: &Path, args: &[&str]) -> Option<String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let line = launch::program(&launch::login_shell(), program, &args);
    let (first, rest) = line.split_first()?;
    let mut command = run::command(first);
    command.args(rest).current_dir(cwd);
    run::forget_ai_session(&mut command);
    let output = run::capture(&mut command, LIMIT).await.ok()?;
    Some(format!("{}\n{}", output.text(), output.stderr))
}

/// Gemini donne ses modèles ; il n'a pas d'effort réglable.
pub async fn gemini(program: &Path, cwd: &Path, model: Option<&str>) -> Option<Reading> {
    // Une version sans cette commande prendrait ces mots pour une demande, envoyée au modèle.
    if !said(program, cwd, &["--help"]).await?.contains("gemini models") {
        return None;
    }
    let listed = said(program, cwd, &["models", "list", "--output-format", "json"]).await?;
    gemini_reading(&listed, model)
}

fn gemini_reading(output: &str, wanted: Option<&str>) -> Option<Reading> {
    // Le shell de connexion a pu écrire avant.
    let from = if output.starts_with('[') { 0 } else { output.find("\n[")? + 1 };
    let mut values = serde_json::Deserializer::from_str(&output[from..]).into_iter::<Value>();
    let listed = values.next()?.ok()?;
    let models = listed
        .as_array()?
        .iter()
        .filter_map(|one| {
            let id = text(&one["modelId"])?;
            Some(ModelChoice {
                name: text(&one["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&one["description"]),
                older: false,
                id,
            })
        })
        .collect();
    Some(Reading { models, model: wanted.map(str::to_owned), ..Reading::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude(settings: Value, variable: Option<&str>, wanted: Option<&str>) -> Reading {
        let levels = ["low", "medium", "high"];
        let model = |value: &str, resolved: &str| {
            json!({ "value": value, "resolvedModel": resolved, "displayName": value,
                    "supportsEffort": true, "supportedEffortLevels": levels })
        };
        let initialize = json!({ "models": [
            model("default", "claude-opus-5-6"),
            model("opus", "claude-opus-5-6"),
            { "value": "old", "resolvedModel": "old", "overflow": true },
        ] });
        claude_reading(&initialize, &settings, variable, wanted).unwrap()
    }

    #[test]
    fn a_claude_level_is_saved_only_when_written_and_applied() {
        let applied = json!({ "model": "claude-opus-5-6", "effort": "medium" });
        let with = |sources: Value| json!({ "applied": applied, "sources": sources });
        let none = claude(with(json!([])), None, None);
        assert_eq!(
            (none.model.as_deref(), none.current.as_deref()),
            (Some("opus"), Some("medium"))
        );
        assert_eq!(none.saved, None);
        assert_eq!(none.levels, ["low", "medium", "high"]);
        let listed: Vec<_> = none.models.iter().map(|one| (one.id.as_str(), one.older)).collect();
        assert_eq!(listed, [("opus", false), ("old", true)]);
        let own = json!([{ "source": "userSettings", "settings": {
            "modelSettings": { "claude-opus-5-6": { "effortLevel": "medium" } } } }]);
        assert_eq!(claude(with(own), None, None).saved.as_deref(), Some("medium"));
        // Écrit mais ignoré par Claude Code : ce n'est pas ce qui sera appliqué.
        let ignored = json!([{ "settings": { "effortLevel": "low" } }]);
        assert_eq!(claude(with(ignored), None, None).saved, None);
        assert_eq!(claude(with(json!([])), Some("medium"), None).saved.as_deref(), Some("medium"));
        // Un ancien modèle sans effort n'en propose pas.
        assert!(claude(with(json!([])), None, Some("old")).levels.is_empty());
    }

    #[test]
    fn codex_gives_its_own_default_and_what_was_saved() {
        let listed = json!({ "data": [
            { "id": "a", "isDefault": true, "defaultReasoningEffort": "medium",
              "supportedReasoningEfforts": [{ "reasoningEffort": "low" }, { "reasoningEffort": "medium" }] },
            { "id": "b", "hidden": true },
        ] });
        let read = codex_reading(&listed, &json!({ "config": {} }), None).unwrap();
        assert_eq!((read.model.as_deref(), read.current.as_deref()), (Some("a"), Some("medium")));
        assert_eq!((read.saved, read.models.len()), (None, 1));
        let config = json!({ "config": { "model": "a", "model_reasoning_effort": "low" } });
        let read = codex_reading(&listed, &config, None).unwrap();
        assert_eq!((read.saved.as_deref(), read.current.as_deref()), (Some("low"), Some("low")));
        assert!(codex_reading(&listed, &config, Some("unknown")).unwrap().levels.is_empty());
    }

    #[test]
    fn vibe_is_read_from_its_configuration() {
        let read = |text: &str| vibe_reading(&text.parse().unwrap(), None);
        let one = read("[[models]]\nalias = \"large\"\nthinking = \"low\"\n").unwrap();
        assert_eq!((one.model.as_deref(), one.saved.as_deref()), (Some("large"), Some("low")));
        assert_eq!(one.levels.len(), 6);
        let chosen = read(
            "active_model = \"b\"\n[[models]]\nalias = \"a\"\nthinking = \"high\"\n\
             [[models]]\nalias = \"b\"\nthinking_levels = [\"off\", \"high\"]\n",
        )
        .unwrap();
        assert_eq!((chosen.saved, chosen.levels), (None, vec!["off".into(), "high".into()]));
        // Deux réglages et aucun modèle actif : lequel vaut n'est pas deviné.
        let unsure = "[[models]]\nalias = \"a\"\nthinking = \"high\"\n[[models]]\nalias = \"b\"\n";
        assert_eq!(read(unsure), None);
    }

    #[test]
    fn gemini_models_are_read_after_any_shell_noise() {
        let read =
            gemini_reading("bonjour\n[{\"modelId\":\"auto\",\"displayName\":\"Auto\"}]\n", None);
        assert_eq!(read.unwrap().models[0].id, "auto");
        assert_eq!(gemini_reading("Error", None), None);
    }
}
