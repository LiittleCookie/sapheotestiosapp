//! Effort conseillé et changé en route, face au faux Claude Code.

use futures_util::{SinkExt, StreamExt};
use hyper::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::Stage;

const BUG: &str = "Il y a un bug quand le panier est vide";

fn demo(stage: &Stage, name: &str, content: &str) {
    let folder = stage.paths.home.join(".demo");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(name), content).unwrap();
}

async fn options(stage: &Stage, request: Value) -> Value {
    let (status, body) = stage.call(Method::POST, "/v1/launch-options", Some(request)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn open(stage: &Stage) -> String {
    let body = json!({"kind": "claude", "cwd": "atelier-velo", "cols": 100, "rows": 30});
    let (status, session) = stage.call(Method::POST, "/v1/sessions", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "prêt", |chat| chat["state"] == "ready").await;
    id
}

async fn set(stage: &Stage, id: &str, level: &str) -> (StatusCode, Value) {
    let path = format!("/v1/sessions/{id}/effort");
    stage.call(Method::POST, &path, Some(json!({ "level": level }))).await
}

async fn current(stage: &Stage, id: &str) -> Value {
    let path = format!("/v1/sessions/{id}/effort");
    let (status, effort) = stage.call(Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{effort}");
    effort
}

async fn screen(stage: &Stage, id: &str) -> String {
    let path = format!("/v1/sessions/{id}/screen");
    let (_, screen) = stage.call(Method::GET, &path, None).await;
    screen.to_string()
}

#[tokio::test]
async fn launch_options_follow_the_saved_level_then_the_advice() {
    let mut stage = Stage::new();
    stage.start().await;
    let ask = json!({"kind": "claude", "cwd": "atelier-velo", "text": BUG});
    let body = options(&stage, ask.clone()).await;
    assert_eq!(body["model"], "sonnet", "{body}");
    let older: Vec<&Value> =
        body["models"].as_array().unwrap().iter().map(|m| &m["older"]).collect();
    assert_eq!(older, [false, false, false, true]);
    assert_eq!(body["effort"]["saved"], Value::Null);
    assert_eq!(body["effort"]["current"], "medium");
    assert_eq!(body["effort"]["advice"], json!({"level": "high", "reason": "bug"}));
    assert_eq!(body["effort"]["chosen"], json!({"level": "high", "from": "advice"}));
    assert_eq!(body["effort"]["levels"][0], json!({"id": "low", "step": "light"}));

    // Un autre dossier : la lecture précédente est gardée pour celui-ci.
    demo(&stage, "saved-effort", "low");
    std::fs::create_dir(stage.paths.home.join("facturation")).unwrap();
    let body = options(&stage, json!({"kind": "claude", "cwd": "facturation", "text": BUG})).await;
    assert_eq!(body["effort"]["saved"], "low", "{body}");
    assert_eq!(body["effort"]["chosen"], json!({"level": "low", "from": "saved"}));
    assert_eq!(body["effort"]["advice"]["level"], "high");

    let body = options(&stage, json!({"kind": "shell"})).await;
    assert_eq!(body, json!({"models": [], "model": null, "effort": null}));
}

#[tokio::test]
async fn the_claude_slider_changes_the_level_for_the_session_only() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = open(&stage).await;
    let effort = current(&stage, &id).await;
    assert_eq!(effort["current"], "medium", "{effort}");
    assert_eq!((&effort["scope"], &effort["cache"]), (&json!("session"), &json!("kept")));

    for level in ["xhigh", "low"] {
        let (status, body) = set(&stage, &id, level).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}\n{}", screen(&stage, &id).await);
        assert_eq!(current(&stage, &id).await["current"], level);
    }
    // Entrée l'aurait enregistré comme réglage par défaut.
    assert!(!stage.paths.home.join(".demo/saved-effort").exists());
    let shown = screen(&stage, &id).await;
    assert!(shown.contains("Set effort level to low (this session only)"), "{shown}");
    let (status, body) = set(&stage, &id, "énorme").await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_effort"))
    );
}

#[tokio::test]
async fn an_unexpected_screen_is_closed_with_escape_and_nothing_changes() {
    for screen_shown in ["inconnu", "confirmation"] {
        let mut stage = Stage::new();
        stage.start().await;
        let id = open(&stage).await;
        demo(&stage, "effort-screen", screen_shown);
        let (status, body) = set(&stage, &id, "high").await;
        assert_eq!(body["error"]["code"], "effort_unchanged_screen", "{screen_shown} {body}");
        assert_eq!(status, StatusCode::CONFLICT);
        let escaped = stage.paths.home.join(".demo/effort-escaped");
        let start = std::time::Instant::now();
        while !escaped.exists() {
            assert!(start.elapsed().as_secs() < 5, "{screen_shown} : Échap n'est pas parti");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(current(&stage, &id).await["current"], "medium", "{screen_shown}");
    }
}

#[tokio::test]
async fn a_draft_in_the_terminal_is_left_alone() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = open(&stage).await;
    stage.tmux().args(["send-keys", "-t", &format!("={id}:"), "-l", "à finir"]).status().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let (_, body) = set(&stage, &id, "high").await;
    assert_eq!(body["error"]["code"], "effort_unchanged_screen", "{body}");
    let shown = screen(&stage, &id).await;
    assert!(shown.contains("à finir") && !shown.contains("/effort"), "{shown}");
}

/// Le terminal dort ; `app-server` sans argument répond sur son entrée, comme avant l'ouverture.
const CODEX: &str = r#"#!/bin/sh
[ "$1 $2" = "app-server " ] && exec node "$HOME/.local/bin/codex-models.js"
[ "$1" = app-server ] && exit 1
[ "$1" = login ] && exit 1
exec sleep 60
"#;

/// Le service d'un compte : il tient la conversation et rend les tours demandés.
async fn service(listener: UnixListener, turns: mpsc::UnboundedSender<Value>) {
    while let Ok((stream, _)) = listener.accept().await {
        let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else { continue };
        let turns = turns.clone();
        tokio::spawn(async move {
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let call: Value = serde_json::from_str(&text).unwrap();
                let result = match call["method"].as_str() {
                    Some("thread/loaded/list") => json!({ "data": ["conv-1"] }),
                    // Cinq demandes déjà faites : la prochaine porte le rappel de changement de sujet.
                    Some("thread/items/list") => {
                        let said = |n: u32| {
                            json!({ "turnId": "t1", "item": { "type": "userMessage",
                                "id": format!("u{n}"),
                                "content": [{ "type": "text", "text": format!("point {n}") }] } })
                        };
                        json!({ "data": (1..=5).map(said).collect::<Vec<_>>() })
                    }
                    Some("turn/start") => {
                        turns.send(call["params"].clone()).unwrap();
                        json!({})
                    }
                    _ => json!({ "data": [] }),
                };
                if call["id"].is_u64() {
                    let answer = json!({ "id": call["id"], "result": result }).to_string();
                    socket.send(Message::text(answer)).await.unwrap();
                }
            }
        });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_gets_the_new_level_once_and_the_subject_reminder_with_each_message() {
    let mut stage = Stage::new();
    stage.program("codex", CODEX);
    stage.program("codex-models.js", include_str!("../../../merja-client/dev/codex-models.js"));
    let dir = stage.paths.home.join(".codex");
    std::fs::create_dir_all(dir.join("sessions/2026/12/23")).unwrap();
    std::fs::create_dir_all(dir.join("app-server-control")).unwrap();
    let journal = "sessions/2026/12/23/rollout-2026-12-23T10-00-00-conv-1.jsonl";
    std::fs::write(dir.join(journal), "{}\n").unwrap();
    let socket = dir.join("app-server-control/app-server-control.sock");
    let (turns, mut started) = mpsc::unbounded_channel();
    tokio::spawn(service(UnixListener::bind(socket).unwrap(), turns));
    stage.start().await;
    let body = options(&stage, json!({"kind": "codex", "text": BUG})).await;
    assert_eq!(body["model"], "gpt-demo", "{body}");
    assert_eq!(body["effort"]["chosen"], json!({"level": "high", "from": "advice"}));

    let body = json!({"kind": "codex", "cwd": "atelier-velo"});
    let (_, session) = stage.call(Method::POST, "/v1/sessions", Some(body)).await;
    let id = session["id"].as_str().unwrap().to_owned();
    // Sans conversation connue, rien à régler.
    let (_, refused) = set(&stage, &id, "high").await;
    assert_eq!(refused["error"]["code"], "effort_unavailable", "{refused}");
    let link = stage.paths.state().join("codex").join(format!("{id}.link"));
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::fs::write(&link, "conv-1").unwrap();
    stage.chat(&id, "relié", |chat| chat["state"] == "ready").await;

    let effort = current(&stage, &id).await;
    assert_eq!((&effort["scope"], &effort["cache"]), (&json!("session"), &json!("unknown")));
    let (status, body) = set(&stage, &id, "high").await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (_, session) = stage.call(Method::GET, &format!("/v1/sessions/{id}"), None).await;
    assert_eq!(session["effort"], "high", "{session}");
    for expected in [json!("high"), Value::Null] {
        assert_eq!(stage.send(&id, "salut").await.0, StatusCode::ACCEPTED);
        let turn = started.recv().await.unwrap();
        assert_eq!(turn["effort"], expected);
        let said = turn["input"][0]["text"].as_str().unwrap();
        assert!(said.starts_with("salut\n[Merja : ") && said.contains("`new_topic`"), "{said}");
    }
}

const VIBE: &str = r#"#!/bin/sh
[ "$1" = --help ] && exit 0
printf '> '
while read -r line; do
  case "$line" in *"/thinking "*) printf '\342\234\223 Applied: thinking %s.\n' "${line##* }" ;; esac
  printf '> '
done
"#;

#[tokio::test]
async fn vibe_changes_its_level_only_as_the_default() {
    let mut stage = Stage::new();
    stage.program("vibe", VIBE);
    std::fs::create_dir(stage.paths.home.join(".vibe")).unwrap();
    let config = "[[models]]\nalias = \"large\"\nthinking = \"low\"\n";
    std::fs::write(stage.paths.home.join(".vibe/config.toml"), config).unwrap();
    stage.start().await;
    let body = json!({"kind": "assistant", "assistant": "vibe", "cwd": "atelier-velo"});
    let (status, session) = stage.call(Method::POST, "/v1/sessions", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let id = session["id"].as_str().unwrap().to_owned();
    let effort = current(&stage, &id).await;
    assert_eq!((&effort["current"], &effort["scope"]), (&json!("low"), &json!("default")));
    let (_, refused) = set(&stage, &id, "high").await;
    assert_eq!(refused["error"]["code"], "effort_needs_default", "{refused}");
    let start = std::time::Instant::now();
    while !screen(&stage, &id).await.contains('>') {
        assert!(start.elapsed().as_secs() < 10);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let path = format!("/v1/sessions/{id}/effort");
    let body = json!({ "level": "high", "as_default": true });
    let (status, body) = stage.call(Method::POST, &path, Some(body)).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}\n{}", screen(&stage, &id).await);
    assert!(screen(&stage, &id).await.contains("Applied: thinking high."));
}
