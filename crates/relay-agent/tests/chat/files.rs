//! Fichiers joints : déposés, reçus par le faux outil, puis oubliés avec la session.

use tokio::io::AsyncWriteExt;

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_any_type_reaches_the_tool_by_its_path() {
    let mut stage = Stage::new();
    stage.start().await;
    let request = json!({ "kind": "claude", "cwd": "~/atelier-velo" });
    let (_, session) = stage.call(Method::POST, "/v1/sessions", Some(request)).await;
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "démarrage", |chat| chat["state"] == "ready").await;
    // La démonstration laisse un sous-agent au travail, que la file attendrait.
    assert!(stage.send(&id, "relectures").await.0.is_success());
    stage.idle(&id).await;
    let kept = stage.paths.state().join("files").join(&id);
    let folder = format!("/v1/sessions/{id}/files");

    // Au-delà de la limite ordinaire d'un corps de requête, et sous un nom hostile.
    let data = vec![7_u8; 6 << 20];
    let (status, saved) = stage.upload(&format!("{folder}?name=..%2F..%2F-devis.pdf"), &data).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!((&saved["name"], &saved["size"]), (&json!("devis.pdf"), &json!(data.len())));
    let file = kept.join(saved["id"].as_str().unwrap()).join("devis.pdf");
    assert!(std::fs::read(&file).unwrap() == data);
    let (_, again) = stage.upload(&format!("{folder}?name=devis.pdf"), b"autre").await;
    assert_ne!(again["id"], saved["id"]);
    assert_eq!(std::fs::read(&file).unwrap().len(), data.len());
    let other = kept.join(again["id"].as_str().unwrap()).join("devis.pdf");

    let path = format!("/v1/sessions/{id}/chat/messages");
    let both = format!("{}\n{}", file.display(), other.display());
    for (text, ids, received) in [
        ("compare", json!([saved["id"], again["id"]]), format!("compare\n{both}")),
        ("", json!([saved["id"]]), format!("Fichier joint :\n{}", file.display())),
    ] {
        let message = json!({ "text": text, "files": ids });
        let (status, body) = stage.call(Method::POST, &path, Some(message)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        stage
            .chat(&id, "chemins reçus", |chat| {
                chat["items"].as_array().unwrap().iter().any(|item| {
                    item["content"]["type"] == "user" && item["content"]["text"] == received
                })
            })
            .await;
        stage.idle(&id).await;
    }

    // Par la file, le message garde les identifiants et reçoit les chemins à son départ.
    let queue = format!("/v1/sessions/{id}/queue");
    let message = json!({ "text": "en file", "files": [again["id"]] });
    let (status, body) = stage.call(Method::POST, &queue, Some(message)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["items"][0]["files"], json!([again["id"]]));
    let received = format!("en file\n{}", other.display());
    stage
        .chat(&id, "file d'attente", |chat| {
            chat["items"].as_array().unwrap().iter().any(|item| item["content"]["text"] == received)
        })
        .await;
    stage.idle(&id).await;

    for target in [&path, &queue] {
        let unknown = json!({ "text": "lis", "files": ["../../sessions.json"] });
        let (status, body) = stage.call(Method::POST, target, Some(unknown)).await;
        let found = (status, &body["error"]["code"]);
        assert_eq!(found, (StatusCode::NOT_FOUND, &json!("file_not_found")));
    }
    let lost = "/v1/sessions/..%2F../files?name=x";
    assert_eq!(stage.upload(lost, b"x").await.0, StatusCode::NOT_FOUND);

    // Trop gros d'après sa taille annoncée, puis coupé en route.
    let head = |length: u64| {
        format!(
            "POST {folder}?name=coupe.bin HTTP/1.1\r\nhost: relay\r\ncontent-length: {length}\r\n\r\n"
        )
    };
    let mut stream = UnixStream::connect(stage.paths.admin_socket()).await.unwrap();
    stream.write_all(head((100 << 20) + 1).as_bytes()).await.unwrap();
    let mut answer = vec![0; 64];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut answer))
        .await
        .expect("refusé sans attendre le corps")
        .unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 413"), "{}", String::from_utf8_lossy(&answer));
    let entries = || std::fs::read_dir(&kept).unwrap().count();
    assert_eq!(entries(), 2);
    let mut stream = UnixStream::connect(stage.paths.admin_socket()).await.unwrap();
    stream.write_all(head(1000).as_bytes()).await.unwrap();
    stream.write_all(b"debut").await.unwrap();
    let start = Instant::now();
    while entries() != 3 {
        assert!(start.elapsed() < Duration::from_secs(10), "envoi jamais commencé");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(stream);
    while entries() != 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "envoi interrompu jamais effacé");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let closed = stage.call(Method::DELETE, &format!("/v1/sessions/{id}"), None).await;
    assert!(closed.0.is_success(), "{closed:?}");
    assert!(!kept.exists(), "les fichiers suivent la session");
}
