//! Reprise et changement de sujet, avec le vrai agent.

use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use hyper::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;

use super::{Stage, Tools, says};

const SHOWN: &str =
    "L'utilisateur choisit dans Merja. Termine ton tour sans traiter cette demande.";
const NO: &str = "Continue ici, sans en parler.";

async fn claude(stage: &Stage, folder: &str) -> String {
    let request = json!({ "kind": "claude", "cwd": format!("~/{folder}") });
    let (status, session) = stage.call(Method::POST, "/v1/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "prête", |chat| chat["state"] == "ready").await;
    stage.idle(&id).await;
    id
}

/// Une session de démonstration dont les sous-agents ont fini : elle peut être au repos.
async fn settled(stage: &Stage) -> String {
    let id = claude(stage, "atelier-velo").await;
    say(stage, &id, "relectures").await;
    let done = |chat: &Value| {
        let agents = chat["agents"].as_array().unwrap();
        says(chat, "Reçu : relectures") && agents.iter().all(|agent| agent["state"] != "running")
    };
    stage.chat(&id, "sous-agents finis", done).await;
    stage.idle(&id).await;
    id
}

async fn say(stage: &Stage, id: &str, text: &str) {
    let (status, body) = stage.send(id, text).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
}

async fn get(stage: &Stage, id: &str, what: &str) -> Value {
    let path = format!("/v1/sessions/{id}{what}");
    let (status, body) = stage.call(Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn ask(stage: &Stage, id: &str, source: Value) -> Value {
    let path = format!("/v1/sessions/{id}/recap");
    let (status, recap) = stage.call(Method::POST, &path, Some(json!({ "source": source }))).await;
    assert_eq!(status, StatusCode::OK, "{recap}");
    recap
}

async fn recap_in(stage: &Stage, id: &str, state: &str) -> Value {
    let start = Instant::now();
    loop {
        let recap = get(stage, id, "/recap").await;
        if recap["state"] == state {
            return recap;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "attente : {state}\n{recap}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn card(stage: &Stage, id: &str, shown: bool) -> Value {
    let start = Instant::now();
    loop {
        let topic = get(stage, id, "/topic").await["topic"].clone();
        if topic.is_object() == shown {
            return topic;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "carte {shown} : {topic}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn decide(stage: &Stage, id: &str, action: &str) -> (StatusCode, Value) {
    let path = format!("/v1/sessions/{id}/topic");
    stage.call(Method::POST, &path, Some(json!({ "action": action }))).await
}

struct Events(WebSocketStream<UnixStream>);

impl Events {
    async fn open(stage: &Stage) -> Self {
        let socket = UnixStream::connect(stage.paths.admin_socket()).await.unwrap();
        let opened = tokio_tungstenite::client_async("ws://merja/v1/events", socket).await;
        Self(opened.unwrap().0)
    }

    /// La prochaine annonce de cette session, avec ce qu'elle est devenue.
    async fn session(&mut self, id: &str, limit: Duration) -> Option<Value> {
        let next = async {
            loop {
                let text = self.0.next().await.unwrap().unwrap().into_text().unwrap();
                let Ok(event) = serde_json::from_str::<Value>(&text) else { continue };
                if event["topic"] == "sessions" && event["id"] == id {
                    return event["session"].clone();
                }
            }
        };
        tokio::time::timeout(limit, next).await.ok()
    }

    async fn until(&mut self, id: &str, key: &str, value: bool) {
        loop {
            let session = self.session(id, Duration::from_secs(20)).await;
            let session = session.unwrap_or_else(|| panic!("aucune annonce : {key} {value}"));
            if session[key].as_bool().unwrap_or(false) == value {
                return;
            }
        }
    }

    /// La toute prochaine annonce, sans attendre qu'un autre changement en provoque une.
    async fn next(&mut self, id: &str, key: &str, value: bool) {
        let session = self.session(id, Duration::from_secs(2)).await;
        let session = session.unwrap_or_else(|| panic!("aucune annonce : {key} {value}"));
        assert_eq!(session[key].as_bool().unwrap_or(false), value, "{session}");
    }

    /// Laisse passer les annonces jusqu'à un silence.
    async fn quiet(&mut self, id: &str) {
        while self.session(id, Duration::from_millis(1_500)).await.is_some() {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tool_writes_the_recap_and_a_new_session_takes_it() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = settled(&stage).await;
    let mut events = Events::open(&stage).await;

    let asked = ask(&stage, &id, Value::Null).await;
    assert_eq!((&asked["state"], &asked["source"]), (&json!("writing"), &json!("agent")));
    events.until(&id, "recap", true).await;
    // Une seconde demande ne part pas, et la première est marquée dans la file.
    assert_eq!(ask(&stage, &id, Value::Null).await, asked);
    let queue = get(&stage, &id, "/queue").await;
    let items = queue["items"].as_array().unwrap();
    assert_eq!((items.len(), &items[0]["recap"]), (1, &json!(true)), "{queue}");
    assert_eq!(get(&stage, &id, "").await["queued"], 1);

    stage.chat(&id, "reprise dite", |chat| says(chat, "## Reste à faire")).await;
    // Le tour est fini et plus rien ne bouge : la seule annonce qui vient est celle de la reprise.
    events.quiet(&id).await;
    assert_eq!(get(&stage, &id, "/recap").await["state"], "writing");
    let announced = events.session(&id, Duration::from_secs(15)).await.expect("aucune annonce");
    assert_eq!(announced["recap"], true);
    let ready = get(&stage, &id, "/recap").await;
    assert_eq!((&ready["state"], &ready["source"]), (&json!("ready"), &json!("agent")), "{ready}");
    let text = ready["text"].as_str().unwrap();
    assert!(text.starts_with("Reprends ce travail") && text.contains("\n\n## But\n"), "{ready}");

    // Elle survit à un redémarrage.
    stage.kill();
    stage.start().await;
    assert_eq!(get(&stage, &id, "/recap").await, ready);
    assert_eq!(get(&stage, &id, "").await["recap"], true);

    // Une origine inconnue n'ouvre rien ; la nouvelle session efface la reprise, et elle seule.
    let next = |continues: &str| json!({ "kind": "claude", "cwd": "~/atelier-velo", "continues": continues });
    let (status, refused) = stage.call(Method::POST, "/v1/sessions", Some(next("r-absente"))).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!("session_not_found"))
    );
    assert_eq!(get(&stage, &id, "/recap").await["state"], "ready");
    let (status, opened) = stage.call(Method::POST, "/v1/sessions", Some(next(&id))).await;
    assert_eq!((status, &opened["continues"]), (StatusCode::CREATED, &json!(id)), "{opened}");
    assert_eq!(get(&stage, &id, "/recap").await["state"], "none");
    let origin = get(&stage, &id, "").await;
    assert_eq!((&origin["recap"], &origin["state"]), (&json!(false), &json!("running")));
}

#[tokio::test(flavor = "multi_thread")]
async fn merja_writes_the_recap_when_the_tool_cannot() {
    let mut stage = Stage::new();
    std::fs::create_dir_all(stage.paths.home.join("vide")).unwrap();
    stage.start().await;

    let empty = claude(&stage, "vide").await;
    let path = format!("/v1/sessions/{empty}/recap");
    let (status, refused) = stage.call(Method::POST, &path, Some(json!({}))).await;
    assert_eq!((status, &refused["error"]["code"]), (StatusCode::CONFLICT, &json!("recap_empty")));
    let shell = json!({ "kind": "shell" });
    let (_, shell) = stage.call(Method::POST, "/v1/sessions", Some(shell)).await;
    let path = format!("/v1/sessions/{}/recap", shell["id"].as_str().unwrap());
    let (_, refused) = stage.call(Method::POST, &path, Some(json!({}))).await;
    assert_eq!(refused["error"]["code"], "recap_unavailable");

    let id = settled(&stage).await;
    let written = ask(&stage, &id, json!("merja")).await;
    assert_eq!((&written["state"], &written["source"]), (&json!("ready"), &json!("merja")));
    let text = written["text"].as_str().unwrap();
    for part in [
        "## Première demande\nAjoute les créneaux du samedi",
        "## Dernières demandes\n- Fais aussi relire",
        "## Fichiers modifiés\n- src/horaires.ts",
        "## Dossier\n",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }

    // Retirée de la file, la demande annule la reprise.
    let asked = ask(&stage, &id, Value::Null).await;
    assert_eq!(asked["state"], "writing");
    let queue = get(&stage, &id, "/queue").await;
    let item = queue["items"][0]["id"].as_str().unwrap();
    let path = format!("/v1/sessions/{id}/queue/{item}");
    assert_eq!(stage.call(Method::DELETE, &path, None).await.0, StatusCode::OK);
    assert_eq!(get(&stage, &id, "/recap").await["state"], "none");
    assert_eq!(get(&stage, &id, "").await["recap"], false);

    // Effacée, elle quitte aussi la file.
    ask(&stage, &id, Value::Null).await;
    let path = format!("/v1/sessions/{id}/recap");
    assert_eq!(stage.call(Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(get(&stage, &id, "/queue").await["items"], json!([]));

    // L'outil s'en va avant d'avoir répondu : Merja écrit, et le dit.
    let mut events = Events::open(&stage).await;
    ask(&stage, &id, Value::Null).await;
    events.until(&id, "recap", true).await;
    stage.keys(&id, "C-c");
    let fallen = recap_in(&stage, &id, "ready").await;
    assert_eq!(fallen["source"], "merja", "{fallen}");
    assert_eq!(get(&stage, &id, "/queue").await["items"], json!([]));

    // Parti après avoir répondu mais avant le repos : l'outil ne compte plus.
    let id = settled(&stage).await;
    ask(&stage, &id, Value::Null).await;
    stage.chat(&id, "reprise dite", |chat| says(chat, "## Reste à faire")).await;
    stage.keys(&id, "C-c");
    assert_eq!(recap_in(&stage, &id, "ready").await["source"], "merja");

    // Fermée, la session emporte sa reprise.
    let path = format!("/v1/sessions/{id}");
    assert_eq!(stage.call(Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    let saved = std::fs::read_to_string(stage.paths.state().join("recaps.json")).unwrap();
    assert!(!saved.contains(&id), "{saved}");
}

/// Partie, la demande n'est plus suivie après un redémarrage : Merja écrit à sa place.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_after_the_request_left_falls_back_to_merja() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = settled(&stage).await;
    ask(&stage, &id, Value::Null).await;
    stage.chat(&id, "reprise dite", |chat| says(chat, "## Reste à faire")).await;
    assert_eq!(get(&stage, &id, "/recap").await["state"], "writing");
    stage.kill();
    stage.start().await;
    let recap = recap_in(&stage, &id, "ready").await;
    assert_eq!(recap["source"], "merja", "{recap}");
}

fn propose(tools: &mut Tools, title: &str) -> String {
    tools.call("new_topic", json!({ "title": title, "request": "Refais la page." })).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_subject_is_shown_only_when_it_pays_and_the_user_decides() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = settled(&stage).await;
    let mut tools = Tools::open(&stage, &id);
    // Conversation courte : rien à gagner.
    assert_eq!(propose(&mut tools, "Page contact"), NO);
    assert_eq!(get(&stage, &id, "/topic").await, json!({ "topic": null }));

    let mut events = Events::open(&stage).await;
    say(&stage, &id, "Parlons d'un autre sujet").await;
    let shown = card(&stage, &id, true).await;
    assert_eq!(shown["title"], "Refonte de la page contact");
    events.until(&id, "topic", true).await;
    stage.chat(&id, "réponse", |chat| says(chat, "Je vous laisse choisir.")).await;
    stage.idle(&id).await;
    // Une carte à la fois ; elle survit à un redémarrage.
    assert_eq!(propose(&mut tools, "Autre chose"), NO);
    stage.kill();
    stage.start().await;
    assert_eq!(card(&stage, &id, true).await, shown);
    assert_eq!(get(&stage, &id, "").await["topic"], true);

    // Retirée après « Copier » : ce titre est refusé, à l'accent et à la casse près.
    stage.idle(&id).await;
    let mut events = Events::open(&stage).await;
    events.quiet(&id).await;
    assert_eq!(decide(&stage, &id, "close").await.0, StatusCode::OK);
    events.next(&id, "topic", false).await;
    let (status, refused) = decide(&stage, &id, "close").await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!("topic_not_found"))
    );
    stage.idle(&id).await;
    let mut tools = Tools::open(&stage, &id);
    assert_eq!(propose(&mut tools, "refonte de la page, contact !"), NO);

    // Écrire autre chose ferme la carte, sans compter comme un refus.
    events.quiet(&id).await;
    assert_eq!(propose(&mut tools, "Sauvegardes"), SHOWN);
    events.next(&id, "topic", true).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    say(&stage, &id, "en fait, continuons").await;
    card(&stage, &id, false).await;
    events.until(&id, "topic", false).await;
    stage.idle(&id).await;

    // Traiter ici : l'agent en est prévenu, et au second refus la question n'est plus posée.
    assert_eq!(propose(&mut tools, "Sauvegardes"), SHOWN);
    assert_eq!(decide(&stage, &id, "stay").await.0, StatusCode::OK);
    let told = "Merja : l'utilisateur veut traiter « Sauvegardes » ici";
    let heard = |chat: &Value| {
        let items = chat["items"].as_array().unwrap();
        items
            .iter()
            .any(|item| item["content"]["text"].as_str().is_some_and(|text| text.starts_with(told)))
    };
    stage.chat(&id, "avis", heard).await;
    stage.idle(&id).await;
    assert_eq!(propose(&mut tools, "Encore autre chose"), NO);
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_the_subject_starts_a_session_that_continues_this_one() {
    let mut stage = Stage::new();
    // Hors de la démonstration : aucun sous-agent n'y retient la demande.
    std::fs::create_dir_all(stage.paths.home.join("vide")).unwrap();
    stage.start().await;
    let request = json!({ "kind": "claude", "cwd": "~/vide", "permission_mode": "plan" });
    let (_, session) = stage.call(Method::POST, "/v1/sessions", Some(request)).await;
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "prête", |chat| chat["state"] == "ready").await;
    say(&stage, &id, "Un autre sujet").await;
    card(&stage, &id, true).await;
    stage.idle(&id).await;

    let (status, outcome) = decide(&stage, &id, "open").await;
    assert_eq!(status, StatusCode::OK, "{outcome}");
    let opened = &outcome["session"];
    let origin = get(&stage, &id, "").await;
    assert_eq!(
        (&opened["continues"], &opened["name"], &opened["cwd"], &opened["account_id"]),
        (&json!(id), &json!("Refonte de la page contact"), &origin["cwd"], &origin["account_id"]),
        "{opened}"
    );
    assert_eq!((&origin["topic"], &origin["state"]), (&json!(false), &json!("running")));
    assert_eq!(opened["permission_mode"], "plan", "{opened}");
    let next = opened["id"].as_str().unwrap();
    stage.chat(next, "demande", |chat| says(chat, "Reçu : Refais la page contact")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_merja_command_reports_a_subject_from_the_socket_or_the_drop() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = settled(&stage).await;
    let topic = |drop: Option<&std::path::Path>| {
        let mut command = stage.command(stage.paths.tools_bin().join("merja"));
        command.arg("topic").env("MERJA_SESSION", &id);
        if let Some(folder) = drop {
            command.env("HOME", "/dev/null").env("MERJA_DROP", folder);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let said = "Sauvegardes\nSauvegarde la base chaque nuit.\u{1b}[2J";
        writeln!(child.stdin.take().unwrap(), "{said}").unwrap();
        let done = child.wait_with_output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8(done.stdout).unwrap().trim().to_owned()
    };
    // Contexte inconnu : les demandes décident, et il en faut six. La démonstration en montre trois.
    let more = async |n: u32| {
        say(&stage, &id, &format!("point {n}")).await;
        stage.chat(&id, "point", |chat| says(chat, &format!("Reçu : point {n}"))).await;
        stage.idle(&id).await;
    };
    // Claude Code demande à chaque message, par son hook, s'il y a quelque chose à lui rappeler.
    let hook = |prompt: &str| {
        let mut command = stage.command(super::BINARY);
        command.arg("hook").env("MERJA_SESSION", &id);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let input = json!({ "hook_event_name": "UserPromptSubmit", "prompt": prompt });
        write!(child.stdin.take().unwrap(), "{input}").unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    more(1).await;
    assert_eq!(hook("cinquième demande"), "");
    more(2).await;
    let reminder: Value = serde_json::from_str(&hook("sixième demande")).unwrap();
    let reminder = reminder["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
    assert!(reminder.contains("`new_topic`"), "{reminder}");
    for silent in ["/clear", "Merja : le port répond."] {
        assert_eq!(hook(silent), "", "{silent}");
    }
    assert_eq!(topic(None), NO);
    more(3).await;
    let said = topic(Some(&super::waits::drop_folder(&stage, &id)));
    assert_eq!(said, SHOWN);
    let shown = get(&stage, &id, "/topic").await["topic"].clone();
    assert_eq!(shown["title"], "Sauvegardes");
    assert_eq!(shown["request"], "Sauvegarde la base chaque nuit.[2J");
}

/// Un avis de Merja ne se colle pas à la demande de reprise, qu'on doit pouvoir retrouver et retirer.
#[tokio::test(flavor = "multi_thread")]
async fn a_notice_stays_apart_from_the_recap_request() {
    let mut stage = Stage::new();
    stage.start().await;
    let id = settled(&stage).await;
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    say(&stage, &id, "patience").await;
    stage.chat(&id, "au travail", |chat| chat["busy"] == true).await;
    ask(&stage, &id, Value::Null).await;
    let path = format!("/v1/sessions/{id}/waits");
    let wanted = json!({ "event": "port", "target": port.to_string() });
    assert_eq!(stage.call(Method::POST, &path, Some(wanted)).await.0, StatusCode::CREATED);
    let _listening = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let start = Instant::now();
    loop {
        let queue = get(&stage, &id, "/queue").await;
        let items = queue["items"].as_array().unwrap().clone();
        if items.len() == 2 {
            assert_eq!((&items[0]["recap"], &items[1]["recap"]), (&json!(true), &Value::Null));
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(8), "{queue}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
