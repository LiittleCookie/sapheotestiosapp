//! Le vrai binaire, dans un home jetable, vu par un client réseau.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use merja_agent::auth::Devices;
use merja_agent::paths::Paths;
use merja_agent::update::{AdminState, Updates, admin_state};
use merja_agent::util::sha256_hex;
use merja_protocol::stream::{FRAME_OUTPUT, FRAME_SNAPSHOT, ServerMessage, decode_frame};
use merja_protocol::system::UpdatePhase;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

const BINARY: &str = env!("CARGO_BIN_EXE_merja-agent");

/// N'accepte que le certificat attendu, comme le fera l'app.
#[derive(Debug)]
struct Pinned(String);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if sha256_hex(certificate) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("empreinte inattendue".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms =
            rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, certificate, signature, &algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms =
            rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, certificate, signature, &algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        provider.signature_verification_algorithms.supported_schemes()
    }
}

struct Home {
    dir: tempfile::TempDir,
    paths: Paths,
    child: Option<Child>,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let paths = Paths::at(&root);
        std::fs::create_dir_all(paths.config()).unwrap();
        std::fs::write(paths.config().join("config.json"), r#"{"port":0,"tailscale":false}"#)
            .unwrap();
        // Une crontab factice : celle de la machine ne doit jamais être touchée par un test.
        let home = Self { dir, paths, child: None };
        home.script(
            "crontab",
            r#"f="$HOME/crontab.txt"; if [ "$1" = -l ]; then cat "$f" 2>/dev/null; else cat > "$f"; fi"#,
        );
        home
    }

    fn root(&self) -> &Path {
        &self.paths.home
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.root().join("outils").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, program: impl AsRef<Path>) -> std::process::Command {
        let mut command = std::process::Command::new(program.as_ref());
        let tools = self.root().join("outils");
        command
            .env_clear()
            .env("HOME", self.root())
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .env("LANG", "C.UTF-8")
            .current_dir(self.root())
            .stdin(Stdio::null());
        // Banques de skills locales : aucun test ne sort sur le réseau.
        let banks = self.root().join("banques");
        if banks.is_dir() {
            command.env("MERJA_SKILLS_BASE", format!("file://{}", banks.display()));
        }
        command
    }

    async fn state(&self) -> AdminState {
        let start = Instant::now();
        loop {
            if let Some(state) = admin_state(&self.paths).await
                && !state.listening.is_empty()
            {
                return state;
            }
            assert!(start.elapsed() < Duration::from_secs(15), "l'agent ne répond pas");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    async fn start(&mut self) -> Client {
        let mut command = self.command(BINARY);
        command.args(["run", "--detached"]).stdout(Stdio::null()).stderr(Stdio::null());
        self.child = Some(command.spawn().unwrap());
        self.client().await
    }

    async fn client(&self) -> Client {
        let state = self.state().await;
        let token = Devices::load(&self.paths).unwrap().add("test").unwrap().token;
        Client {
            address: state.listening[0].clone(),
            fingerprint: merja_agent::tls::identity(&self.paths).unwrap().fingerprint,
            token,
        }
    }

    /// Arrêt brutal, comme un plantage.
    fn kill(&mut self) {
        let mut child = self.child.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }

    fn tmux(&self, args: &[&str]) -> std::process::Output {
        // La version du serveur : une autre ne saurait pas forcément lui parler.
        let bundled = self.paths.bundled_tmux();
        let binary = if bundled.exists() { bundled } else { "tmux".into() };
        let mut command = self.command(binary);
        command.arg("-S").arg(self.paths.tmux_socket()).args(args);
        // Juste écrit, le binaire reste « occupé » tant qu'un processus dupliqué par un autre test
        // pendant l'écriture n'a pas lancé son programme.
        for _ in 0..20 {
            match command.output() {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                output => return output.unwrap(),
            }
        }
        command.output().unwrap()
    }

    fn files(&self) -> BTreeSet<PathBuf> {
        fn walk(path: &Path, found: &mut BTreeSet<PathBuf>) {
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    walk(&entry.path(), found);
                } else {
                    found.insert(entry.path());
                }
            }
        }
        let mut found = BTreeSet::new();
        walk(self.root(), &mut found);
        found
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // Un agent installé tourne détaché : il est retrouvé par le chemin de son home.
        let _ =
            self.command("pkill").args(["-f", &format!("{}/", self.dir.path().display())]).status();
        if self.paths.state().exists() {
            self.tmux(&["kill-server"]);
        }
    }
}

#[derive(Clone)]
struct Client {
    address: String,
    fingerprint: String,
    token: String,
}

type Socket = WebSocketStream<TlsStream<TcpStream>>;

impl Client {
    async fn tls(&self) -> std::io::Result<TlsStream<TcpStream>> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned(self.fingerprint.clone())))
            .with_no_client_auth();
        let stream = TcpStream::connect(&self.address).await?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        connector.connect(ServerName::try_from("merja-agent").unwrap(), stream).await
    }

    async fn raw(
        &self,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (StatusCode, Value) {
        let stream = TokioIo::new(self.tls().await.unwrap());
        let (mut sender, connection) = hyper::client::conn::http1::handshake(stream).await.unwrap();
        tokio::spawn(connection);
        let mut request = Request::builder().method(method).uri(path).header("host", "merja");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Full::new(bytes::Bytes::from(body))).unwrap();
        let response = sender.send_request(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let token = format!("Bearer {}", self.token);
        let headers = [("authorization", &*token), ("content-type", "application/json")];
        let body = body.map(|body| body.to_string().into_bytes()).unwrap_or_default();
        self.raw(method, path, &headers, body).await
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.call(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path} : {body}");
        body
    }

    async fn socket(&self, path: &str) -> Socket {
        self.handshake(path).await.unwrap()
    }

    /// Le statut d'un WebSocket que l'agent refuse d'ouvrir.
    async fn refused(&self, path: &str) -> u16 {
        match self.handshake(path).await {
            Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
            other => panic!("{path} : {other:?}"),
        }
    }

    async fn handshake(&self, path: &str) -> Result<Socket, tungstenite::Error> {
        let mut request = format!("wss://merja-agent{path}").into_client_request().unwrap();
        let token = format!("Bearer {}", self.token).parse().unwrap();
        request.headers_mut().insert("authorization", token);
        let opened = tokio_tungstenite::client_async(request, self.tls().await.unwrap()).await?;
        Ok(opened.0)
    }

    async fn shell(&self) -> String {
        let request = json!({ "kind": "shell", "cols": 80, "rows": 24 });
        let (status, session) = self.call(Method::POST, "/v1/sessions", Some(request)).await;
        assert_eq!(status, StatusCode::CREATED, "{session}");
        session["id"].as_str().unwrap().to_owned()
    }
}

/// Client d'un terminal : vérifie que la numérotation n'a ni trou ni doublon.
struct Terminal {
    socket: Socket,
    epoch: String,
    resumed: bool,
    position: Option<u64>,
    received: Vec<u8>,
}

impl Terminal {
    async fn open(client: &Client, id: &str, query: &str) -> Self {
        let mut socket = client.socket(&format!("/v1/sessions/{id}/stream{query}")).await;
        let hello = loop {
            if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
                break serde_json::from_str(&text).unwrap();
            }
        };
        let ServerMessage::Hello { epoch, resumed, .. } = hello else { panic!("{hello:?}") };
        Self { socket, epoch, resumed, position: None, received: Vec::new() }
    }

    async fn step(&mut self) -> Option<ServerMessage> {
        let next = tokio::time::timeout(Duration::from_secs(15), self.socket.next());
        match next.await.expect("aucun message").unwrap().unwrap() {
            Message::Binary(frame) => {
                let (kind, seq, data) = decode_frame(&frame).unwrap();
                match kind {
                    FRAME_SNAPSHOT => self.position = Some(seq),
                    FRAME_OUTPUT => {
                        if let Some(position) = self.position {
                            assert_eq!(seq, position, "trou ou doublon dans le flux");
                        }
                        self.position = Some(seq + data.len() as u64);
                    }
                    _ => panic!("trame inconnue"),
                }
                self.received.extend_from_slice(data);
                None
            }
            Message::Text(text) => Some(serde_json::from_str(&text).unwrap()),
            _ => None,
        }
    }

    async fn until(&mut self, needle: &str) {
        while !self.received.windows(needle.len()).any(|window| window == needle.as_bytes()) {
            self.step().await;
        }
    }

    async fn write(&mut self, text: &str) {
        self.socket.send(Message::Binary(text.as_bytes().to_vec().into())).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn access_requires_a_valid_token_and_the_right_certificate() {
    let mut home = Home::new();
    let client = home.start().await;
    assert_eq!(client.get("/v1/health").await["api"], "v1");

    for token in [None, Some("Bearer"), Some("Bearer faux"), Some("Basic YTpi")] {
        let headers: Vec<_> = token.iter().map(|token| ("authorization", *token)).collect();
        for path in ["/v1/health", "/v1/sessions", "/v1/devices", "/v1/events", "/v1/config/mcp"] {
            let (status, body) = client.raw(Method::GET, path, &headers, vec![]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} {token:?}");
            assert_eq!(body["error"]["code"], "unauthorized");
        }
    }
    let token = format!("Bearer {}", client.token);
    let web = [("authorization", &*token), ("origin", "https://pirate.example")];
    assert_eq!(client.raw(Method::GET, "/v1/health", &web, vec![]).await.0, StatusCode::FORBIDDEN);
    let (status, _) = client.raw(Method::GET, "/admin/state", &web[..1], vec![]).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "l'administration n'est pas sur le réseau");
    let (status, body) =
        client.call(Method::POST, "/v1/sessions", Some(json!({"kind": "x"}))).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_body"))
    );

    let other = Client { fingerprint: "0".repeat(64), ..client.clone() };
    assert!(other.tls().await.is_err(), "un autre certificat doit être refusé");
    let plain = tokio::process::Command::new("curl")
        .args(["-s", "-m", "3", &format!("http://{}/v1/health", client.address)])
        .output()
        .await;
    assert!(plain.is_ok_and(|output| output.stdout.is_empty()), "pas de réponse en clair");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_device_is_cut_off() {
    let mut home = Home::new();
    let client = home.start().await;
    let (status, code) = client.call(Method::POST, "/v1/pairing", None).await;
    assert_eq!(status, StatusCode::CREATED);
    let claim =
        |code: &str| json!({ "code": code, "device_name": "iPhone" }).to_string().into_bytes();
    let headers = [("content-type", "application/json")];
    let path = "/v1/pairing/claim";
    let (status, _) = client.raw(Method::POST, path, &headers, claim("0000000000")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) =
        client.raw(Method::POST, path, &headers, claim(code["code"].as_str().unwrap())).await;
    assert_eq!(status, StatusCode::CREATED);
    let phone = Client { token: body["token"].as_str().unwrap().to_owned(), ..client.clone() };
    let id = client.shell().await;
    let mut terminal = Terminal::open(&phone, &id, "").await;
    terminal.step().await;
    let mut events = phone.socket("/v1/events").await;
    events.next().await.unwrap().unwrap();

    let device = format!("/v1/devices/{}", body["device_id"].as_str().unwrap());
    assert_eq!(client.call(Method::DELETE, &device, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(phone.call(Method::GET, "/v1/health", None).await.0, StatusCode::UNAUTHORIZED);
    let closed = async |socket: &mut Socket| {
        while let Some(Ok(message)) = socket.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    };
    let both = async { tokio::join!(closed(&mut terminal.socket), closed(&mut events)) };
    tokio::time::timeout(Duration::from_secs(5), both).await.expect("connexions encore ouvertes");
    assert_eq!(client.get("/v1/sessions").await[0]["state"], "running");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_is_only_paired_with_an_agent_it_can_reach() {
    let mut home = Home::new();
    let refusal = |home: &Home| {
        let output = home.command(BINARY).arg("pair").output().unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        String::from_utf8(output.stderr).unwrap()
    };
    assert!(refusal(&home).contains("not running"));
    let _client = home.start().await;
    assert!(refusal(&home).contains("no Tailscale address"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_resumes_exactly_after_a_cut_and_survives_a_crash() {
    let mut home = Home::new();
    let client = home.start().await;
    let id = client.shell().await;
    let mut first = Terminal::open(&client, &id, "?cols=100&rows=30").await;
    assert!(!first.resumed);
    first.until("$ ").await;
    first.write("stty size; for i in $(seq 1 3000); do echo ligne-$i; done; echo F''IN\r").await;
    first.until("30 100").await;
    first.until("ligne-50\r\n").await;
    let (epoch, position) = (first.epoch.clone(), first.position.unwrap());
    // Coupure sèche, sans fermeture propre.
    drop(first.socket);

    let query = format!("?since={position}&epoch={epoch}");
    let mut second = Terminal::open(&client, &id, &query).await;
    assert!(second.resumed, "la suite exacte doit être disponible");
    second.position = Some(position);
    second.until("FIN\r\n").await;
    let mut all = first.received;
    all.extend(&second.received);
    let all = String::from_utf8_lossy(&all).into_owned();
    let lines: Vec<&str> = all.lines().filter(|line| line.starts_with("ligne-")).collect();
    let expected: Vec<String> = (1..=3000).map(|index| format!("ligne-{index}")).collect();
    assert_eq!(lines, expected);

    second.write("echo avant-la-pa''nne; sleep 2; echo apres-la-pa''nne\r").await;
    second.until("avant-la-panne").await;
    home.kill();
    let client = home.start().await;
    let sessions = client.get("/v1/sessions").await;
    assert_eq!((&sessions[0]["id"], &sessions[0]["state"]), (&json!(id), &json!("running")));
    assert_eq!((&sessions[0]["cols"], &sessions[0]["rows"]), (&json!(100), &json!(30)));
    let mut third = Terminal::open(&client, &id, &query).await;
    assert!(!third.resumed, "la numérotation est repartie de zéro");
    third.until("avant-la-panne").await;
    third.until("apres-la-panne").await;

    let (status, _) = client.call(Method::DELETE, &format!("/v1/sessions/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    while !matches!(third.step().await, Some(ServerMessage::Ended { interrupted: false })) {}
    assert_eq!(client.get("/v1/sessions").await, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_conversation_is_reopened_where_it_was() {
    let mut home = Home::new();
    home.script("claude", r#"[ "$1" = --version ] && echo "2.1.0 (Claude Code)" && exit; echo "ARGS $*"; exec sleep 60"#);
    let client = home.start().await;
    let request = json!({ "kind": "claude", "name": "Essai \u{7}" });
    let (status, session) = client.call(Method::POST, "/v1/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let (id, conversation) =
        (session["id"].as_str().unwrap(), session["conversation_id"].as_str().unwrap());
    assert_eq!((&session["name"], &session["account_id"]), (&json!("Essai"), &json!("claude")));
    Terminal::open(&client, id, "").await.until(&format!("--session-id {conversation}")).await;

    // Redémarrage du VPS : tmux et l'agent disparaissent ensemble.
    home.tmux(&["kill-server"]);
    home.kill();
    let client = home.start().await;
    assert_eq!(client.get("/v1/sessions").await[0]["state"], "interrupted");
    let path = format!("/v1/sessions/{id}");
    let (status, _) = client.call(Method::GET, &format!("{path}/stream"), None).await;
    assert!(status.is_client_error());
    let journal = home.root().join(".claude/projects/x").join(format!("{conversation}.jsonl"));
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    std::fs::write(journal, "{}\n").unwrap();
    let (status, session) = client.call(Method::POST, &format!("{path}/reopen"), None).await;
    assert_eq!((status, &session["state"]), (StatusCode::OK, &json!("running")), "{session}");
    Terminal::open(&client, id, "").await.until(&format!("--resume {conversation}")).await;
    let (status, body) = client.call(Method::POST, &format!("{path}/reopen"), None).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("session_running")));
}

/// Une conversation passe d'un compte à l'autre, et revient.
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_goes_on_under_another_account() {
    let mut home = Home::new();
    home.script(
        "claude",
        r#"dir="${CLAUDE_CONFIG_DIR:-$HOME/.claude}"
case "$1 $2" in
"--version ") echo "2.1.0 (Claude Code)"; exit ;;
"auth status") [ -e "$dir/parti" ] && echo '{"loggedIn":false}' || echo '{"loggedIn":true}'; exit ;;
esac
echo "$4" >> "$dir/projects/x/$4.jsonl"
echo "ARGS $3 $4 COMPTE ${CLAUDE_CONFIG_DIR##*/}"; exec sleep 60"#,
    );
    for name in [".claude", ".claude-perso", ".claude-parti"] {
        std::fs::create_dir_all(home.root().join(name).join("projects/x")).unwrap();
    }
    std::fs::write(home.root().join(".claude-parti/parti"), "").unwrap();
    let client = home.start().await;
    let mut ids = Vec::new();
    for label in ["perso", "parti"] {
        let dir = home.root().join(format!(".claude-{label}"));
        let account = json!({ "tool": "claude", "label": label, "config_dir": dir });
        let (status, known) = client.call(Method::POST, "/v1/accounts", Some(account)).await;
        assert_eq!(status, StatusCode::CREATED, "{known}");
        let mut known = known["accounts"].as_array().unwrap().iter();
        let added = known.rfind(|account| account["label"] == label).unwrap();
        ids.push(added["id"].as_str().unwrap().to_owned());
    }
    let (_, session) =
        client.call(Method::POST, "/v1/sessions", Some(json!({ "kind": "claude" }))).await;
    let id = session["id"].as_str().unwrap();
    let conversation = session["conversation_id"].as_str().unwrap();
    Terminal::open(&client, id, "").await.until(&format!("--session-id {conversation}")).await;

    let path = format!("/v1/sessions/{id}/account");
    let go = async |account: &str| {
        client.call(Method::POST, &path, Some(json!({ "account_id": account }))).await
    };
    let refused = async |account: &str, code: &str| {
        let (status, body) = go(account).await;
        assert!(status.is_client_error());
        assert_eq!(body["error"]["code"], code);
    };
    refused("claude", "same_account").await;
    refused("inconnu", "account_not_found").await;
    refused(&ids[1], "account_logged_out").await;

    let (status, moved) = go(&ids[0]).await;
    assert_eq!((status, &moved["account_id"]), (StatusCode::OK, &json!(ids[0])), "{moved}");
    assert_eq!((&moved["id"], &moved["conversation_id"]), (&json!(id), &json!(conversation)));
    let resumed = format!("--resume {conversation} COMPTE .claude-perso");
    Terminal::open(&client, id, "").await.until(&resumed).await;

    // Retour : l'autre compte rapporte la suite.
    let (status, back) = go("claude").await;
    assert_eq!((status, &back["account_id"]), (StatusCode::OK, &json!("claude")), "{back}");
    Terminal::open(&client, id, "").await.until(&format!("--resume {conversation}")).await;
    let journal =
        |name: &str| home.root().join(name).join(format!("projects/x/{conversation}.jsonl"));
    let lines = |name: &str| std::fs::read_to_string(journal(name)).unwrap().lines().count();
    assert_eq!((lines(".claude"), lines(".claude-perso")), (3, 2));

    // Une suite différente sous l'autre compte n'est pas écrasée, et la session garde le sien.
    std::fs::write(journal(".claude-perso"), "autre suite\n").unwrap();
    refused(&ids[0], "conversation_diverged").await;
    let kept = client.get(&format!("/v1/sessions/{id}")).await;
    assert_eq!((&kept["account_id"], &kept["state"]), (&json!("claude"), &json!("running")));
    assert_eq!(std::fs::read_to_string(journal(".claude-perso")).unwrap(), "autre suite\n");
}

/// Le titre du terminal dit ce que fait l'outil, sauf si l'utilisateur a nommé la session.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_carries_the_task_announced_by_its_tool() {
    let mut home = Home::new();
    let script = r#"[ "$1" = --version ] && echo "2.1.0 (Claude Code)" && exit
printf '\033]0;✳ Claude Code\007'; sleep 1; printf '\033]0;⠐ Créneaux du samedi\007'; exec sleep 60"#;
    home.script("claude", script);
    let client = home.start().await;
    let create = json!({ "kind": "claude" });
    let (_, first) = client.call(Method::POST, "/v1/sessions", Some(create.clone())).await;
    let (_, second) = client.call(Method::POST, "/v1/sessions", Some(create)).await;
    assert_eq!((&first["name"], &second["name"]), (&json!("Claude Code"), &json!("Claude Code 2")));

    let path = format!("/v1/sessions/{}", first["id"].as_str().unwrap());
    let titled = async {
        loop {
            let sessions = client.get("/v1/sessions").await;
            let title = &sessions[0]["title"];
            if !title.is_null() {
                break title.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let title = tokio::time::timeout(Duration::from_secs(10), titled).await.expect("titre");
    assert_eq!(title, "Créneaux du samedi");
    let name = json!({ "name": "À moi" });
    let (_, renamed) = client.call(Method::PATCH, &path, Some(name)).await;
    assert_eq!((&renamed["name"], &renamed["title"]), (&json!("À moi"), &Value::Null));
}

/// Attend qu'une réponse remplisse une condition.
async fn eventually(client: &Client, path: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let wait = async {
        loop {
            let value = client.get(path).await;
            if ready(&value) {
                return value;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait).await.expect(path)
}

const FAKE_CLAUDE: &str = r#"case "$1 $2" in
"--version ") echo "$(cat "$HOME/version") (Claude Code)"; exit ;;
"install ") sleep "$(cat "$HOME/slow")"; echo 2.2.0 > "$HOME/version"; exit ;;
"auth status") echo '{"loggedIn":true,"loginExpiresAt":"2027-01-01T12:00:00.000Z"}'; exit ;;
"mcp list") echo "agenda: https://SECRET@mcp.example/mcp (HTTP) - ! Needs authentication"; exit ;;
esac
echo "lancé avec $* en $(cat "$HOME/version")"; exec sleep 60"#;

#[tokio::test(flavor = "multi_thread")]
async fn an_update_closes_the_sessions_in_the_way_then_reopens_them() {
    let mut home = Home::new();
    std::fs::write(home.root().join("version"), "2.1.0").unwrap();
    home.script("claude", FAKE_CLAUDE);
    let client = home.start().await;
    let create = json!({ "kind": "claude" });
    let (_, session) = client.call(Method::POST, "/v1/sessions", Some(create)).await;
    let id = session["id"].as_str().unwrap();
    Terminal::open(&client, id, "").await.until("en 2.1.0").await;

    // Sans accord, rien n'est fermé.
    std::fs::write(home.root().join("slow"), "2").unwrap();
    let path = "/v1/tools/claude/update";
    let (status, refused) = client.call(Method::POST, path, None).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::CONFLICT, &json!("sessions_open"))
    );
    assert_eq!(client.get("/v1/sessions").await[0]["state"], "running");

    let path = format!("{path}?close_sessions=true");
    let (status, job) = client.call(Method::POST, &path, None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    // Pendant l'opération, rien ne s'ouvre sur un outil à moitié remplacé.
    let create = || Some(json!({ "kind": "claude" }));
    for (path, body) in [("/v1/sessions", create()), (&format!("/v1/sessions/{id}/reopen"), None)] {
        let (status, refused) = client.call(Method::POST, path, body).await;
        assert_eq!(
            (status, &refused["error"]["code"]),
            (StatusCode::CONFLICT, &json!("tool_updating"))
        );
    }
    let (_, same) = client.call(Method::POST, &path, None).await;
    assert_eq!(same["id"], job["id"]);
    let job = format!("/v1/jobs/{}", job["id"].as_str().unwrap());
    let job = eventually(&client, &job, |job| job["state"] != "running").await;
    assert_eq!(job["state"], "succeeded", "{job}");
    let sessions = client.get("/v1/sessions").await;
    assert_eq!((sessions.as_array().unwrap().len(), &sessions[0]["id"]), (1, &session["id"]));
    Terminal::open(&client, id, "").await.until("en 2.2.0").await;
    let (status, other) = client.call(Method::POST, "/v1/sessions", create()).await;
    assert_eq!(status, StatusCode::CREATED, "{other}");
}

/// Un outil du catalogue : le vrai Claude Code peut tourner sur la machine qui lance les tests.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_tool_is_updated_on_its_own_but_never_under_a_session() {
    let mut home = Home::new();
    home.script("curl", "exit 22");
    let script = r#"v="$HOME/version"
case "$1" in --version) cat "$v"; exit ;; update) echo 1.1.0 > "$v"; exit ;; esac
echo "ouvert en $(cat "$v")"; exec sleep 60"#;
    std::fs::write(home.root().join("version"), "1.0.0").unwrap();
    home.script("goose", script);
    let client = home.start().await;
    let create = json!({ "kind": "assistant", "assistant": "goose" });
    let (status, session) = client.call(Method::POST, "/v1/sessions", Some(create)).await;
    assert_eq!((status, &session["name"]), (StatusCode::CREATED, &json!("Goose")), "{session}");
    let id = session["id"].as_str().unwrap();
    Terminal::open(&client, id, "").await.until("ouvert en 1.0.0").await;

    let path = "/v1/tools/auto-update";
    assert_eq!(client.get(path).await["enabled"], false);
    let enable = || Some(json!({ "enabled": true }));
    assert_eq!(client.call(Method::PUT, path, enable()).await.0, StatusCode::OK);
    let version = || std::fs::read_to_string(home.root().join("version")).unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(version(), "1.0.0");

    let session = format!("/v1/sessions/{id}");
    assert_eq!(client.call(Method::DELETE, &session, None).await.0, StatusCode::NO_CONTENT);
    // Le processus de la session peut mettre un instant à disparaître : la vérification est relancée.
    for _ in 0..40 {
        client.call(Method::PUT, path, enable()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        if version().trim() == "1.1.0" {
            break;
        }
    }
    let updated = eventually(&client, "/v1/assistants", |list| {
        list.as_array().unwrap().iter().any(|tool| tool["version"] == "1.1.0")
    });
    updated.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn logins_and_mcp_servers_say_when_to_sign_in_again() {
    let mut home = Home::new();
    std::fs::write(home.root().join("version"), "2.1.0").unwrap();
    home.script("claude", FAKE_CLAUDE);
    let client = home.start().await;
    let accounts = client.get("/v1/accounts").await;
    assert_eq!(accounts["accounts"][0]["login_expires_at_ms"], 1_798_804_800_000_i64);

    let health = "/v1/config/mcp/health";
    let check = eventually(&client, health, |check| check["checking"] == false).await;
    assert_eq!(check["servers"][0]["name"], "agenda");
    assert_eq!(check["servers"][0]["state"], "needs_login");
    assert!(!check.to_string().contains("SECRET"));

    // Seul un serveur donné par l'outil peut être reconnecté.
    let login = |name: &str| Some(json!({ "account_id": "claude", "name": name }));
    let path = "/v1/config/mcp/login";
    let (status, _) = client.call(Method::POST, path, login("autre")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, session) = client.call(Method::POST, path, login("agenda")).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let mut terminal = Terminal::open(&client, session["id"].as_str().unwrap(), "").await;
    terminal.until("mcp login --no-browser -- agenda").await;
}

/// Les limites se relèvent sans session : la demande n'attend pas la CLI, et un seul relevé court à
/// la fois par compte.
#[tokio::test(flavor = "multi_thread")]
async fn limits_are_read_without_a_session_and_without_waiting() {
    let mut home = Home::new();
    home.script(
        "claude",
        r#"case "$1 $2" in
"--version ") echo "2.1.0 (Claude Code)" ;;
"auth status") echo '{"loggedIn":true}' ;;
"-p /usage")
  echo "$*|${CLAUDE_CONFIG_DIR##*/}|${PWD##*/}|$(ls -A | wc -l)" >> "$HOME/releves"
  while [ ! -e "$HOME/pret" ]; do sleep 0.05; done
  echo '{"is_error":false,"result":"Current session: 12% used\\nCurrent week (Opus): 4% used\\nCurrent week (all models): 34% used"}' ;;
esac"#,
    );
    for name in [".claude/projects", ".claude-pro/projects"] {
        std::fs::create_dir_all(home.root().join(name)).unwrap();
    }
    let client = home.start().await;
    let health = client.get("/v1/health").await;
    let capabilities = health["capabilities"].as_array().unwrap();
    for wanted in ["usage.limits", "accounts.rename"] {
        assert!(capabilities.contains(&json!(wanted)), "{wanted}");
    }

    // La détection suffit à l'ajout.
    let detected = client.get("/v1/accounts").await["detected"][0].clone();
    let (status, known) = client.call(Method::POST, "/v1/accounts", Some(detected)).await;
    assert_eq!((status, &known["detected"]), (StatusCode::CREATED, &json!([])), "{known}");
    let added = known["accounts"].as_array().unwrap().iter().find(|a| a["default"] == false);
    let added = added.unwrap()["id"].as_str().unwrap().to_owned();

    // Renommer, le compte d'origine compris.
    for id in ["claude", &added] {
        let path = format!("/v1/accounts/{id}");
        let (status, known) =
            client.call(Method::PATCH, &path, Some(json!({ "label": " Maison " }))).await;
        assert_eq!(status, StatusCode::OK, "{known}");
        let mut accounts = known["accounts"].as_array().unwrap().iter();
        assert_eq!(accounts.find(|a| a["id"] == id).unwrap()["label"], "Maison");
        let (status, body) = client.call(Method::PATCH, &path, Some(json!({ "label": " " }))).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_label"))
        );
    }

    let asked = Instant::now();
    for _ in 0..3 {
        let (status, _) = client.call(Method::POST, "/v1/usage/limits", None).await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    let usage = client.get("/v1/usage").await;
    assert!(asked.elapsed() < Duration::from_secs(10), "{:?}", asked.elapsed());
    assert_eq!(usage["accounts"][0]["rate_limits"], Value::Null);
    let started = || std::fs::read_to_string(home.root().join("releves")).unwrap_or_default();
    let both = async {
        while started().lines().count() < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    // Les deux comptes sont lus en même temps : aucun n'a encore répondu.
    tokio::time::timeout(Duration::from_secs(20), both).await.expect("relevés");
    client.call(Method::POST, "/v1/usage/limits", None).await;

    std::fs::write(home.root().join("pret"), "").unwrap();
    let read = |usage: &Value| {
        usage["accounts"].as_array().unwrap().iter().all(|a| !a["rate_limits"].is_null())
    };
    let usage = eventually(&client, "/v1/usage", read).await;
    let limits = &usage["accounts"][0]["rate_limits"];
    assert_eq!(limits["limits"][0]["used_percent"], 12.0);
    assert_eq!(limits["limits"][1]["used_percent"], 34.0);
    assert_eq!(limits["model_limits"][0]["model"], "Opus");
    // Un relevé récent n'est pas refait.
    client.call(Method::POST, "/v1/usage/limits", None).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut calls: Vec<String> = started().lines().map(str::to_owned).collect();
    calls.sort();
    let arguments = "-p /usage --output-format json --no-session-persistence";
    let mut expected =
        [format!("{arguments}||usage-cwd|0"), format!("{arguments}|.claude-pro|usage-cwd|0")];
    expected.sort();
    assert_eq!(calls, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_starting_weight_is_measured_and_cut_for_one_project() {
    let mut home = Home::new();
    // Un Codex qui rend son texte de départ, plus court quand une skill lui est retirée.
    home.script(
        "codex",
        r#"[ "$1" = --version ] && echo "codex-cli 0.1.0" && exit 0
[ "$1" = debug ] || exit 0
listed='- longue: aide. (file: /s/longue/SKILL.md)\n'
case "$*" in *'"longue"'*) listed='' ;; esac
printf '[{"type":"message","role":"developer","content":[{"type":"input_text","text":"<skills_instructions>\\n%s- courte: aide. (file: /s/courte/SKILL.md)\\n</skills_instructions>"}]}]' "$listed""#,
    );
    let project = home.root().join("repos/demo");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(home.root().join(".codex")).unwrap();
    let client = home.start().await;
    let id = client.get("/v1/projects").await[0]["id"].as_str().unwrap().to_owned();
    let weight = format!("/v1/projects/{id}/weight?tool=codex");
    let cuts = format!("/v1/projects/{id}/cuts");
    let measured = async || {
        for _ in 0..100 {
            let read = client.get(&weight).await;
            if read["state"] != "measuring" {
                return read;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the measure never ended");
    };
    let skills = |read: &Value| -> Vec<(String, bool)> {
        let parts = read["parts"].as_array().unwrap();
        let part = parts.iter().find(|part| part["kind"] == "skills").unwrap();
        let items = part["items"].as_array().unwrap().iter();
        items.map(|one| (one["name"].as_str().unwrap().into(), one["off"] == true)).collect()
    };

    assert_eq!(client.get(&weight).await["state"], "missing");
    assert_eq!(client.call(Method::POST, &weight, None).await.0, StatusCode::ACCEPTED);
    let before = measured().await;
    assert_eq!(before["state"], "ready", "{before}");
    assert_eq!(skills(&before), [("courte".into(), false), ("longue".into(), false)]);

    let cut = json!({ "tool": "codex", "skills": ["longue"] });
    let (status, answer) = client.call(Method::PUT, &cuts, Some(cut)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let after = measured().await;
    assert_eq!(skills(&after), [("courte".into(), false), ("longue".into(), true)]);
    let total = |read: &Value| read["total"]["tokens"].as_u64().unwrap();
    assert!(total(&after) < total(&before), "{before} {after}");
    assert!(!home.root().join(".codex/config.toml").exists(), "les réglages ne changent pas");

    // Rétablir se fait par la même route, avec une liste vide.
    client.call(Method::PUT, &cuts, Some(json!({ "tool": "codex" }))).await;
    assert_eq!(total(&measured().await), total(&before));

    // Un outil qui ne le dit pas, et ce qui ne se coupe pas.
    let other = format!("/v1/projects/{id}/weight?tool=gemini");
    assert_eq!(client.get(&other).await["state"], "unavailable");
    for refused in [
        json!({ "tool": "gemini", "skills": ["x"] }),
        json!({ "tool": "vibe", "mcp": ["x"] }),
        json!({ "tool": "claude", "mcp": ["merja"] }),
        json!({ "tool": "codex", "skills": ["x\ny"] }),
    ] {
        let (status, body) = client.call(Method::PUT, &cuts, Some(refused.clone())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused} {body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn projects_tools_and_configuration_are_served() {
    let mut home = Home::new();
    home.script("codex", r#"[ "$1" = --version ] && echo "codex-cli 0.1.0"; exit 0"#);
    let project = home.root().join("repos/demo");
    std::fs::create_dir_all(&project).unwrap();
    assert!(
        home.command("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&project)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(project.join("CLAUDE.md"), "consigne").unwrap();
    std::fs::write(
        project.join(".mcp.json"),
        r#"{"mcpServers":{"x":{"command":"npx","args":["SECRET-1"],"env":{"CLE":"SECRET-2"}}}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.root().join(".claude")).unwrap();
    let client = home.start().await;

    let projects = client.get("/v1/projects").await;
    assert_eq!(
        (&projects[0]["name"], &projects[0]["git"]["branch"]),
        (&json!("demo"), &json!("main"))
    );
    let id = projects[0]["id"].as_str().unwrap();
    let detail = client.get(&format!("/v1/projects/{id}")).await;
    assert_eq!(detail["files"].as_array().unwrap().len(), 2);
    assert_eq!(client.get(&format!("/v1/projects/{id}/commits")).await, json!([]));
    let (status, _) = client.call(Method::GET, "/v1/projects/..%2F..%2Fetc", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let root = home.root().join("repos");
    let create = json!({ "name": "neuf", "root": "~/repos" });
    let (status, created) = client.call(Method::POST, "/v1/projects", Some(create)).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert!(root.join("neuf").is_dir());
    client.get(&format!("/v1/projects/{}", created["project_id"].as_str().unwrap())).await;
    // Un dossier absent est créé, mais jamais hors du home, même par un lien ou par `..`.
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), home.root().join("lien")).unwrap();
    for refused in ["/etc", "~", "~/../ailleurs", "~/neuf/../../ailleurs", "~/lien/neuf"] {
        let roots = json!({ "roots": [refused] });
        assert_eq!(
            client.call(Method::PUT, "/v1/roots", Some(roots)).await.0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{refused}"
        );
    }
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    let roots = json!({ "roots": ["~/repos", "~/travaux/clients"] });
    assert_eq!(client.call(Method::PUT, "/v1/roots", Some(roots)).await.0, StatusCode::OK);
    assert!(home.root().join("travaux/clients").is_dir());

    let tools = client.get("/v1/tools").await;
    assert_eq!(
        (&tools[1]["version"], &tools[1]["latest_version"]),
        (&json!("0.1.0"), &Value::Null)
    );
    let mcp = client.get(&format!("/v1/config/mcp?project={id}")).await;
    assert_eq!(mcp["servers"][0]["env_names"], json!(["CLE"]));
    assert!(!mcp.to_string().contains("SECRET"));
    let instructions = client.get("/v1/config/instructions").await;
    let file = instructions["files"][0]["id"].as_str().unwrap();
    let content = client.get(&format!("/v1/config/instructions/{file}")).await;
    assert_eq!(content["content"], "consigne");
    let usage = client.get("/v1/usage?days=3").await;
    assert_eq!((&usage["days"], &usage["accounts"][0]["tokens"]), (&json!(3), &Value::Null));
}

#[tokio::test(flavor = "multi_thread")]
async fn pull_requests_are_read_and_answered_through_gh() {
    let mut home = Home::new();
    let answers = home.root().join("reponses");
    std::fs::create_dir_all(&answers).unwrap();
    let head = "a312ffa8fba1016afb2e36322c7ffce06671492d";
    let mut pull = json!({
        "id": "PR_7", "number": 7, "title": "Choisir le vélo", "state": "OPEN", "isDraft": false,
        "url": "https://github.com/exemple/atelier/pull/7", "viewerDidAuthor": false,
        "headRefName": "reservation", "baseRefName": "main", "headRefOid": head,
        "additions": 2, "deletions": 1, "changedFiles": 1, "body": "Bonjour"
    });
    let list = json!({ "data": { "viewer": { "login": "lou" }, "asked": { "nodes": [{ "id": "PR_7" }] },
        "r0": { "pullRequests": { "totalCount": 1, "nodes": [&pull] } } } });
    std::fs::write(answers.join("liste"), list.to_string()).unwrap();
    pull["state"] = json!("MERGED");
    let detail = json!({ "data": { "viewer": { "login": "lou" },
        "repository": { "viewerPermission": "WRITE", "pullRequest": pull } } });
    std::fs::write(answers.join("detail"), detail.to_string()).unwrap();
    home.script(
        "gh",
        r#"cd "$HOME/reponses"; [ -e connecte ] || { [ "$1" = auth ] && echo "gh $*"; exit 4; }
case "$*" in
  *"/reviews "*) echo "$*" >> avis ;;
  *r0:*) cat liste ;;
  *graphql*) cat detail ;;
  *files*) echo '[{"filename":"a.ts","additions":2,"deletions":1,"patch":"@@ -1 +1 @@"}]' ;;
esac"#,
    );
    let project = home.root().join("repos/atelier");
    std::fs::create_dir_all(&project).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["remote", "add", "origin", "git@github.com:exemple/atelier.git"],
    ] {
        let mut git = home.command("git");
        assert!(git.args(args).current_dir(&project).status().unwrap().success());
    }
    let client = home.start().await;
    let id = client.get("/v1/projects").await[0]["id"].as_str().unwrap().to_owned();

    // Sans compte : l'app propose de se connecter, dans un vrai terminal.
    assert_eq!(client.get("/v1/pulls").await["access"], "signed_out");
    let (status, session) = client.call(Method::POST, "/v1/github/login", None).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let mut terminal = Terminal::open(&client, session["id"].as_str().unwrap(), "").await;
    terminal.until("gh auth login --hostname github.com --git-protocol https --web").await;

    std::fs::write(answers.join("connecte"), "").unwrap();
    let pulls = client.get("/v1/pulls").await;
    assert_eq!((&pulls["access"], &pulls["me"]), (&json!("ready"), &json!("lou")));
    let first = &pulls["repositories"][0];
    assert_eq!((&first["projects"], &first["pulls"][0]["asked"]), (&json!([id]), &json!(true)));

    let path = format!("/v1/projects/{id}/pulls/7");
    let detail = client.get(&path).await;
    assert_eq!((&detail["files"][0]["path"], &detail["can_merge"]), (&json!("a.ts"), &json!(true)));
    let review = json!({ "verdict": "approve", "head": head });
    let (status, _) = client.call(Method::POST, &format!("{path}/reviews"), Some(review)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let sent = std::fs::read_to_string(answers.join("avis")).unwrap();
    assert!(sent.contains("event=APPROVE") && sent.contains(head), "{sent}");
    let merge = json!({ "method": "squash", "head": head });
    let (status, merged) = client.call(Method::POST, &format!("{path}/merge"), Some(merge)).await;
    assert_eq!((status, &merged["state"]), (StatusCode::OK, &json!("merged")));
}

#[tokio::test(flavor = "multi_thread")]
async fn worktrees_are_shown_named_and_kept_while_a_program_works_there() {
    let mut home = Home::new();
    home.script("gh", "exit 4");
    let project = home.root().join("repos/atelier");
    std::fs::create_dir_all(&project).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=E",
            "-c",
            "user.email=e@example.com",
            "commit",
            "-qm",
            "Début",
            "--allow-empty",
        ],
        &["remote", "add", "origin", "git@github.com:exemple/atelier.git"],
        // Créé à la main, hors de Merja.
        &["worktree", "add", "-q", "-b", "essai", "../../essai"],
    ] {
        let mut git = home.command("git");
        assert!(git.args(args).current_dir(&project).status().unwrap().success(), "{args:?}");
    }
    let copy = home.root().join("essai");
    let client = home.start().await;
    let id = client.get("/v1/projects").await[0]["id"].as_str().unwrap().to_owned();
    let worktrees = format!("/v1/projects/{id}/worktrees");

    let request = json!({ "kind": "shell", "cwd": copy, "cols": 80, "rows": 24 });
    let (status, session) = client.call(Method::POST, "/v1/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let mut sleeping = home.command("sleep").arg("60").current_dir(&copy).spawn().unwrap();

    let shown = client.get(&worktrees).await;
    assert_eq!(shown["pulls_known"], false, "gh n'est pas connecté");
    assert_eq!(shown["worktrees"][0]["main"], true);
    assert_eq!(shown["worktrees"][0]["sessions"], json!([]));
    let tree = &shown["worktrees"][1];
    assert_eq!(
        (&tree["branch"], &tree["ours"], &tree["changes"]),
        (&json!("essai"), &json!(false), &json!(0))
    );
    assert_eq!(tree["sessions"], json!([session["id"]]));
    let ran = json!({ "pid": sleeping.id(), "name": "sleep" });
    assert!(tree["processes"].as_array().unwrap().contains(&ran), "{tree}");

    let label = format!("{worktrees}/label?path={}", copy.display());
    let wanted = json!({ "name": "Essai tarifs", "note": "À revoir" });
    assert_eq!(client.call(Method::PUT, &label, Some(wanted)).await.0, StatusCode::NO_CONTENT);
    let elsewhere = format!("{worktrees}/label?path={}", home.root().display());
    let (status, _) = client.call(Method::PUT, &elsewhere, Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let color = format!("/v1/projects/{id}/color");
    let wrong = json!({ "color": "bleu" });
    let (status, refused) = client.call(Method::PUT, &color, Some(wrong)).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_color"))
    );
    let blue = json!({ "color": "#336699" });
    assert_eq!(client.call(Method::PUT, &color, Some(blue)).await.0, StatusCode::NO_CONTENT);
    assert_eq!(client.get("/v1/projects").await[0]["color"], "#336699");
    assert_eq!(client.get(&format!("/v1/projects/{id}")).await["color"], "#336699");
    assert_eq!(client.get(&worktrees).await["worktrees"][1]["name"], "Essai tarifs");

    // La session fermée, le programme lancé à côté retient encore la copie.
    let path = format!("/v1/sessions/{}", session["id"].as_str().unwrap());
    client.call(Method::DELETE, &path, None).await;
    let removal = format!("/v1/projects/{id}/copies?path={}", copy.display());
    let (status, refused) = client.call(Method::DELETE, &removal, None).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::CONFLICT, &json!("copy_has_processes"))
    );
    let named = format!("sleep ({})", sleeping.id());
    assert!(refused["error"]["message"].as_str().unwrap().contains(&named), "{refused}");
    assert!(copy.is_dir());
    sleeping.kill().unwrap();
    sleeping.wait().unwrap();
    let (status, removed) = client.call(Method::DELETE, &removal, None).await;
    assert_eq!((status, copy.exists()), (StatusCode::OK, false), "{removed}");
    let saved = std::fs::read_to_string(home.paths.config().join("projects.json")).unwrap();
    assert!(!saved.contains("Essai tarifs") && saved.contains("#336699"), "{saved}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_in_development_is_found_in_its_worktree() {
    if !Path::new("/usr/bin/python3").exists() {
        eprintln!("NON VÉRIFIÉ : Python absent de cette machine");
        return;
    }
    let mut home = Home::new();
    let project = home.root().join("repos/demo");
    let tree = home.root().join("ailleurs/demo-menu");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        let mut command = home.command("git");
        command.args(["-c", "user.name=Essai", "-c", "user.email=essai@example.com"]).args(args);
        assert!(command.current_dir(&project).status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "Début"]);
    git(&["worktree", "add", "-q", "-b", "menu/hiver", tree.to_str().unwrap()]);
    std::fs::create_dir_all(tree.join("apps/web")).unwrap();
    std::fs::write(tree.join("apps/web/index.html"), "<h1>Bonjour</h1>").unwrap();
    // Un port libre choisi par le système, écrit au lancement.
    let serve = |folder: &Path| {
        let mut command = home.command("/usr/bin/python3");
        command.args(["-u", "-m", "http.server", "0", "--bind", "127.0.0.1"]).current_dir(folder);
        let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut line = String::new();
        let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut output, &mut line).unwrap();
        let port = line.split("port ").nth(1).and_then(|rest| rest.split(' ').next()).unwrap();
        (child, port.parse::<u16>().unwrap())
    };
    let (mut app, port) = serve(&tree.join("apps/web"));
    // Hors de tout projet : rien à montrer.
    let (mut stranger, hidden) = serve(home.root());
    let client = home.start().await;
    let projects = client.get("/v1/projects").await;

    let ports = eventually(&client, "/v1/ports", |ports| ports[0].is_object()).await;
    assert_eq!(ports.as_array().unwrap().len(), 1, "{ports}");
    let found = &ports[0];
    assert_eq!(
        (&found["port"], &found["host"], &found["page"], &found["branch"], &found["folder"]),
        (&json!(port), &json!("127.0.0.1"), &json!(true), &json!("menu/hiver"), &json!(tree))
    );
    assert_eq!(found["project_id"], projects[0]["id"]);
    assert!(found["program"].as_str().unwrap().starts_with("python"), "{found}");

    // L'iPhone la voit à travers l'agent, connexion par connexion.
    let mut tunnel = client.socket(&format!("/v1/ports/{port}/stream")).await;
    let request = "GET /index.html HTTP/1.0\r\n\r\n";
    let (start, end) = request.split_at(9);
    for part in [start, end] {
        tunnel.send(Message::Binary(part.as_bytes().to_vec().into())).await.unwrap();
    }
    let mut page = Vec::new();
    // Python ferme après sa réponse : le WebSocket aussi.
    while let Some(Ok(message)) =
        tokio::time::timeout(Duration::from_secs(10), tunnel.next()).await.unwrap()
    {
        if let Message::Binary(data) = message {
            page.extend_from_slice(&data);
        }
    }
    let page = String::from_utf8(page).unwrap();
    assert!(page.starts_with("HTTP/1.0 200") && page.ends_with("<h1>Bonjour</h1>"), "{page}");
    // Ni l'app d'un autre dossier, ni un service du serveur.
    let own = client.address.rsplit(':').next().unwrap().parse().unwrap();
    for closed in [hidden, own] {
        assert_eq!(client.refused(&format!("/v1/ports/{closed}/stream")).await, 404);
    }

    app.kill().unwrap();
    app.wait().unwrap();
    assert_eq!(client.get("/v1/ports").await, json!([]));
    stranger.kill().unwrap();
    stranger.wait().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bundled_tmux_comes_before_the_one_of_the_system() {
    if merja_agent::tmux::server::BUNDLED.is_none() {
        eprintln!("NON VÉRIFIÉ : lancer scripts/build-tmux.sh pour embarquer tmux");
        return;
    }
    let mut home = Home::new();
    // Version acceptable, mais incapable d'ouvrir quoi que ce soit.
    home.script("tmux", "echo tmux 3.5a");
    let client = home.start().await;
    let health = client.get("/v1/health").await;
    assert_eq!(health["tmux"]["bundled"], true);
    let id = client.shell().await;
    let mut terminal = Terminal::open(&client, &id, "").await;
    terminal.write("echo é-漢-👍; tput colors; echo F''IN\r").await;
    terminal.until("é-漢-👍\r\n256\r\nFIN").await;
    home.tmux(&["kill-server"]);
}

/// Un ancien serveur qui finit de s'arrêter reçoit la demande de démarrage, puis disparaît avec elle.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_start_of_tmux_is_asked_again() {
    let system = Path::new("/usr/bin/tmux");
    if merja_agent::tmux::server::BUNDLED.is_some() || !system.exists() {
        eprintln!("NON VÉRIFIÉ : il faut le tmux du système, et un agent compilé sans le sien");
        return;
    }
    let mut home = Home::new();
    home.script(
        "tmux",
        r#"case "$*" in *start-server*)
  n=$(cat "$HOME/starts" 2>/dev/null || echo 0); echo $((n + 1)) > "$HOME/starts"
  case "$n" in 0) exit 0 ;; 1) echo "server exited unexpectedly" >&2; exit 1 ;; esac ;;
esac
exec /usr/bin/tmux "$@""#,
    );
    let client = home.start().await;
    let id = client.shell().await;
    Terminal::open(&client, &id, "").await.until("$ ").await;
    assert_eq!(std::fs::read_to_string(home.root().join("starts")).unwrap(), "3\n");
    home.tmux(&["kill-server"]);
}

/// Un tmux arrêté pendant que son lecteur ne lit plus garde sa prise et coupe toute demande.
#[tokio::test(flavor = "multi_thread")]
async fn a_tmux_that_never_finishes_stopping_is_replaced() {
    let mut home = Home::new();
    std::fs::create_dir_all(home.paths.tmux_socket().parent().unwrap()).unwrap();
    let flood = "while :; do echo ligne; done";
    let made = home.tmux(&["-f", "/dev/null", "new-session", "-d", "-s", "x", flood]);
    assert!(made.status.success(), "{made:?}");
    let mut reader = home.command("tmux");
    reader.arg("-S").arg(home.paths.tmux_socket()).args(["-C", "attach", "-t", "x"]);
    let mut reader = reader.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    // Le temps de remplir le tube que personne ne lit.
    tokio::time::sleep(Duration::from_secs(1)).await;
    home.tmux(&["kill-server"]);
    let refused = home.tmux(&["start-server"]);
    let refused = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(refused.contains("server exited unexpectedly"), "{refused}");

    let client = home.start().await;
    let id = client.shell().await;
    Terminal::open(&client, &id, "").await.until("$ ").await;
    let _ = reader.kill();
    let _ = reader.wait();
}

/// Une mise à jour de l'agent peut apporter un autre tmux, qui ne sait pas parler au serveur en marche.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_tmux_waits_until_no_session_depends_on_the_old_one() {
    let system = Path::new("/usr/bin/tmux");
    let version = |health: &Value| health["tmux"]["version"].as_str().unwrap().to_owned();
    if merja_agent::tmux::server::BUNDLED.is_none() || !system.exists() {
        eprintln!("NON VÉRIFIÉ : il faut le tmux embarqué et celui du système");
        return;
    }
    let mut home = Home::new();
    let target = home.paths.bundled_tmux();
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::create_dir_all(home.paths.state()).unwrap();
    std::fs::copy(system, &target).unwrap();
    let old = String::from_utf8(home.tmux(&["-V"]).stdout).unwrap();
    let old = old.trim().trim_start_matches("tmux ").to_owned();
    assert!(
        home.tmux(&["-f", "/dev/null", "new-session", "-d", "-s", "r-ancien"]).status.success()
    );
    home.tmux(&["set", "-g", "exit-empty", "off"]);

    let client = home.start().await;
    assert_eq!(version(&client.get("/v1/health").await), old);
    let mut terminal = Terminal::open(&client, "r-ancien", "").await;
    terminal.write("echo tou''jours\r").await;
    terminal.until("toujours").await;
    drop(terminal);

    client.call(Method::DELETE, "/v1/sessions/r-ancien", None).await;
    home.kill();
    let client = home.start().await;
    assert_ne!(version(&client.get("/v1/health").await), old);
    let id = client.shell().await;
    let mut terminal = Terminal::open(&client, &id, "").await;
    terminal.write("echo nou''veau\r").await;
    terminal.until("nouveau").await;
    home.tmux(&["kill-server"]);
}

#[tokio::test]
async fn a_skill_is_previewed_installed_and_removed() {
    let mut home = Home::new();
    let repo = home.root().join("banques/me/bank.git");
    let folder = repo.join("skills/demo");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("SKILL.md"), "---\nname: demo\n---\nBonjour\n").unwrap();
    for args in [
        &["init", "-q"][..],
        &["config", "uploadpack.allowFilter", "true"],
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
        &["add", "-A"],
        &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "x"],
    ] {
        let status = home.command("/usr/bin/git").arg("-C").arg(&repo).args(args).status();
        assert!(status.unwrap().success());
    }
    let client = home.start().await;

    let library = client.get("/v1/library").await;
    assert!(library["banks"].as_array().unwrap().len() > 1);
    assert_eq!(library["installed"], json!([]));
    let bank = client.get("/v1/library/bank?source=me/bank").await;
    let commit = bank["commit"].as_str().unwrap();
    let query = format!("source=me/bank&commit={commit}&path=skills/demo");
    let preview = client.get(&format!("/v1/library/skill?{query}")).await;
    assert_eq!(preview["name"], "demo");

    let request = json!({
        "source": "me/bank", "commit": commit, "path": "skills/demo", "tools": ["codex"]
    });
    let (status, installed) = client.call(Method::POST, "/v1/library/install", Some(request)).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let file = home.root().join(".agents/skills/demo/SKILL.md");
    assert!(file.is_file());

    std::fs::write(&file, "changé").unwrap();
    let id = installed["id"].as_str().unwrap();
    let path = format!("/v1/library/installed/{id}");
    let (status, error) = client.call(Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "skill_modified");
    let (status, _) = client.call(Method::DELETE, &format!("{path}?force=true"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!file.exists());

    let (status, error) = client.call(Method::GET, "/v1/library/bank?source=a/b/c", None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["error"]["code"], "invalid_source");
}

/// Le client envoie ses en-têtes, puis fait attendre son corps.
async fn slow_request(client: &Client, path: &str, length: usize) -> TlsStream<TcpStream> {
    use tokio::io::AsyncWriteExt;
    let mut stream = client.tls().await.unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nhost: merja\r\nauthorization: Bearer {}\r\n\
         content-type: application/json\r\ncontent-length: {length}\r\n\r\n",
        client.token
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    stream
}

#[tokio::test(flavor = "multi_thread")]
async fn revocation_stops_even_a_flooded_terminal_and_a_pending_request() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut home = Home::new();
    let client = home.start().await;
    let credentials = Devices::load(&home.paths).unwrap().add("perdu").unwrap();
    let lost = Client { token: credentials.token, ..client.clone() };
    let id = client.shell().await;
    let mut terminal = Terminal::open(&lost, &id, "").await;
    terminal.until("$ ").await;
    // La sortie déborde et l'appareil ne la lit plus : l'envoi ne s'arrête jamais.
    terminal.write("timeout 4 yes; read -r ligne; $ligne\r").await;
    let body = json!({ "kind": "shell", "cols": 80, "rows": 24 }).to_string();
    let mut pending = slow_request(&lost, "/v1/sessions", body.len()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    let device = format!("/v1/devices/{}", credentials.device_id);
    assert_eq!(client.call(Method::DELETE, &device, None).await.0, StatusCode::NO_CONTENT);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = terminal.socket.send(Message::Binary(b"touch intrusion\r".to_vec().into())).await;
    let _ = pending.write_all(body.as_bytes()).await;
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), pending.read_to_end(&mut answer)).await;
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!home.root().join("intrusion").exists(), "saisie acceptée après la révocation");
    assert_eq!(client.get("/v1/sessions").await.as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_cannot_hold_the_agent_with_unfinished_requests() {
    let mut home = Home::new();
    let client = home.start().await;
    let stranger = Client { token: "faux".into(), ..client.clone() };
    let open = (0..256).map(|_| slow_request(&stranger, "/v1/pairing/claim", 50));
    let held = futures_util::future::join_all(open).await;
    let answer = tokio::time::timeout(Duration::from_secs(14), client.get("/v1/health")).await;
    assert!(answer.is_ok(), "l'agent reste bloqué");
    drop(held);
}

/// Le maintien des sessions accordé par un administrateur est vu sans redémarrer l'agent.
#[tokio::test(flavor = "multi_thread")]
async fn missing_permissions_are_reported_until_they_are_granted() {
    let mut home = Home::new();
    home.script("systemctl", "exit 1");
    home.script("loginctl", r#"cat "$HOME/linger" 2>/dev/null || echo no"#);
    // Un serveur nu : ni curl, ni Git, et un installateur de paquets.
    for program in ["sh", "id", "cat", "bash"] {
        let link = home.root().join("outils").join(program);
        std::os::unix::fs::symlink(format!("/usr/bin/{program}"), link).unwrap();
    }
    home.script("apt-get", "exit 1");
    let mut command = home.command(BINARY);
    command.env("PATH", home.root().join("outils")).env("INVOCATION_ID", "essai");
    command.arg("run").stdout(Stdio::null()).stderr(Stdio::null());
    home.child = Some(command.spawn().unwrap());
    let client = home.client().await;

    let needs = client.get("/v1/needs").await;
    assert_eq!(needs["missing"], json!(["linger", "git", "curl"]));
    let command = needs["command"].as_str().unwrap();
    assert!(command.contains("loginctl enable-linger "), "{command}");
    assert!(command.ends_with("apt-get install -y ca-certificates git curl"), "{command}");
    assert_eq!(client.get("/v1/health").await["service"]["linger"], false);
    // L'installation d'un outil dit pourquoi elle est impossible, au lieu d'échouer en route.
    let (status, body) = client.call(Method::POST, "/v1/tools/codex/install", None).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("curl_missing")));

    std::fs::write(home.root().join("linger"), "yes").unwrap();
    home.script("git", "exit 1");
    home.script("curl", "exit 1");
    let needs = client.get("/v1/needs").await;
    assert_eq!((&needs["missing"], &needs["command"]), (&json!([]), &Value::Null));
    assert_eq!(client.get("/v1/health").await["service"]["linger"], true);
    let (status, body) = client.call(Method::POST, "/v1/needs/terminal", None).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("nothing_to_fix")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_project_runs_nothing() {
    use std::os::unix::ffi::OsStrExt;
    let mut home = Home::new();
    let trap = home.root().join("repos/#(touch $HOME/PIEGE)#{pid}#[bold]");
    std::fs::create_dir_all(&trap).unwrap();
    let git = |args: &[&str]| {
        assert!(home.command("git").args(args).current_dir(&trap).status().unwrap().success());
    };
    git(&["init", "-q"]);
    std::fs::write(trap.join("a"), "1").unwrap();
    git(&["add", "a"]);
    let filter =
        |prefix: &str, suffix: &str| [prefix.as_bytes(), b"\xff", suffix.as_bytes()].concat();
    let mut config = std::fs::read(trap.join(".git/config")).unwrap();
    let clean = format!("\"]\n\tclean = touch {}/PIEGE\n", home.root().display());
    config.extend(filter("[filter \"", &clean));
    std::fs::write(trap.join(".git/config"), config).unwrap();
    std::fs::write(trap.join(".gitattributes"), filter("* filter=", "\n")).unwrap();
    std::fs::write(trap.join("a"), "2").unwrap();
    for (name, target) in [("zero", "/dev/zero"), ("boucle", ".git")] {
        std::fs::create_dir(home.root().join("repos").join(name)).unwrap();
        std::os::unix::fs::symlink(target, home.root().join("repos").join(name).join(".git"))
            .unwrap();
    }
    let tube = home.root().join("repos/tube");
    std::fs::create_dir(&tube).unwrap();
    assert!(home.command("mkfifo").arg(tube.join(".git")).status().unwrap().success());

    let client = home.start().await;
    let listed = tokio::time::timeout(Duration::from_secs(8), client.get("/v1/projects")).await;
    let listed = listed.expect("le parcours est bloqué");
    let name = trap.file_name().unwrap().as_bytes();
    let found = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|project| project["name"].as_str().unwrap().as_bytes() == name);
    let found = found.expect("le dépôt piégé reste listé");
    client.get(&format!("/v1/projects/{}", found["id"].as_str().unwrap())).await;
    let request = json!({ "kind": "shell", "cwd": trap, "cols": 200, "rows": 24 });
    let (status, session) = client.call(Method::POST, "/v1/sessions", Some(request)).await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let mut terminal = Terminal::open(&client, session["id"].as_str().unwrap(), "").await;
    terminal.write("[ -f .gitattributes ] && echo bon-dos''sier\r").await;
    terminal.until("bon-dossier").await;
    assert!(!home.root().join("PIEGE").exists(), "une commande du dépôt a été exécutée");
}

fn post_update(binary: &[u8]) -> String {
    format!("/v1/agent/update?sha256={}", sha256_hex(binary))
}

#[tokio::test(flavor = "multi_thread")]
async fn install_update_roll_back_and_uninstall() {
    let home = Home::new();
    std::fs::create_dir_all(home.root().join(".ssh")).unwrap();
    std::fs::write(home.root().join(".ssh/authorized_keys"), "ssh-ed25519 AAAA moi@mac\n").unwrap();
    std::fs::write(home.root().join("crontab.txt"), "0 3 * * * sauvegarde\n").unwrap();
    let config = home.paths.config().join("config.json");
    let mut before = home.files();
    before.remove(&config);

    let plan = home.command(BINARY).args(["install", "--plan", "--no-systemd"]).output().unwrap();
    assert!(plan.status.success());
    assert!(!home.paths.binary().exists(), "le plan ne doit rien faire");
    let output =
        home.command(BINARY).args(["install", "--no-systemd", "--device", "Mac"]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let installed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(installed["service"]["mode"], "detached");
    let client = Client {
        address: installed["listening"][0].as_str().unwrap().to_owned(),
        fingerprint: installed["fingerprint"].as_str().unwrap().to_owned(),
        token: installed["token"].as_str().unwrap().to_owned(),
    };
    let id = client.shell().await;
    let mut terminal = Terminal::open(&client, &id, "").await;
    terminal.write("echo tou''jours-la\r").await;
    terminal.until("toujours-la").await;

    let send = async |client: &Client, binary: Vec<u8>| {
        let token = format!("Bearer {}", client.token);
        let path = post_update(&binary);
        client.raw(Method::POST, &path, &[("authorization", &token)], binary).await
    };
    let finished = async || {
        let start = Instant::now();
        // L'agent redémarre pendant ce temps : l'état se suit sur le disque.
        while Updates::new(&home.paths).status().phase == UpdatePhase::Restarting {
            assert!(start.elapsed() < Duration::from_secs(80), "mise à jour jamais terminée");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let state = home.state().await;
        let client = Client { address: state.listening[0].clone(), ..client.clone() };
        let status = client.get("/v1/agent/update").await;
        (client, status, state.build_id)
    };

    // Une compilation différente du même agent : quelques octets de plus à la fin du fichier.
    let mut newer = std::fs::read(BINARY).unwrap();
    newer.extend_from_slice(b"autre compilation");
    let token = format!("Bearer {}", client.token);
    let (path, headers) = (post_update(b"autre chose"), [("authorization", &*token)]);
    let (_, damaged) = client.raw(Method::POST, &path, &headers, newer.clone()).await;
    assert_eq!(damaged["error"]["code"], "checksum_mismatch");
    assert_eq!(
        send(&client, b"#!/bin/sh\nexit 0\n".to_vec()).await.1["error"]["code"],
        "binary_rejected"
    );
    let (status, body) = send(&client, newer.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (client, status, build) = finished().await;
    assert_eq!(status["phase"], "succeeded", "{status}");
    assert_eq!(build, sha256_hex(&newer)[..12]);

    // Une version qui passe l'essai à blanc mais plante au démarrage.
    let broken = b"#!/bin/sh\n[ \"$1\" = self-check ] && echo '{\"version\":\"9.9.9\",\"api\":\"v1\"}' && exit 0\nexit 1\n";
    let (status, body) = send(&client, broken.to_vec()).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (client, status, build) = finished().await;
    assert_eq!(status["phase"], "rolled_back", "{status}");
    assert_eq!(build, sha256_hex(&newer)[..12], "la version précédente doit être revenue");
    Terminal::open(&client, &id, "").await.until("toujours-la").await;

    let refused = home.command(home.paths.binary()).arg("uninstall").output().unwrap();
    assert!(!refused.status.success(), "un terminal ouvert doit demander confirmation");
    let removed =
        home.command(home.paths.binary()).args(["uninstall", "--force"]).output().unwrap();
    assert!(removed.status.success(), "{}", String::from_utf8_lossy(&removed.stderr));
    let mut after = home.files();
    after.retain(|path| !path.ends_with(".bash_history"));
    assert_eq!(after, before, "la désinstallation doit rendre le home tel qu'il était");
    let crontab = std::fs::read_to_string(home.root().join("crontab.txt")).unwrap();
    assert_eq!(crontab, "0 3 * * * sauvegarde\n");
    assert!(admin_state(&home.paths).await.is_none());
}

/// Installe l'agent comme le ferait l'app, et rend de quoi le joindre.
fn run_install(home: &Home, flags: &[&str]) -> std::process::Output {
    let mut command = home.command(BINARY);
    command.args(["install", "--no-systemd", "--device", "Mac"]).args(flags);
    command.output().unwrap()
}

fn installed_client(output: &std::process::Output) -> Client {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let installed: Value = serde_json::from_slice(&output.stdout).unwrap();
    Client {
        address: installed["listening"][0].as_str().unwrap().to_owned(),
        fingerprint: installed["fingerprint"].as_str().unwrap().to_owned(),
        token: installed["token"].as_str().unwrap().to_owned(),
    }
}

/// Attend la fin d'une bascule, et rend de quoi joindre l'agent revenu.
async fn settled(home: &Home, client: &Client) -> (Client, Value) {
    let start = Instant::now();
    while Updates::new(&home.paths).status().phase == UpdatePhase::Restarting {
        assert!(start.elapsed() < Duration::from_secs(80), "bascule jamais terminée");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let state = home.state().await;
    let client = Client { address: state.listening[0].clone(), ..client.clone() };
    let status = client.get("/v1/agent/update").await;
    (client, status)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_previous_version_can_be_brought_back_and_left_again() {
    let home = Home::new();
    let client = installed_client(&run_install(&home, &[]));
    let first = sha256_hex(&std::fs::read(BINARY).unwrap())[..12].to_owned();
    let versions = client.get("/v1/agent/versions").await;
    assert_eq!(versions["current"]["build_id"], *first);
    assert_eq!(versions["previous"], Value::Null);
    assert!(versions["installed_at_ms"].as_i64().unwrap() > 0, "{versions}");
    let (status, body) = client.call(Method::POST, "/v1/agent/rollback", None).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("no_previous_version"))
    );

    let mut newer = std::fs::read(BINARY).unwrap();
    newer.extend_from_slice(b"autre compilation");
    let second = sha256_hex(&newer)[..12].to_owned();
    let token = format!("Bearer {}", client.token);
    let headers = [("authorization", &*token)];
    let (status, body) = client.raw(Method::POST, &post_update(&newer), &headers, newer).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (mut client, status) = settled(&home, &client).await;
    assert_eq!(status["phase"], "succeeded", "{status}");

    // Aller, puis retour : la version quittée devient la précédente.
    for (from, to) in [(&second, &first), (&first, &second)] {
        let versions = client.get("/v1/agent/versions").await;
        assert_eq!(versions["current"]["build_id"], **from);
        assert_eq!(versions["previous"]["build_id"], **to, "{versions}");
        assert_eq!(versions["previous"]["version"], env!("CARGO_PKG_VERSION"));
        let (status, body) = client.call(Method::POST, "/v1/agent/rollback", None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let (back, status) = settled(&home, &client).await;
        assert_eq!(status["phase"], "succeeded", "{status}");
        assert_eq!(home.state().await.build_id, *to);
        client = back;
    }

    // Une version rappelée qui ne démarre plus : l'agent revient seul, et ne la propose plus.
    let broken = b"#!/bin/sh\n[ \"$1\" = self-check ] && echo '{\"version\":\"0.0.1\",\"api\":\"v1\"}' && exit 0\nexit 1\n";
    let digest = sha256_hex(broken);
    merja_agent::update::store(&home.paths, broken, &digest).unwrap();
    let record = home.paths.state().join("versions.json");
    let mut known: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    known["previous"] = json!(&digest[..12]);
    std::fs::write(&record, known.to_string()).unwrap();
    assert_eq!(client.get("/v1/agent/versions").await["previous"]["version"], "0.0.1");
    let (status, body) = client.call(Method::POST, "/v1/agent/rollback", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (client, status) = settled(&home, &client).await;
    assert_eq!(status["phase"], "rolled_back", "{status}");
    assert_eq!(home.state().await.build_id, second);
    assert_eq!(client.get("/v1/agent/versions").await["previous"], Value::Null);

    // Un binaire abîmé n'est pas une version à laquelle revenir.
    let kept = home.paths.versions().join(&first);
    std::fs::create_dir_all(&kept).unwrap();
    // Il répond encore à l'essai à blanc : seule son empreinte dit qu'il a changé.
    std::fs::write(kept.join("merja-agent"), broken).unwrap();
    let executable = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(kept.join("merja-agent"), executable).unwrap();
    known["previous"] = json!(&first);
    std::fs::write(&record, known.to_string()).unwrap();
    assert_eq!(client.get("/v1/agent/versions").await["previous"], Value::Null);
    let (status, body) = client.call(Method::POST, "/v1/agent/rollback", None).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("no_previous_version"))
    );
}

/// Publie `binary` comme la version `version`, signée par `keys`. Le faux `curl` lit dans le dossier `publié`.
fn publish(home: &Home, keys: &minisign::KeyPair, version: &str, signed_as: &str, binary: &[u8]) {
    let folder = home.root().join("publié");
    std::fs::create_dir_all(&folder).unwrap();
    let arch = std::env::consts::ARCH;
    let comment = format!("timestamp:1\tfile:merja-agent-{arch}\tversion:{signed_as}");
    let made = minisign::sign(Some(&keys.pk), &keys.sk, binary, Some(&comment), None).unwrap();
    let url = format!("https://exemple.test/merja-agent-{arch}");
    let signature = BASE64.encode(made.to_string());
    let build = json!({ "url": url, "signature": signature });
    let notice = json!({ "version": version, "builds": { arch: build } });
    std::fs::write(folder.join("agent.json"), notice.to_string()).unwrap();
    std::fs::write(folder.join(format!("merja-agent-{arch}")), binary).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_fetches_the_published_version_and_refuses_any_other() {
    let home = Home::new();
    let keys =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    // `--output` puis le fichier, `--` puis l'adresse : seul le dernier morceau de l'adresse compte.
    home.script(
        "curl",
        r#"while [ $# -gt 0 ]; do case "$1" in --output) out="$2"; shift;; --) url="$2"; shift;; esac; shift; done
case "$url" in https://exemple.test/*) cp "$HOME/publié/${url##*/}" "$out" || exit 22;; *) exit 3;; esac"#,
    );
    let public = BASE64.encode(keys.pk.to_box().unwrap().to_string());
    let mut command = home.command(BINARY);
    command
        .args(["install", "--no-systemd", "--device", "Mac"])
        .env("MERJA_AGENT_URL", "https://exemple.test/agent.json")
        .env("MERJA_UPDATE_PUBKEY", public);
    let client = installed_client(&command.output().unwrap());
    let running = home.state().await.build_id;
    let capabilities = client.get("/v1/health").await["capabilities"].clone();
    assert!(capabilities.as_array().unwrap().contains(&json!("agent.release")));
    let ask = async || client.call(Method::POST, "/v1/agent/release", None).await;

    // Rien n'est encore publié : la version reste inconnue, sans rien prétendre.
    let unknown = json!({ "version": null, "update_available": null, "checked_at_ms": null });
    assert_eq!(client.get("/v1/agent/release").await, unknown);
    let (status, body) = ask().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_GATEWAY, &json!("release_unreachable"))
    );

    let mut newer = std::fs::read(BINARY).unwrap();
    newer.extend_from_slice(b"version publiee");
    let refused = async |code: &str| {
        let (status, body) = ask().await;
        assert!(status.is_client_error(), "{status} {body}");
        assert_eq!(body["error"]["code"], *code, "{body}");
        assert_eq!(home.state().await.build_id, running, "rien ne doit avoir bougé");
        assert_eq!(client.get("/v1/agent/update").await["phase"], "idle");
    };
    publish(&home, &keys, env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_VERSION"), &newer);
    refused("already_installed").await;
    let stranger =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    publish(&home, &stranger, "99.0.0", "99.0.0", &newer);
    refused("signature_refused").await;
    publish(&home, &keys, "99.0.0", "0.1.0", &newer);
    refused("signature_refused").await;
    let left = std::fs::read_dir(home.paths.state().join("download")).unwrap().count();
    assert_eq!(left, 0, "aucun téléchargement ne reste sur le disque");

    publish(&home, &keys, "99.0.0", "99.0.0", &newer);
    // La version lue plus haut est gardée dix minutes : seule l'installation relit toujours.
    let (status, body) = ask().await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (client, status) = settled(&home, &client).await;
    assert_eq!(status["phase"], "succeeded", "{status}");
    assert_eq!(home.state().await.build_id, sha256_hex(&newer)[..12]);
    assert_eq!(client.get("/v1/agent/versions").await["previous"]["build_id"], *running);
    let release = client.get("/v1/agent/release").await;
    assert_eq!(
        (&release["version"], &release["update_available"]),
        (&json!("99.0.0"), &json!(true))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn installing_over_another_version_asks_first() {
    let home = Home::new();
    let other =
        b"#!/bin/sh\n[ \"$1\" = self-check ] && echo '{\"version\":\"9.9.9\",\"api\":\"v1\"}'\n";
    let folder = merja_agent::update::store(&home.paths, other, &sha256_hex(other)).unwrap();
    merja_agent::update::activate(&home.paths, &folder).unwrap();
    let before = home.files();

    let refused = run_install(&home, &[]);
    assert!(!refused.status.success());
    let said: Value = serde_json::from_slice(&refused.stdout).unwrap();
    let expected = json!({
        "code": "agent_version_differs", "installed": "9.9.9", "proposed": env!("CARGO_PKG_VERSION"),
    });
    assert_eq!(said, expected);
    assert_eq!(home.files(), before, "un refus n'écrit rien");
    assert_eq!(std::fs::read(home.paths.binary()).unwrap(), other);

    let client = installed_client(&run_install(&home, &["--replace"]));
    let versions = client.get("/v1/agent/versions").await;
    assert_eq!(versions["previous"]["version"], "9.9.9", "{versions}");
    // La même version se réinstalle sans rien demander, et la précédente reste.
    let client = installed_client(&run_install(&home, &[]));
    assert_eq!(client.get("/v1/agent/versions").await["previous"]["version"], "9.9.9");
}

/// Un agent d'avant le changement de nom compte comme les autres : on demande, et on peut y revenir.
#[tokio::test(flavor = "multi_thread")]
async fn installing_over_an_agent_of_the_former_name_asks_first() {
    let home = Home::new();
    let at = |path: &str| home.paths.home.join(path);
    let other =
        b"#!/bin/sh\n[ \"$1\" = self-check ] && echo '{\"version\":\"0.5.0\",\"api\":\"v1\"}'\n";
    let binary =
        at(&format!(".local/share/ancien/versions/{}/ancien-agent", &sha256_hex(other)[..12]));
    for (path, content) in [(&binary, &other[..]), (&at(".config/ancien/devices.json"), b"[]")] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::create_dir_all(at(".local/bin")).unwrap();
    std::os::unix::fs::symlink(&binary, at(".local/bin/ancien-agent")).unwrap();
    let before = home.files();

    let refused = run_install(&home, &[]);
    assert!(!refused.status.success());
    let said: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(
        (&said["code"], &said["installed"]),
        (&json!("agent_version_differs"), &json!("0.5.0"))
    );
    assert_eq!(home.files(), before, "un refus n'écrit rien");

    let client = installed_client(&run_install(&home, &["--replace"]));
    let versions = client.get("/v1/agent/versions").await;
    assert_eq!(versions["previous"]["version"], "0.5.0", "{versions}");
}
