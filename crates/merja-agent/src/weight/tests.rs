use merja_protocol::weight::{
    Weight, WeightAdvice, WeightKind, WeightPart, WeightSource, WeightState,
};
use serde_json::{Value, json};

use super::cuts::Cut;
use super::journal::{Past, called, past};
use super::read::{self, Reading};
use super::{apply, judge, settle};
use crate::accounts::AccountRef;
use merja_protocol::tools::ToolId;

fn part(reading: &Reading, kind: WeightKind) -> &WeightPart {
    reading.parts.iter().find(|part| part.kind == kind).unwrap()
}

fn tokens(part: &WeightPart) -> u64 {
    part.amount.unwrap().tokens
}

/// Réponse relevée avec Claude Code 2.1.358, noms et poids changés.
fn context() -> Value {
    let used = |id: &str, tokens: u64| json!({ "id": id, "tokens": tokens, "kind": "used" });
    json!({
        "totalTokens": 20_000,
        "categories": [
            used("system_prompt", 2_000), used("system_tools", 8_000), used("memory_files", 3_000),
            used("skills", 1_500), used("mcp_tools", 1_000), used("mcp_instructions", 2_500),
            used("messages", 2_000),
            { "id": "mcp_tools_deferred", "tokens": 9_000, "kind": "deferred" },
            { "id": "free_space", "tokens": 900_000, "kind": "free" },
        ],
        "mcpTools": [
            { "name": "mcp__figma__dessine", "serverName": "figma", "tokens": 1_000, "isLoaded": true },
            { "name": "mcp__claude_ai_Notes__cherche", "serverName": "claude_ai_Notes", "tokens": 9_000,
                "isLoaded": false },
        ],
        "mcpInstructions": [{ "serverName": "figma", "tokens": 2_500 }],
        "memoryFiles": [{ "path": "/w/app/CLAUDE.md", "type": "Project", "tokens": 3_000 }],
        "skills": { "skillFrontmatter": [
            { "name": "animate", "source": "userSettings", "path": "/s/animate/SKILL.md", "tokens": 700 },
            { "name": "init", "source": "built-in", "path": "", "tokens": 100 },
            { "name": "aide", "source": "plugin", "path": "", "tokens": 100 },
        ] },
    })
}

#[test]
fn claude_code_gives_its_own_measure_and_the_parts_add_up() {
    let reading = read::claude(
        &context(),
        &[("claude.ai Notes".to_owned(), false), ("lent".to_owned(), true)],
    )
    .unwrap();
    let total = reading.total.unwrap();
    assert_eq!((total.tokens, total.source), (20_000, WeightSource::Measured));
    assert_eq!(reading.parts.iter().map(tokens).sum::<u64>(), 20_000);
    let mcp = part(&reading, WeightKind::Mcp);
    let of = |name: &str| mcp.items.iter().find(|item| item.name == name).unwrap();
    assert_eq!(of("figma").amount.unwrap().tokens, 3_500);
    // Deux noms pour un même connecteur : un seul élément, sous celui qui permet de le couper.
    assert_eq!(mcp.items.len(), 3, "{:?}", mcp.items);
    // Différé : il ne pèse que son nom, estimé, et non les 9 000 tokens de ses outils.
    let notes = of("claude.ai Notes").amount.unwrap();
    assert!(notes.tokens < 20 && notes.source == WeightSource::Estimated);
    assert_eq!(of("lent").amount, None, "pas encore connecté : inconnu, pas zéro");
    let skills = part(&reading, WeightKind::Skills);
    let cuttable: Vec<_> =
        skills.items.iter().map(|one| (one.name.as_str(), one.can_cut)).collect();
    assert_eq!(cuttable, [("animate", true), ("init", true), ("aide", false)]);
    assert_eq!(read::claude(&json!({}), &[]), None);
}

/// Forme rendue par `codex debug prompt-input`, Codex 0.180.0.
#[test]
fn codex_is_estimated_from_its_own_starting_text() {
    let text = |role: &str, text: &str| {
        json!({ "type": "message", "role": role,
        "content": [{ "type": "input_text", "text": text }] })
    };
    let skills = "<skills_instructions>\n### Skill roots\n- `r0` = `/a/skills`\n- `r1` = `/b/skills`\n\
        ### Available skills\n- video: Monte des films (file: r0/video/SKILL.md)\n\
        - video: Monte des films (file: r1/video/SKILL.md)\n- plan: (file: r1/plan/SKILL.md)\n";
    let prompt = json!([
        { "type": "additional_tools", "tools": [
            { "type": "namespace", "name": "functions", "tools": [{ "name": "exec" }] },
            { "type": "namespace", "name": "mcp__figma", "description": "d".repeat(400) },
        ] },
        text("developer", &"s".repeat(4_000)),
        text("developer", skills),
        text("developer", "<tools>\nDeferred tool namespaces:\n- mcp__notes__cherche: Cherche\n"),
        text("user", &format!("# AGENTS.md instructions\n{}", "i".repeat(800))),
        text("user", "<environment_context></environment_context>"),
    ]);
    let reading = read::codex(&prompt, &["figma".to_owned()].into()).unwrap();
    assert!(
        reading.parts.iter().all(|part| part.amount.unwrap().source == WeightSource::Estimated)
    );
    assert_eq!(tokens(part(&reading, WeightKind::Instructions)), 206);
    let skills = &part(&reading, WeightKind::Skills).items;
    assert_eq!(skills.len(), 2, "{skills:?}");
    assert_eq!(
        (skills[0].name.as_str(), skills[0].advice),
        ("video", Some(WeightAdvice::Duplicate))
    );
    assert_eq!(skills[0].path.as_deref(), Some("/a/skills/video/SKILL.md"));
    assert_eq!(skills[1].advice, None);
    let servers = &part(&reading, WeightKind::Mcp).items;
    let names: Vec<_> = servers.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["figma", "notes"]);
    assert!(servers[0].can_cut && !servers[1].can_cut, "seul un serveur déclaré se coupe");
    assert_eq!(read::codex(&json!({ "error": 1 }), &Default::default()), None);
}

#[test]
fn vibe_is_read_from_its_last_session_in_this_project() {
    let home = tempfile::tempdir().unwrap();
    let (project, other) = (home.path().join("app"), home.path().join("autre"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let project = project.canonicalize().unwrap();
    let session = |name: &str, cwd: &std::path::Path, context: u64| {
        let dir = home.path().join("logs/session/unified").join(name);
        std::fs::create_dir_all(dir.join("chunks")).unwrap();
        let write = |file: &str, value: Value| {
            std::fs::write(dir.join(file), value.to_string()).unwrap();
        };
        write(
            "meta.json",
            json!({ "environment": { "working_directory": cwd }, "context_tokens": context,
                "token_usage": { "input_tokens": context - 10 } }),
        );
        write(
            "context-breakdown.json",
            json!({ "system": 24_000, "tools": 12_000, "skills": 0, "conversation": 4_000 }),
        );
        let skill = json!({ "name": "plan", "description": "d".repeat(1_990), "path": "/s/12" });
        write("chunks/a.json", json!([{ "skills": [skill] }]));
    };
    assert_eq!(read::vibe(home.path(), &project), None);
    session("ailleurs", &other, 99_000);
    assert_eq!(read::vibe(home.path(), &project), None);
    session("ici", &project, 10_000);
    let reading = read::vibe(home.path(), &project).unwrap();
    // 40 000 caractères pour 10 000 tokens : quatre par token.
    assert_eq!(reading.total.unwrap().tokens, 9_000);
    assert_eq!(reading.first.unwrap().tokens, 9_990);
    let skills = part(&reading, WeightKind::Skills);
    assert_eq!((skills.items[0].name.as_str(), tokens(skills)), ("plan", 499));
    assert_eq!(tokens(part(&reading, WeightKind::System)), 6_000 - 499);
}

fn weight(reading: Reading) -> Weight {
    Weight {
        tool: "claude".to_owned(),
        account_id: None,
        state: WeightState::Ready,
        total: reading.total,
        first: None,
        sessions: None,
        measured_at_ms: None,
        parts: reading.parts,
    }
}

fn mcp<'a>(weight: &'a Weight, name: &str) -> &'a merja_protocol::weight::WeightItem {
    let mut items = weight.parts.iter().flat_map(|part| &part.items);
    items.find(|item| item.name == name).unwrap()
}

#[test]
fn what_is_cut_stays_listed_with_its_last_weight() {
    let before = weight(read::claude(&context(), &[]).unwrap());
    let mut without = context();
    without["mcpTools"].as_array_mut().unwrap().remove(0);
    without["mcpInstructions"] = json!([]);
    let mut after = weight(read::claude(&without, &[]).unwrap());
    let cut = Cut {
        mcp: ["figma".to_owned(), "jamais vu".to_owned()].into(),
        skills: ["animate".to_owned()].into(),
        changed_at_ms: 0,
    };
    apply(&mut after, &cut, Some(&before));
    let figma = mcp(&after, "figma");
    assert!(figma.off && figma.can_cut);
    assert_eq!(figma.amount.unwrap().tokens, 3_500);
    assert_eq!(mcp(&after, "jamais vu").amount, None);
    assert!(mcp(&after, "animate").off);
    // Rétabli.
    apply(&mut after, &Cut::default(), None);
    assert!(!mcp(&after, "animate").off);
}

#[test]
fn never_used_is_only_said_with_enough_sessions_and_enough_weight() {
    let advice = |sessions: u32, servers: &[(&str, u32)]| {
        let mut weight = weight(read::claude(&context(), &[]).unwrap());
        let servers = servers.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect();
        judge(&mut weight.parts, &Past { sessions, servers, ..Past::default() });
        let of = |name: &str| (mcp(&weight, name).used, mcp(&weight, name).advice);
        (of("figma"), of("claude_ai_Notes").1)
    };
    let never = Some(WeightAdvice::NeverUsed);
    assert_eq!(advice(5, &[]), ((Some(0), never), None), "Notes ne pèse presque rien");
    assert_eq!(advice(4, &[]).0, (Some(0), None));
    assert_eq!(advice(0, &[]).0, (None, None));
    assert_eq!(advice(9, &[("figma", 2)]).0, (Some(2), None));
    assert_eq!(called("claude.ai Notes"), "claude_ai_Notes");
    assert_eq!(called("plugin:a:b"), "plugin_a_b");
}

#[test]
fn past_sessions_give_the_first_reply_and_what_they_called() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("app");
    std::fs::create_dir_all(&project).unwrap();
    let project = project.canonicalize().unwrap();
    let account = |tool| AccountRef {
        id: "a".to_owned(),
        tool,
        config_dir: home.path().join("cfg"),
        default: true,
    };
    let write = |path: &str, lines: &[Value]| {
        let path = home.path().join("cfg").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(path, text).unwrap();
    };
    let reply = |minute: u8, input: u64, side: bool, content: Value| {
        json!({ "type": "assistant", "isSidechain": side, "cwd": project,
            "timestamp": format!("2026-12-28T10:{minute:02}:00Z"),
            "message": { "content": content, "usage": { "input_tokens": 4, "cache_read_input_tokens": input,
                "cache_creation_input_tokens": 6 } } })
    };
    let call =
        json!([{ "type": "tool_use", "name": "mcp__claude_ai_Notes__cherche", "input": {} }]);
    let skill = json!([{ "type": "tool_use", "name": "Skill", "input": { "skill": "animate" } }]);
    write(
        "projects/x/1.jsonl",
        &[
            json!({ "type": "user", "cwd": project, "message": { "content": "parle de mcp__figma__x" } }),
            reply(0, 777, true, json!([])),
            reply(1, 40_000, false, call),
            reply(2, 90_000, false, skill),
        ],
    );
    write("projects/x/2.jsonl", &[reply(9, 30_000, false, json!([]))]);
    // Ni un autre dossier, ni un sous-agent.
    let mut elsewhere = reply(30, 1, false, json!([]));
    elsewhere["cwd"] = json!("/ailleurs");
    write("projects/y/3.jsonl", &[elsewhere]);
    write("projects/x/1/subagents/agent.jsonl", &[reply(31, 1, true, json!([]))]);
    let found = past(&account(ToolId::Claude), &project, 0);
    assert_eq!((found.sessions, found.first.unwrap().tokens), (2, 30_010));
    assert_eq!(found.least, Some(30_010));
    let later = past(&account(ToolId::Claude), &project, i64::MAX);
    assert_eq!((later.least, later.sessions), (None, 2), "leur départ n'était pas le même");
    assert_eq!(found.servers.into_iter().collect::<Vec<_>>(), [("claude_ai_Notes".to_owned(), 1)]);
    assert_eq!(found.skills.into_iter().collect::<Vec<_>>(), [("animate".to_owned(), 1)]);

    let count = |input: u64| {
        json!({ "timestamp": "2026-12-28T11:00:00Z", "type": "event_msg", "payload": {
            "type": "token_count", "info": { "last_token_usage": { "input_tokens": input } } } })
    };
    write(
        "sessions/2026/r.jsonl",
        &[
            json!({ "type": "session_meta", "payload": { "cwd": project } }),
            json!({ "type": "response_item", "payload": { "type": "function_call", "name": "exec",
                "arguments": "{\"cmd\":\"cat /s/video/SKILL.md\"}" } }),
            json!({ "type": "response_item", "payload": { "type": "function_call",
                "name": "mcp__figma__dessine" } }),
            count(16_000),
            count(50_000),
        ],
    );
    let found = past(&account(ToolId::Codex), &project, 0);
    assert_eq!((found.sessions, found.first.unwrap().tokens), (1, 16_000));
    assert_eq!(found.servers.into_keys().collect::<Vec<_>>(), ["figma"]);
    assert_eq!(found.skills.into_keys().collect::<Vec<_>>(), ["video"]);
}

#[test]
fn the_total_follows_what_real_sessions_weigh() {
    let settled = |least: Option<u64>, usual: Option<u64>| {
        let mut reading = read::claude(&context(), &[]).unwrap();
        let gap = settle(&mut reading, least, usual, &Cut::default());
        assert_eq!(reading.parts.iter().map(tokens).sum::<u64>(), reading.total.unwrap().tokens);
        let total = reading.total.unwrap();
        (total.tokens, total.source == WeightSource::Measured, gap)
    };
    assert_eq!(settled(Some(26_000), Some(1)), (26_000, true, Some(6_000)));
    // Après une coupure : aucune session n'a encore ce départ, l'écart habituel sert d'estimation.
    assert_eq!(settled(None, Some(6_000)), (26_000, false, Some(6_000)));
    assert_eq!(settled(None, None), (20_000, false, None));
    // Une seule session, ouverte avec un long message : son départ ne dit rien.
    assert_eq!(settled(Some(90_000), None), (20_000, false, None));
    // Consignes allongées depuis : une session plus légère que la mesure ne dit plus rien.
    assert_eq!(settled(Some(15_000), None), (20_000, false, None));
}
