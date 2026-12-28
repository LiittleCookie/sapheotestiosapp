//! PDF joints : lus par le vrai sous-processus de l'agent, et annoncés à l'outil.

use std::os::unix::fs::PermissionsExt;

use super::*;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/pdf/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_text_of_a_pdf_is_extracted_and_reaches_the_tool_before_the_original() {
    let mut stage = Stage::new();
    stage.start().await;
    let request = json!({ "kind": "claude", "cwd": "~/atelier-velo" });
    let (_, session) = stage.call(Method::POST, "/v1/sessions", Some(request)).await;
    let id = session["id"].as_str().unwrap().to_owned();
    stage.chat(&id, "démarrage", |chat| chat["state"] == "ready").await;
    assert!(stage.send(&id, "relectures").await.0.is_success());
    stage.idle(&id).await;
    let kept = stage.paths.state().join("files").join(&id);
    let folder = format!("/v1/sessions/{id}/files");

    let mut sent = Vec::new();
    for (name, data, text) in [
        ("facture", "facture.pdf", json!("extracted")),
        ("scan.pdf", "scan.pdf", json!("missing")),
        ("protege.pdf", "protege.pdf", json!("missing")),
        ("abime.pdf", "abime.pdf", json!("missing")),
        ("faux.pdf", "faux.pdf", Value::Null),
    ] {
        let (status, saved) = stage.upload(&format!("{folder}?name={name}"), &fixture(data)).await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        assert_eq!(saved["text"], text, "{name}");
        let saved_id = saved["id"].as_str().unwrap().to_owned();
        sent.push((kept.join(&saved_id).join(name), saved_id));
    }
    let (invoice, scan) = (&sent[0], &sent[1]);
    let extracted = invoice.0.with_file_name("facture.md");
    let text = std::fs::read_to_string(&extracted).unwrap();
    assert!(text.contains("|Pose de fenêtre|3|1240,50|"), "{text}");
    assert_eq!(std::fs::metadata(&extracted).unwrap().permissions().mode() & 0o777, 0o600);

    let path = format!("/v1/sessions/{id}/chat/messages");
    let message = json!({ "text": "compare", "files": [invoice.1, scan.1] });
    let (status, body) = stage.call(Method::POST, &path, Some(message)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let received = format!(
        "compare\nPas de texte extrait de scan.pdf : ouvrez l'original.\n{}\n\
         {} (original, seulement si le texte ne suffit pas)\n{}",
        extracted.display(),
        invoice.0.display(),
        scan.0.display()
    );
    stage
        .chat(&id, "texte puis original", |chat| {
            chat["items"].as_array().unwrap().iter().any(|item| item["content"]["text"] == received)
        })
        .await;
}
