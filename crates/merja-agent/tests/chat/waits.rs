//! Attentes et commande `merja`, avec le vrai agent.

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use super::{BINARY, Stage, Tools, says};

async fn claude(stage: &Stage) -> String {
    let request = json!({ "kind": "claude", "cwd": "~/atelier-velo" });
    let (status, session) = stage.call(Method::POST, "/v1/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "prête", |chat| chat["state"] == "ready").await;
    // La démonstration laisse un sous-agent au travail : rien ne serait au repos.
    stage.idle(&id).await;
    assert_eq!(stage.send(&id, "relectures").await.0, StatusCode::ACCEPTED);
    let done = |chat: &Value| {
        let agents = chat["agents"].as_array().unwrap();
        says(chat, "Reçu : relectures") && agents.iter().all(|agent| agent["state"] != "running")
    };
    stage.chat(&id, "sous-agents finis", done).await;
    stage.idle(&id).await;
    id
}

async fn waits(stage: &Stage, session: &str) -> Vec<Value> {
    let (status, waits) =
        stage.call(Method::GET, &format!("/v1/sessions/{session}/waits"), None).await;
    assert_eq!(status, StatusCode::OK, "{waits}");
    waits["items"].as_array().unwrap().clone()
}

/// Messages que Merja a écrits à la session.
fn notices(chat: &Value) -> Vec<String> {
    let items = chat["items"].as_array().unwrap().iter().map(|item| &item["content"]);
    let said = items.filter(|content| content["type"] == "user");
    let texts = said.filter_map(|content| content["text"].as_str());
    texts.filter(|text| text.starts_with("Merja : ")).map(str::to_owned).collect()
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Dossier de dépôt de la session, tel que l'agent l'a noté.
pub(super) fn drop_folder(stage: &Stage, session: &str) -> PathBuf {
    fn find(value: &Value, session: &str) -> Option<String> {
        match value {
            Value::Object(map) if map.get("id").is_some_and(|id| id == session) => {
                map.get("drop")?.as_str().map(str::to_owned)
            }
            Value::Object(map) => map.values().find_map(|value| find(value, session)),
            Value::Array(list) => list.iter().find_map(|value| find(value, session)),
            _ => None,
        }
    }
    let saved = std::fs::read(stage.paths.state().join("sessions.json")).unwrap();
    let saved: Value = serde_json::from_slice(&saved).unwrap();
    let name = find(&saved, session).unwrap();
    let folder = merja_agent::dropbox::folder(&name).unwrap();
    assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
    folder
}

/// La commande `merja`, telle qu'un outil de la session la lance.
fn merja(stage: &Stage, session: &str, args: &[&str]) -> Command {
    short(stage, "merja", session, args)
}

/// La commande `via-merja`.
fn via(stage: &Stage, session: &str, args: &[&str]) -> Command {
    short(stage, "via-merja", session, args)
}

fn short(stage: &Stage, name: &str, session: &str, args: &[&str]) -> Command {
    let mut command = stage.command(stage.paths.tools_bin().join(name));
    command.args(args).env("MERJA_SESSION", session);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_is_waited_for_and_told_once() {
    let mut stage = Stage::new();
    let port = free_port();
    std::fs::create_dir_all(stage.paths.home.join(".demo")).unwrap();
    std::fs::write(stage.paths.home.join(".demo/port"), port.to_string()).unwrap();
    stage.start().await;
    let id = claude(&stage).await;

    // Une session seule reçoit les deux outils d'attente, et aucun d'équipe.
    let mut tools = Tools::open(&stage, &id);
    let listed = tools.request("tools/list", &json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["notify_when", "cancel_notice", "new_topic"]);
    assert!(tools.call("start_agent", json!({ "name": "x", "task": "y" })).is_err());
    let text = tools.call("notify_when", json!({ "event": "port", "target": port, "minutes": 9 }));
    assert!(text.unwrap().contains("Finis ton tour"));
    let first = waits(&stage, &id).await[0]["id"].as_str().unwrap().to_owned();
    tools.call("cancel_notice", json!({ "id": first })).unwrap();
    assert!(waits(&stage, &id).await.is_empty());

    // Le faux Claude passe par le vrai serveur MCP.
    assert_eq!(stage.send(&id, "attends").await.0, StatusCode::ACCEPTED);
    let start = Instant::now();
    while waits(&stage, &id).await.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    stage.idle(&id).await;
    let kept = waits(&stage, &id).await;
    assert_eq!((&kept[0]["event"], &kept[0]["target"]), (&json!("port"), &json!(port.to_string())));

    // Au repos, mais pas finie.
    let (_, session) = stage.call(Method::GET, &format!("/v1/sessions/{id}"), None).await;
    assert_eq!(session["waits"], 1, "{session}");
    let (_, live) = stage.call(Method::GET, "/v1/live", None).await;
    assert_eq!(live["lines"][0]["mood"], "working", "{live}");

    let _listening = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let chat = stage.chat(&id, "avis", |chat| !notices(chat).is_empty()).await;
    let told = format!("Merja : le port {port} répond. Reprends où tu en étais.");
    assert_eq!(notices(&chat), std::slice::from_ref(&told));
    assert!(waits(&stage, &id).await.is_empty());
    stage.idle(&id).await;

    stage.kill();
    stage.start().await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let chat = stage.chat(&id, "relu", |chat| !notices(chat).is_empty()).await;
    assert_eq!(notices(&chat), [told]);
    assert!(waits(&stage, &id).await.is_empty());
    let (_, queue) = stage.call(Method::GET, &format!("/v1/sessions/{id}/queue"), None).await;
    assert_eq!(queue["items"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_request_only_reaches_its_own_session() {
    let mut stage = Stage::new();
    stage.start().await;
    let (one, two) = (claude(&stage).await, claude(&stage).await);
    let port = free_port().to_string();
    let path = format!("/v1/sessions/{two}/waits");
    let (status, answer) =
        stage.call(Method::POST, &path, Some(json!({ "event": "port", "target": port }))).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let other = answer["wait"]["id"].as_str().unwrap().to_owned();

    let folder = drop_folder(&stage, &one);
    let mut number = 0;
    let mut dropped = |request: Value| {
        number += 1;
        let name = format!("{number:032x}");
        std::fs::write(folder.join(format!("{name}.req")), request.to_string()).unwrap();
        let reply = folder.join(format!("{name}.rep"));
        let start = Instant::now();
        loop {
            if let Ok(read) = std::fs::read(&reply) {
                return serde_json::from_slice::<Value>(&read).unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // Ni annuler l'attente d'une autre, ni la nommer.
    assert_eq!(dropped(json!({ "op": "cancel", "id": other }))["ok"], false);
    let named = json!({ "op": "cancel", "id": other, "session": two });
    assert_eq!(dropped(named)["ok"], false);
    let named = json!({ "op": "wait", "event": "port", "target": port, "session": two });
    assert_eq!(dropped(named)["ok"], false);
    assert_eq!(waits(&stage, &two).await.len(), 1);
    assert_eq!(dropped(json!({ "op": "wait", "event": "port", "target": port }))["ok"], true);
    assert_eq!((waits(&stage, &one).await.len(), waits(&stage, &two).await.len()), (1, 1));

    // Attendre une session qui vous attend ne finirait jamais.
    let (_, shown) = stage.call(Method::GET, &format!("/v1/sessions/{two}"), None).await;
    let name = shown["name"].as_str().unwrap();
    let path = format!("/v1/sessions/{one}/waits");
    let wanted = json!({ "event": "session", "target": two });
    let (status, done) = stage.call(Method::POST, &path, Some(wanted)).await;
    assert_eq!(status, StatusCode::CREATED, "{done}");
    assert!(done["wait"].is_object() || done["result"].as_str().unwrap().contains(name));

    // Fermée, la session emporte son dossier et ses attentes.
    let (status, _) = stage.call(Method::DELETE, &format!("/v1/sessions/{one}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!folder.exists());
    stage.call(Method::DELETE, &format!("/v1/sessions/{two}"), None).await;
    let saved = std::fs::read_to_string(stage.paths.state().join("waits.json")).unwrap();
    assert_eq!(saved.trim(), "[]");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_keeps_the_exit_code_and_its_arguments_apart() {
    let mut stage = Stage::new();
    stage.start().await;
    let run = |args: &[&str]| via(&stage, "r-essai", args).output().unwrap();
    assert_eq!(run(&["true"]).status.code(), Some(0));
    let failed = run(&["sh", "-c", "echo sortie; echo erreur >&2; exit 7"]);
    assert_eq!((failed.status.code(), text(&failed).as_str()), (Some(7), "sortie\nerreur\n"));
    assert_eq!(run(&["sh", "-c", "kill -TERM $$"]).status.code(), Some(143));
    assert_eq!(run(&["sh", "-c", "kill -KILL $$"]).status.code(), Some(137));
    assert_eq!(run(&["/absent"]).status.code(), Some(127));
    let hostile = "a; touch INJECTE $(touch INJECTE)";
    assert_eq!(text(&run(&["printf", "%s", hostile])), hostile);
    assert!(!stage.paths.home.join("INJECTE").exists());
    // La commande entière entre guillemets, comme l'écrit souvent un agent.
    let quoted = run(&["echo sortie; exit 7"]);
    assert_eq!((quoted.status.code(), text(&quoted).as_str()), (Some(7), "sortie\n"));

    let long = run(&["sh", "-c", "seq 1 5000; echo 'error: raté'; exit 3"]);
    let shown = text(&long);
    assert_eq!(long.status.code(), Some(3));
    assert!(shown.chars().count() <= 4_000 && shown.contains("error: raté"), "{shown}");
    let log = shown.trim_end().rsplit("Journal : ").next().unwrap();
    assert!(std::fs::read_to_string(log).unwrap().starts_with("1\n2\n3\n"));
    assert_eq!(std::fs::metadata(log).unwrap().permissions().mode() & 0o777, 0o600);

    // Transmis à la commande, qui choisit son code.
    let script =
        r#"trap 'exit 42' TERM INT; echo pret > "$HOME/pret"; while :; do sleep 0.1; done"#;
    for signal in ["-TERM", "-INT"] {
        let ready = stage.paths.home.join("pret");
        let _ = std::fs::remove_file(&ready);
        let mut child = via(&stage, "r-essai", &["sh", "-c", script]).spawn().unwrap();
        let start = Instant::now();
        while !ready.exists() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid = child.id().to_string();
        assert!(Command::new("kill").args([signal, &pid]).status().unwrap().success());
        assert_eq!(child.wait().unwrap().code(), Some(42), "{signal}");
    }

    // Sans journal possible, la commande tourne et sa sortie passe telle quelle.
    std::fs::remove_dir_all(stage.paths.state().join("runs")).unwrap();
    std::fs::write(stage.paths.state().join("runs"), "").unwrap();
    let passed = run(&["sh", "-c", "seq 1 3000; exit 5"]);
    assert_eq!((passed.status.code(), text(&passed).lines().count()), (Some(5), 3_000));

    // `merja` ne lance rien : l'autoriser pour toujours n'ouvre aucune commande.
    let refused = merja(&stage, "r-essai", &["run", "--", "touch", "LANCE"]).output().unwrap();
    assert_eq!(refused.status.code(), Some(2));
    assert!(!stage.paths.home.join("LANCE").exists());
    let help = merja(&stage, "r-essai", &[]).output().unwrap();
    assert!(help.status.success() && text(&help).lines().count() <= 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_is_told_when_it_ends_and_leaves_no_trace_in_the_log() {
    let mut stage = Stage::new();
    let log = stage.paths.home.join("agent.log");
    let file = std::fs::File::create(&log).unwrap();
    let mut command = stage.command(BINARY);
    command.args(["run", "--detached"]).env("MERJA_LOG", "debug").stderr(file);
    stage.agent = Some(command.spawn().unwrap());
    let start = Instant::now();
    while stage.try_call(Method::GET, "/v1/health", None).await.is_none() {
        assert!(start.elapsed() < Duration::from_secs(15));
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let id = claude(&stage).await;

    let args = ["--later", "sh", "-c", "sleep 2; echo MARQUE-SECRETE; exit 5"];
    let started = via(&stage, &id, &args).output().unwrap();
    assert!(started.status.success(), "{}", String::from_utf8_lossy(&started.stderr));
    assert!(text(&started).contains("en arrière-plan"), "{}", text(&started));
    let kept = waits(&stage, &id).await;
    assert_eq!(kept[0]["event"], "command", "{kept:?}");
    let chat = stage.chat(&id, "fin", |chat| !notices(chat).is_empty()).await;
    let told = &notices(&chat)[0];
    assert!(told.contains("est terminée (code 5, ") && told.contains("sleep 2"), "{told}");
    stage.idle(&id).await;

    // Bac à sable : ni socket ni état, seul le dépôt reste.
    let folder = drop_folder(&stage, &id);
    let args =
        ["--later", "--minutes", "5", "--", "sh", "-c", "sleep 1; echo DEDANS-SECRET; exit 6"];
    let mut sandboxed = via(&stage, &id, &args);
    sandboxed.env("HOME", "/dev/null").env("MERJA_DROP", &folder);
    let mut child = sandboxed.spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    assert!(first.contains("premier plan"), "{first}");
    assert_eq!(child.wait().unwrap().code(), Some(6));
    let chat = stage.chat(&id, "seconde fin", |chat| notices(chat).len() == 2).await;
    assert!(notices(&chat)[1].contains("(code 6, "), "{:?}", notices(&chat));

    let written = std::fs::read_to_string(log).unwrap();
    assert!(!written.contains("SECRET") && !written.contains("sleep "), "{written}");
}

/// Une seule lecture par PR à chaque tour, pour toutes les sessions qui l'attendent.
#[tokio::test(flavor = "multi_thread")]
async fn checks_are_read_once_for_all_who_wait() {
    let mut stage = Stage::new();
    let home = stage.paths.home.clone();
    // Avant tout : le `gh` de la machine ne doit jamais être appelé.
    stage.program("gh", "#!/bin/sh\necho 'gh auth login' >&2\nexit 4\n");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["remote", "add", "origin", "git@github.com:exemple/atelier.git"],
    ] {
        let mut git = stage.command("git");
        assert!(git.args(args).current_dir(home.join("atelier-velo")).status().unwrap().success());
    }
    stage.start().await;
    let (one, two) = (claude(&stage).await, claude(&stage).await);
    let wanted = json!({ "event": "checks", "target": "12", "note": "puis fusionner" });
    let add = async |session: &str| {
        let path = format!("/v1/sessions/{session}/waits");
        stage.call(Method::POST, &path, Some(wanted.clone())).await
    };
    let (status, refused) = add(&one).await;
    assert_eq!(
        (status.is_success(), &refused["error"]["code"]),
        (false, &json!("github_signed_out"))
    );

    let detail = |state: &str, conclusion: Value| {
        json!({ "data": { "viewer": { "login": "lou" }, "repository": { "pullRequest": {
            "id": "PR", "number": 12, "title": "t", "state": "OPEN", "isDraft": false,
            "url": "https://github.com/exemple/atelier/pull/12", "headRefName": "b",
            "baseRefName": "main", "headRefOid": "a312ffa8", "additions": 1, "deletions": 0,
            "changedFiles": 0,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": {
                "totalCount": 1,
                "nodes": [{ "name": "essais", "status": state, "conclusion": conclusion }]
            } } } }] }
        } } } })
        .to_string()
    };
    std::fs::write(home.join("detail"), detail("IN_PROGRESS", Value::Null)).unwrap();
    stage.program(
        "gh",
        "#!/bin/sh\ncase \"$*\" in\n  *graphql*) echo lu >> \"$HOME/lectures\"; cat \"$HOME/detail\" ;;\n  \
         *) echo '[]' ;;\nesac\n",
    );
    for session in [&one, &two] {
        let (status, answer) = add(session).await;
        assert_eq!((status, &answer["result"]), (StatusCode::CREATED, &Value::Null), "{answer}");
    }
    let reads = || std::fs::read_to_string(home.join("lectures")).unwrap().lines().count();
    assert_eq!(reads(), 2);
    std::fs::write(home.join("detail"), detail("COMPLETED", json!("FAILURE"))).unwrap();
    let start = Instant::now();
    while !waits(&stage, &one).await.is_empty() || !waits(&stage, &two).await.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(45));
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(reads(), 3);
    let told = "Merja : contrôles de la PR 12 terminés, 1 en échec : « essais » (note : \
                « puis fusionner »). Reprends où tu en étais.";
    for session in [&one, &two] {
        let chat = stage.chat(session, "avis", |chat| !notices(chat).is_empty()).await;
        assert_eq!(notices(&chat), [told]);
    }
}
