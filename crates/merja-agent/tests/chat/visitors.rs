//! Agents que Merja n'a pas lancés, et outils sans hook : reconnus, lus et pilotés comme les siens.

use std::time::{Duration, Instant};

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use super::{Stage, requests, says};

const CLAUDE: &str = include_str!("fakes/claude.js");
const VIBE: &str = include_str!("fakes/vibe.js");

/// Les outils sont appelés par leur chemin : un shell de connexion trouverait ceux de la machine.
fn stage() -> Stage {
    let stage = Stage::new();
    stage.program("claude", CLAUDE);
    stage.program("vibe", VIBE);
    stage
}

async fn open(stage: &Stage, body: Value) -> Value {
    let (status, session) = stage.call(Method::POST, "/v1/sessions", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    session
}

async fn shell(stage: &Stage) -> String {
    let session = open(stage, json!({ "kind": "shell", "cwd": "atelier-velo" })).await;
    session["id"].as_str().unwrap().to_owned()
}

async fn session(stage: &Stage, id: &str, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let (_, session) = stage.call(Method::GET, &format!("/v1/sessions/{id}"), None).await;
        if ready(&session) {
            return session;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "attente : {what}\n{session:#}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Tape une ligne dans le terminal, comme à la main.
async fn line(stage: &Stage, id: &str, text: &str) {
    let steps = json!({ "steps": [
        { "type": "text", "text": text }, { "type": "key", "key": "Enter" },
    ] });
    let path = format!("/v1/sessions/{id}/input");
    let (status, body) = stage.call(Method::POST, &path, Some(steps)).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

fn conversation(session: &Value) -> &Value {
    &session["agent"]["conversation_id"]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claude_typed_in_a_terminal_is_driven_from_the_conversation() {
    let mut stage = stage();
    // Un second compte, déclaré dans Merja.
    let other = stage.paths.home.join(".claude-accounts/equipe");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        stage.paths.config().join("config.json"),
        json!({ "port": 0, "tailscale": false, "accounts": [
            { "id": "equipe", "tool": "claude", "label": "Équipe", "config_dir": other },
        ] })
        .to_string(),
    )
    .unwrap();
    stage.start().await;
    let id = shell(&stage).await;
    line(
        &stage,
        &id,
        "CLAUDE_CONFIG_DIR=$HOME/.claude-accounts/equipe ~/.local/bin/claude bonjour",
    )
    .await;
    let seen = session(&stage, &id, "reconnu", |one| one["agent"]["chat"] == "available").await;
    // Le genre de la session ne change pas : un ancien client la voit comme avant.
    assert_eq!(
        (&seen["kind"], &seen["agent"]["tool"], &seen["agent"]["account_id"]),
        (&json!("shell"), &json!("claude"), &json!("equipe"))
    );
    let chat = stage.chat(&id, "réponse", |chat| says(chat, "Reçu : bonjour")).await;
    assert_eq!(chat["state"], "ready");

    // L'autorisation demandée est la seconde des deux commandes en cours.
    let asked = stage.ask(&id, "autorisation").await;
    assert_eq!(asked["content"]["tool"]["subject"], "touch essai.txt", "{asked:#}");
    let effects: Vec<&Value> =
        asked["content"]["choices"].as_array().unwrap().iter().map(|one| &one["effect"]).collect();
    assert_eq!(effects, ["allow_once", "allow_always", "deny"]);
    let waiting = session(&stage, &id, "attente", |one| one["waiting"] == true).await;
    assert_eq!(waiting["waiting_kind"], "permission");
    assert!(waiting["waiting_since_ms"].as_i64().unwrap() > 0);
    // Un message ne doit pas répondre à la place de l'utilisateur.
    assert_eq!(stage.send(&id, "1").await.0, StatusCode::CONFLICT);
    let (status, body) = stage.reply(&id, &asked, json!({ "type": "choice", "id": "deny" })).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    stage.chat(&id, "refus", |chat| says(chat, "Touche 3")).await;
    stage.idle(&id).await;

    let asked = stage.ask(&id, "questions").await;
    assert_eq!(asked["content"]["questions"].as_array().unwrap().len(), 2);
    let answers = json!({ "type": "answers", "answers": {
        "q0": ["Grande"], "q1": ["Noix", "Crème"],
    } });
    let (status, body) = stage.reply(&id, &asked, answers).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    stage.chat(&id, "réponses", |chat| says(chat, "Grande ; Noix, Crème")).await;
    stage.idle(&id).await;

    assert_eq!(stage.send(&id, "travail").await.0, StatusCode::ACCEPTED);
    stage.chat(&id, "travail", |chat| chat["busy"] == true).await;
    let path = format!("/v1/sessions/{id}/chat/interrupt");
    assert!(stage.call(Method::POST, &path, None).await.0.is_success());
    stage.idle(&id).await;

    // Conversation vidée, puis outil quitté : rien ne doit plus partir dans le terminal.
    line(&stage, &id, "/clear").await;
    let before = conversation(&seen).clone();
    let cleared = |one: &Value| conversation(one).is_string() && *conversation(one) != before;
    session(&stage, &id, "vidée", cleared).await;
    line(&stage, &id, "/exit").await;
    let left = session(&stage, &id, "quitté", |one| one["agent"].is_null()).await;
    assert_eq!((&left["waiting"], &left["state"]), (&json!(false), &json!("running")));
    assert_eq!(stage.send(&id, "touch INJECTE").await.0, StatusCode::NOT_FOUND);
    assert!(!stage.paths.home.join("atelier-velo/INJECTE").exists());
}

/// Une réponse ne vaut que pour ce qui a été montré : ni pour l'appel du journal qui n'a rien à voir, ni
/// pour la demande qui a pris la place de la première.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_never_reaches_another_request() {
    let mut stage = stage();
    stage.start().await;
    let id = shell(&stage).await;
    line(&stage, &id, "~/.local/bin/claude").await;
    session(&stage, &id, "reconnu", |one| conversation(one).is_string()).await;
    stage.chat(&id, "prêt", |chat| chat["state"] == "ready").await;

    let shows = |request: &Value, command: &str| {
        // Là où toutes les apps, anciennes comprises, montrent ce qui serait accordé.
        let subject = request["content"]["tool"]["subject"].as_str().unwrap_or_default();
        subject.lines().any(|line| line == command) && request["terminal"] == false
    };
    let first = stage.ask(&id, "enchaînées").await;
    assert!(shows(&first, "rm -r premier"), "{first:#}");
    assert!(!first.to_string().contains("Chercher des fichiers"), "{first:#}");
    // Réglée au terminal, elle laisse la place à une autre, dans la même attente.
    stage.keys(&id, "1");
    let deny = json!({ "type": "choice", "id": "deny", "message": "utilise plutôt trash" });
    let (status, body) = stage.reply(&id, &first, deny.clone()).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("request_closed")));
    let second = |chat: &Value| requests(chat).iter().any(|one| shows(one, "rm -r second"));
    let chat = stage.chat(&id, "seconde demande", second).await;
    let last = requests(&chat)[0].clone();
    assert_ne!(first["id"], last["id"]);
    assert_eq!(stage.reply(&id, &last, deny.clone()).await.0, StatusCode::NO_CONTENT);
    stage.chat(&id, "refusée", |chat| says(chat, "Touches 1 puis 2")).await;
    stage.chat(&id, "message", |chat| says(chat, "Reçu : utilise plutôt trash")).await;

    // Le message d'un refus attend que la demande suivante soit réglée, au lieu de l'accorder.
    stage.idle(&id).await;
    let first = stage.ask(&id, "enchaînées").await;
    assert_eq!(stage.reply(&id, &first, deny).await.0, StatusCode::NO_CONTENT);
    let chat = stage.chat(&id, "seconde demande", second).await;
    let queued = session(&stage, &id, "à la suite", |one| one["queued"] == 1).await;
    assert_eq!(queued["waiting"], true);
    let last = requests(&chat)[0].clone();
    let allow = json!({ "type": "choice", "id": "allow" });
    assert_eq!(stage.reply(&id, &last, allow).await.0, StatusCode::NO_CONTENT);
    stage.chat(&id, "accordée", |chat| says(chat, "Touches 2 puis 1")).await;
    session(&stage, &id, "partie", |one| one["queued"] == 0).await;
}

/// L'outil parti pendant la réponse, le shell ne doit pas l'exécuter. Et ce qui attendait le premier
/// outil n'est pas pour celui qui prend sa place.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_meant_for_a_tool_reaches_what_follows_it() {
    let mut stage = stage();
    stage.start().await;
    let id = shell(&stage).await;
    line(&stage, &id, "~/.local/bin/claude").await;
    session(&stage, &id, "reconnu", |one| conversation(one).is_string()).await;
    stage.chat(&id, "prêt", |chat| chat["state"] == "ready").await;
    let asked = stage.ask(&id, "départ").await;
    let path = format!("/v1/sessions/{id}/queue");
    let (status, body) =
        stage.call(Method::POST, &path, Some(json!({ "text": "touch INJECTE" }))).await;
    assert!(status.is_success(), "{body}");
    let answers = json!({ "type": "answers", "answers": { "q0": ["touch INJECTE"] } });
    let (status, body) = stage.reply(&id, &asked, answers).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("request_closed")));
    session(&stage, &id, "quitté", |one| one["queue_hold"] == "closed").await;

    line(&stage, &id, "~/.local/bin/claude autre").await;
    session(&stage, &id, "relancé", |one| conversation(one).is_string()).await;
    stage.chat(&id, "autre", |chat| says(chat, "Reçu : autre")).await;
    let held = session(&stage, &id, "retenue", |one| one["queue_hold"] == "paused").await;
    assert_eq!(held["queued"], 1);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let chat = stage.idle(&id).await;
    assert!(!says(&chat, "INJECTE"), "{chat:#}");
    assert!(!stage.paths.home.join("atelier-velo/INJECTE").exists());
}

/// La question n'est pas encore au journal : elle est lue à l'écran, une par une.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_missing_from_the_journal_is_read_on_screen() {
    let mut stage = stage();
    stage.start().await;
    let id = shell(&stage).await;
    line(&stage, &id, "~/.local/bin/claude tardive").await;
    for (question, answer) in [
        ("Quelle taille ?", json!(["Petite"])),
        ("Quelles garnitures ?", json!(["Miel"])),
        ("Ready to submit your answers?", json!(["Submit answers"])),
    ] {
        let shown = |chat: &Value| {
            requests(chat).first().is_some_and(|one| {
                one["content"]["questions"][0]["question"].as_str() == Some(question)
            })
        };
        let start = Instant::now();
        // Le fil n'existe qu'une fois la session reconnue.
        while stage.call(Method::GET, &format!("/v1/sessions/{id}/chat"), None).await.0
            != StatusCode::OK
        {
            assert!(start.elapsed() < Duration::from_secs(15));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let chat = stage.chat(&id, question, shown).await;
        let reply = json!({ "type": "answers", "answers": { "q0": answer } });
        let (status, body) = stage.reply(&id, &requests(&chat)[0].clone(), reply).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{question} {body}");
    }
    stage.chat(&id, "réponses", |chat| says(chat, "Petite ; Miel")).await;
    // Un menu inconnu n'est jamais caché : il renvoie au terminal.
    stage.idle(&id).await;
    let asked = stage.ask(&id, "avertissement").await;
    assert_eq!(asked["terminal"], true, "{asked:#}");
    let (status, body) = stage.reply(&id, &asked, json!({ "type": "choice", "id": "allow" })).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("terminal_only")));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_agents_in_one_folder_keep_their_own_conversation() {
    let mut stage = stage();
    stage.start().await;
    let (one, two) = (shell(&stage).await, shell(&stage).await);
    line(&stage, &one, "~/.local/bin/claude premier").await;
    line(&stage, &two, "CLAUDE_CONFIG_DIR=$HOME/.autre ~/.local/bin/claude second").await;
    let known = |one: &Value| conversation(one).is_string();
    let (left, right) = (
        session(&stage, &one, "premier", known).await,
        session(&stage, &two, "second", known).await,
    );
    assert_ne!(conversation(&left), conversation(&right));
    // Un dossier que Merja ne connaît pas est montré, sans inventer de compte.
    assert_eq!(right["agent"]["account_id"], Value::Null);
    assert!(right["agent"]["config_dir"].as_str().unwrap().ends_with("/.autre"));
    let first = stage.chat(&one, "premier", |chat| says(chat, "Reçu : premier")).await;
    let second = stage.chat(&two, "second", |chat| says(chat, "Reçu : second")).await;
    assert!(!says(&first, "second") && !says(&second, "premier"));
}

/// Une note dite une seule fois est oubliée : ce rappel suit chaque demande, mais seulement quand une
/// carte serait montrée, donc ici à partir de la sixième, le contexte étant inconnu.
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_without_mcp_is_reminded_to_report_a_subject_once_it_pays() {
    let mut stage = stage();
    stage.start().await;
    let body = json!({
        "kind": "assistant", "assistant": "vibe", "cwd": "atelier-velo", "prompt": "point 1",
    });
    let id = open(&stage, body).await["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "réponse", |chat| says(chat, "Reçu : point 1")).await;
    stage.idle(&id).await;
    let mut chat = Value::Null;
    for n in 2..=6 {
        let reminded = chat["items"].to_string().contains("compare d'abord cette demande");
        assert!(!reminded, "trop tôt, avant la demande {n} : {chat:#}");
        assert_eq!(stage.send(&id, &format!("point {n}")).await.0, StatusCode::ACCEPTED);
        let said = format!("Reçu : point {n}");
        chat = stage.chat(&id, "suite", |chat| says(chat, &said)).await;
        stage.idle(&id).await;
    }
    let chat = stage.chat(&id, "rappel", |chat| says(chat, "compare d'abord cette demande")).await;
    let mut items = chat["items"].as_array().unwrap().iter().map(|item| &item["content"]);
    let last = items.rfind(|content| content["type"] == "user").unwrap();
    assert_eq!(last["text"], "point 6", "le fil ne montre pas le rappel");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_without_hooks_opens_with_its_request() {
    let mut stage = stage();
    stage.start().await;
    let body = json!({
        "kind": "assistant", "assistant": "vibe", "cwd": "atelier-velo",
        "prompt": "deux\nlignes", "permission_mode": "bypass",
    });
    let opened = open(&stage, body).await;
    assert_eq!((&opened["queued"], &opened["permission_mode"]), (&json!(1), &json!("bypass")));
    let id = opened["id"].as_str().unwrap().to_owned();
    // La note sur la commande `merja` part avec la première demande, et le fil ne la montre pas.
    let chat = stage.chat(&id, "réponse", |chat| says(chat, "Reçu : deux\nlignes")).await;
    assert!(says(&chat, "[Merja : "), "{chat:#}");
    let users = chat["items"].as_array().unwrap().iter().map(|item| &item["content"]);
    let mut users = users.filter(|content| content["type"] == "user");
    assert_eq!(users.next().unwrap()["text"], "deux\nlignes");
    stage.idle(&id).await;
    assert_eq!(stage.send(&id, "encore").await.0, StatusCode::ACCEPTED);
    let chat = stage.chat(&id, "suite", |chat| says(chat, "Reçu : encore")).await;
    let noted = chat["items"].to_string().matches("[Merja : ").count();
    assert_eq!(noted, 1, "{chat:#}");
    stage.idle(&id).await;
    let asked = stage.ask(&id, "autorisation").await;
    assert_eq!(asked["content"]["tool"]["subject"], "touch essai.txt");
    assert!(stage.waiting(&id).await);
    let reply = json!({ "type": "choice", "id": "session" });
    assert_eq!(stage.reply(&id, &asked, reply).await.0, StatusCode::NO_CONTENT);
    stage.chat(&id, "permise", |chat| says(chat, "Touche 2")).await;

    // Un menu dont le journal ne dit rien prendrait le message pour un choix.
    stage.idle(&id).await;
    assert_eq!(stage.send(&id, "menu").await.0, StatusCode::ACCEPTED);
    let start = Instant::now();
    let shown = format!("/v1/sessions/{id}/screen");
    while !stage.call(Method::GET, &shown, None).await.1.to_string().contains("Choose a model") {
        assert!(start.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    stage.idle(&id).await;
    let (status, body) = stage.send(&id, "2").await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("request_pending")));
    stage.keys(&id, "1");
    stage.chat(&id, "choisi", |chat| says(chat, "Choix \"1\"")).await;

    // Quitté, il ne reste que le shell. Rouvert, il reprend la conversation et son mode.
    stage.idle(&id).await;
    stage.keys(&id, "C-c");
    session(&stage, &id, "quitté", |one| one["tool_left"] == true).await;
    let (status, _) = stage.call(Method::POST, &format!("/v1/sessions/{id}/reopen"), None).await;
    assert_eq!(status, StatusCode::OK);
    let again = stage.chat(&id, "rouvert", |chat| chat["state"] == "ready").await;
    assert!(says(&again, "Touche 2"));
    let launched = std::fs::read_to_string(stage.paths.home.join("vibe-args")).unwrap();
    let launched: Vec<&str> = launched.lines().collect();
    let own = opened["conversation_id"].as_str().unwrap();
    assert_eq!(
        launched,
        [
            format!("--approval-policy auto-approve --session-id {own}"),
            format!("--approval-policy auto-approve --resume {own}"),
        ]
    );
}

/// Un outil dont Merja ne lit rien reçoit quand même sa première demande, une seule fois.
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_without_a_journal_gets_its_first_request() {
    let mut stage = stage();
    stage.program(
        "crush",
        "#!/bin/sh\nstty -echo\nprintf 'Chargement'; sleep 1\n\
         printf '\\033[?2004hOublier .crush ? (Y)es/(N)o [Yes]: '; read -r rep; echo \"$rep\" > \"$HOME/recu\"\n\
         printf '\\033[2J\\033[H> '\n\
         while read -r line; do echo \"$line\" >> \"$HOME/recu\"; done\n",
    );
    stage.start().await;
    let body = json!({ "kind": "assistant", "assistant": "crush", "prompt": "fais ceci" });
    let id = open(&stage, body).await["id"].as_str().unwrap().to_owned();
    // Une question de démarrage la prendrait pour une réponse.
    tokio::time::sleep(Duration::from_secs(5)).await;
    session(&stage, &id, "retenue", |one| one["queued"] == 1).await;
    assert!(!stage.paths.home.join("recu").exists());
    line(&stage, &id, "n").await;
    session(&stage, &id, "partie", |one| one["queued"] == 0).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let received = std::fs::read_to_string(stage.paths.home.join("recu")).unwrap();
    assert!(received.starts_with("n\n"), "{received:?}");
    assert_eq!(received.matches("fais ceci").count(), 1, "{received:?}");
    let path = format!("/v1/sessions/{id}/chat");
    assert_eq!(stage.call(Method::GET, &path, None).await.0, StatusCode::NOT_FOUND);
    let (status, error) = stage
        .call(Method::POST, "/v1/sessions", Some(json!({ "kind": "shell", "prompt": "ls" })))
        .await;
    assert_eq!(
        (status, &error["error"]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("prompt_unavailable"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_is_read_and_typed_in_without_a_stream() {
    let mut stage = stage();
    stage.start().await;
    let id = shell(&stage).await;
    line(&stage, &id, "printf '\\033[31mrouge\\033[0m\\n'; seq 60; PS1='pret> '").await;
    let screen = |query: &str| format!("/v1/sessions/{id}/screen{query}");
    let start = Instant::now();
    let plain = loop {
        let (status, screen) = stage.call(Method::GET, &screen(""), None).await;
        assert_eq!(status, StatusCode::OK, "{screen}");
        if screen["text"].as_str().unwrap().trim_end().ends_with("pret>") {
            break screen;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{screen:#}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!((&plain["history"], &plain["cursor_x"]), (&json!(0), &json!(6)));
    let (_, whole) = stage.call(Method::GET, &screen("?colors=true&history=500"), None).await;
    assert!(whole["history"].as_u64().unwrap() > 20);
    assert!(whole["text"].as_str().unwrap().contains("\u{1b}[31mrouge"), "{whole:#}");

    // Les touches arrivent dans l'ordre, et le collage sur plusieurs lignes n'est pas exécuté.
    let path = format!("/v1/sessions/{id}/input");
    let steps = json!({ "steps": [
        { "type": "text", "text": "echo ac" },
        { "type": "key", "key": "Left" },
        { "type": "text", "text": "b" },
        { "type": "key", "key": "Enter" },
        { "type": "text", "text": "touch UN\ntouch DEUX\n" },
        { "type": "key", "key": "Ctrl-c" },
    ] });
    let (status, body) = stage.call(Method::POST, &path, Some(steps)).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, after) = stage.call(Method::GET, &screen(""), None).await;
    assert!(after["text"].as_str().unwrap().contains("\nabc\n"), "{after:#}");
    assert!(!stage.paths.home.join("atelier-velo/UN").exists(), "{after:#}");
    let wrong = json!({ "steps": [
        { "type": "text", "text": "touch TROIS" }, { "type": "key", "key": "Entrer" },
    ] });
    assert_eq!(
        stage.call(Method::POST, &path, Some(wrong)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, last) = stage.call(Method::GET, &screen(""), None).await;
    assert!(!last["text"].as_str().unwrap().contains("TROIS"));
}
