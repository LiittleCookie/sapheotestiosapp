//! Serveurs MCP et skills retirés d'un projet. Merja garde la liste et la passe à l'outil à son
//! lancement : les réglages de l'utilisateur ne sont jamais réécrits, et vider la liste rétablit tout.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::paths::Paths;
use crate::usage::{known, locate};
use crate::util::{create_private_dir, read_json, write_json};

pub const VIBE_VARIABLE: &str = "VIBE_DISABLED_SKILLS";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cut {
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub mcp: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub skills: BTreeSet<String>,
    /// Dernier changement : les sessions d'avant n'ont pas le même départ.
    pub changed_at_ms: i64,
}

/// Par projet, puis par outil.
type Kept = BTreeMap<PathBuf, BTreeMap<String, Cut>>;

fn file(paths: &Paths) -> PathBuf {
    paths.config().join("cuts.json")
}

/// Un fichier illisible ne coupe rien.
fn read(paths: &Paths) -> Kept {
    read_json(&file(paths)).ok().flatten().unwrap_or_default()
}

pub fn of_project(paths: &Paths, project: &Path, tool: &str) -> Cut {
    read(paths).get(project).and_then(|tools| tools.get(tool)).cloned().unwrap_or_default()
}

/// Ce qui est coupé dans le projet de ce dossier. Une copie de travail suit son dépôt.
pub fn of_folder(paths: &Paths, folder: &Path, tool: &str) -> Cut {
    let kept = read(paths);
    if kept.is_empty() {
        return Cut::default();
    }
    let projects: Vec<PathBuf> = kept.keys().cloned().collect();
    let found = locate(&known(&projects), folder).and_then(|at| kept.get(&projects[at]));
    found.and_then(|tools| tools.get(tool)).cloned().unwrap_or_default()
}

/// Appelée une à la fois : voir `Weights::cutting`.
pub fn set(paths: &Paths, project: &Path, tool: &str, cut: Cut) -> io::Result<()> {
    let mut kept: Kept = read_json(&file(paths))?.unwrap_or_default();
    kept.entry(project.to_path_buf()).or_default().insert(tool.to_owned(), cut);
    create_private_dir(&paths.config())?;
    write_json(&file(paths), &kept)
}

/// Un nom qui s'écrit tel quel dans une clé de réglage de Codex.
fn bare(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

impl Cut {
    /// Ajoute au `--settings` de Claude Code.
    pub fn claude(&self, settings: &mut Value) {
        if !self.mcp.is_empty() {
            let denied = self.mcp.iter().map(|name| json!({ "serverName": name }));
            settings["deniedMcpServers"] = denied.collect();
        }
        if !self.skills.is_empty() {
            let off = self.skills.iter().map(|name| (name.clone(), json!("off")));
            settings["skillOverrides"] = Value::Object(off.collect());
        }
    }

    /// Réglages `-c` de Codex. `skills.config` remplace la liste de l'utilisateur : elle y est remise.
    /// Un serveur retiré des réglages depuis n'est plus nommé : **constaté**, Codex ne démarrerait plus.
    pub fn codex(&self, home: &Path) -> Vec<String> {
        let declared = codex_servers(home);
        let servers = self.mcp.iter().filter(|name| declared.contains(*name));
        let mut set: Vec<String> =
            servers.map(|name| format!("mcp_servers.{name}.enabled=false")).collect();
        if !self.skills.is_empty() {
            let mut listed = configured_skills(home);
            listed.extend(self.skills.iter().map(|name| {
                let mut one = toml::Table::new();
                one.insert("name".to_owned(), toml::Value::String(name.clone()));
                one.insert("enabled".to_owned(), toml::Value::Boolean(false));
                toml::Value::Table(one)
            }));
            set.push(format!("skills.config={}", toml::Value::Array(listed)));
        }
        set.into_iter().flat_map(|setting| ["-c".to_owned(), setting]).collect()
    }

    /// Variable d'environnement de Vibe. Elle remplace la liste de l'utilisateur : elle y est remise.
    pub fn vibe(&self, home: &Path) -> Option<(String, String)> {
        if self.skills.is_empty() {
            return None;
        }
        let config = table(&home.join("config.toml"));
        let own = config.get("disabled_skills").and_then(toml::Value::as_array);
        let own = own.into_iter().flatten().filter_map(toml::Value::as_str).map(str::to_owned);
        let all: BTreeSet<String> = own.chain(self.skills.iter().cloned()).collect();
        Some((VIBE_VARIABLE.to_owned(), json!(all).to_string()))
    }
}

fn table(path: &Path) -> toml::Table {
    std::fs::read_to_string(path).ok().and_then(|text| text.parse().ok()).unwrap_or_default()
}

/// Les serveurs que Merja peut couper : ceux des réglages de l'utilisateur. Ceux d'un projet ne sont
/// lus par Codex qu'après les options.
pub fn codex_servers(home: &Path) -> BTreeSet<String> {
    let config = table(&home.join("config.toml"));
    let servers = config.get("mcp_servers").and_then(toml::Value::as_table);
    let names = servers.into_iter().flat_map(toml::Table::keys);
    names.filter(|name| bare(name) && *name != crate::team::SERVER).cloned().collect()
}

fn configured_skills(home: &Path) -> Vec<toml::Value> {
    let config = table(&home.join("config.toml"));
    let listed = config.get("skills").and_then(|skills| skills.get("config"));
    listed.and_then(toml::Value::as_array).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(mcp: &[&str], skills: &[&str]) -> Cut {
        let set = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        Cut { mcp: set(mcp), skills: set(skills), changed_at_ms: 7 }
    }

    #[test]
    fn cuts_follow_the_project_and_an_empty_list_restores_everything() {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::at(home.path());
        let project = home.path().canonicalize().unwrap().join("app");
        std::fs::create_dir_all(project.join("src")).unwrap();
        let one = cut(&["figma"], &["animate"]);
        set(&paths, &project, "claude", one.clone()).unwrap();
        assert_eq!(of_folder(&paths, &project.join("src"), "claude"), one);
        assert_eq!(of_folder(&paths, &project, "codex"), Cut::default());
        assert_eq!(of_folder(&paths, home.path(), "claude"), Cut::default());
        set(&paths, &project, "claude", cut(&[], &[])).unwrap();
        let mut settings = json!({});
        of_folder(&paths, &project, "claude").claude(&mut settings);
        assert_eq!(settings, json!({}));
    }

    #[test]
    fn claude_settings_keep_what_they_had() {
        let mut settings = json!({ "hooks": {} });
        cut(&["claude.ai Gmail"], &["animate"]).claude(&mut settings);
        assert_eq!(
            settings,
            json!({ "hooks": {}, "deniedMcpServers": [{ "serverName": "claude.ai Gmail" }],
                "skillOverrides": { "animate": "off" } })
        );
        let mut same = json!({ "hooks": {} });
        Cut::default().claude(&mut same);
        assert_eq!(same, json!({ "hooks": {} }));
    }

    #[test]
    fn codex_and_vibe_keep_the_skills_the_user_already_turned_off() {
        let home = tempfile::tempdir().unwrap();
        let config = "disabled_skills = [\"vieux\"]\n[[skills.config]]\npath = \"/a\"\nenabled = false\n\
            [mcp_servers.figma]\ncommand = \"x\"\n[mcp_servers.\"nom.piégé=1\"]\ncommand = \"x\"\n";
        std::fs::write(home.path().join("config.toml"), config).unwrap();
        let one = cut(&["figma", "nom.piégé=1", "retiré", crate::team::SERVER], &["animate"]);
        let args = one.codex(home.path());
        assert_eq!(args[..3], ["-c", "mcp_servers.figma.enabled=false", "-c"]);
        assert_eq!(args.len(), 4);
        let read: toml::Table = args[3].parse().unwrap();
        let listed = read["skills"]["config"].as_array().unwrap();
        assert_eq!(listed[0]["path"].as_str(), Some("/a"));
        assert_eq!(listed[1]["name"].as_str(), Some("animate"));
        assert_eq!(listed[1]["enabled"].as_bool(), Some(false));
        let (name, value) = one.vibe(home.path()).unwrap();
        assert_eq!((name.as_str(), value.as_str()), (VIBE_VARIABLE, "[\"animate\",\"vieux\"]"));
        assert_eq!(cut(&["figma"], &[]).vibe(home.path()), None);
    }
}
