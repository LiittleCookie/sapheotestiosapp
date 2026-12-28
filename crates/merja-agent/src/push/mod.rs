//! Notifications et activités en direct des iPhone reliés à ce serveur.
//!
//! L'agent observe, `plan` décide, `seal` chiffre, `apns` envoie, à Apple ou par le relais. Sans appareil inscrit,
//! ou sans moyen de le joindre, rien ne tourne et aucun fil de conversation n'est ouvert.

mod apns;
mod plan;
mod seal;

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use merja_protocol::live::Live;
use merja_protocol::push::{
    PushActivity, PushDevice, PushEnvironment, PushKey, PushKeyInfo, PushOutcome, PushPreferences,
    PushRelay, PushSounds, PushStatus,
};
use merja_protocol::system::Event;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;

use self::apns::{Apns, Kind, Message, Refusal, Signer};
use self::plan::{DISMISS_MS, Memory, News, Note, Reach, STALE_MS, Step};
use crate::app::App;
use crate::error::{ApiError, ApiResult};
use crate::live::Reading;
use crate::paths::Paths;
use crate::util::{now_ms, read_json, write_json};

/// Les changements d'un même instant partent ensemble.
const SETTLE: Duration = Duration::from_millis(400);
const TICK: Duration = Duration::from_secs(2);
const TOKEN_LIMIT: usize = 512;
const PEM_LIMIT: usize = 4096;
/// Une question reste utile une heure à un téléphone éteint, pas le lendemain.
const ALERT_KEPT_MS: i64 = 3_600_000;

/// Un iPhone inscrit, tel qu'il est gardé sur le disque.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    environment: PushEnvironment,
    bundle: String,
    seal_key: String,
    alert_token: Option<String>,
    start_token: Option<String>,
    preferences: PushPreferences,
    #[serde(default)]
    sounds: Option<PushSounds>,
    #[serde(default)]
    relay: Option<PushRelay>,
    #[serde(default)]
    activity: Option<Shown>,
    /// L'utilisateur a retiré la dernière activité : ne pas la lui remettre sous les yeux.
    #[serde(default)]
    dismissed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Shown {
    token: String,
    started_at_ms: i64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    key: Option<PushKey>,
    devices: HashMap<String, Saved>,
}

/// Ce qui ne survit pas à un redémarrage.
#[derive(Default)]
struct Track {
    memory: Memory,
    last: Option<PushOutcome>,
    /// Heure du dernier envoi à l'activité : iOS ignore ce qui n'est pas plus récent.
    stamp: i64,
}

pub struct Push {
    path: std::path::PathBuf,
    book: Mutex<Book>,
    tracks: Mutex<HashMap<String, Track>>,
    apns: Option<Apns>,
    changed: Notify,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unregistered() -> ApiError {
    ApiError::conflict("push_not_registered", "this device is not registered for notifications")
}

fn hexadecimal(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= TOKEN_LIMIT
        && token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn bundle_id(text: &str) -> bool {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-';
    (3..=155).contains(&text.len()) && text.bytes().all(allowed)
}

/// Nom d'un fichier de l'app, jamais un chemin.
fn sound_file(name: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    (1..=64).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(plain)
}

/// Un nom d'hôte complet, sans port ni chemin, et un permis d'un seul tenant.
fn is_relay(relay: &PushRelay) -> bool {
    let host = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-');
    let permit = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    (4..=253).contains(&relay.host.len())
        && relay.host.contains('.')
        && relay.host.bytes().all(host)
        && (1..=256).contains(&relay.permit.len())
        && relay.permit.bytes().all(permit)
}

impl Push {
    pub fn load(paths: &Paths) -> io::Result<Self> {
        let path = paths.config().join("push.json");
        let book: Book = read_json(&path)?.unwrap_or_default();
        let apns = Apns::new(book.key.as_ref().and_then(Signer::new));
        Ok(Self::with(path, book, apns))
    }

    fn with(path: std::path::PathBuf, book: Book, apns: Option<Apns>) -> Self {
        let (book, tracks) = (Mutex::new(book), Mutex::default());
        Self { path, book, tracks, apns, changed: Notify::new() }
    }

    /// Modifie et enregistre ; un échec d'écriture laisse tout en l'état sur le disque.
    fn change<T>(&self, change: impl FnOnce(&mut Book) -> T) -> ApiResult<T> {
        let mut book = lock(&self.book);
        let result = change(&mut book);
        write_json(&self.path, &*book)
            .map_err(|error| ApiError::internal("the registration could not be saved", error))?;
        drop(book);
        self.changed.notify_one();
        Ok(result)
    }

    pub fn status(&self, device: &str) -> PushStatus {
        let book = lock(&self.book);
        let info = |key: &PushKey| PushKeyInfo {
            key_id: key.key_id.clone(),
            team_id: key.team_id.clone(),
        };
        let saved = book.devices.get(device);
        PushStatus {
            key: book.key.as_ref().map(info),
            registered: saved.is_some(),
            activity: saved.is_some_and(|saved| saved.activity.is_some()),
            relay: book.key.is_none() && saved.is_some_and(|saved| saved.relay.is_some()),
            last: lock(&self.tracks).get(device).and_then(|track| track.last.clone()),
        }
    }

    pub async fn set_key(&self, key: PushKey) -> ApiResult<()> {
        let refused = || ApiError::invalid("bad_push_key", "this is not an APNs key");
        if key.pem.len() > PEM_LIMIT {
            return Err(refused());
        }
        let signer = Signer::new(&key).ok_or_else(refused)?;
        self.change(|book| book.key = Some(key))?;
        if let Some(apns) = &self.apns {
            apns.set_signer(Some(signer)).await;
        }
        Ok(())
    }

    pub async fn remove_key(&self) -> ApiResult<()> {
        self.change(|book| book.key = None)?;
        if let Some(apns) = &self.apns {
            apns.set_signer(None).await;
        }
        Ok(())
    }

    pub fn register(&self, device: &str, request: PushDevice) -> ApiResult<()> {
        let tokens = [&request.alert_token, &request.start_token];
        let sounds = request.sounds.iter().flat_map(|own| [&own.asks, &own.done, &own.error]);
        if !bundle_id(&request.bundle)
            || seal::key(&request.seal_key).is_none()
            || tokens.into_iter().flatten().any(|token| !hexadecimal(token))
            || sounds.flatten().any(|name| !sound_file(name))
            || request.relay.as_ref().is_some_and(|relay| !is_relay(relay))
        {
            return Err(ApiError::invalid("bad_push_device", "malformed registration"));
        }
        // Un permis neuf efface le refus du précédent : l'app n'a plus à en redemander un.
        let renewed = |saved: &Saved| saved.relay != request.relay;
        if lock(&self.book).devices.get(device).is_some_and(renewed) {
            self.track(device, |track| track.last = None);
        }
        self.change(|book| {
            let before = book.devices.remove(device);
            // La même app, avec un jeton renouvelé : son activité est toujours à l'écran.
            let same = before.filter(|before| {
                before.environment == request.environment
                    && before.bundle == request.bundle
                    && before.seal_key == request.seal_key
            });
            let dismissed = same.as_ref().is_some_and(|before| before.dismissed);
            let saved = Saved {
                environment: request.environment,
                bundle: request.bundle,
                seal_key: request.seal_key,
                alert_token: request.alert_token,
                start_token: request.start_token,
                preferences: request.preferences,
                sounds: request.sounds,
                relay: request.relay,
                activity: same.and_then(|before| before.activity),
                dismissed,
            };
            book.devices.insert(device.to_owned(), saved);
        })
    }

    pub fn show_activity(&self, device: &str, activity: PushActivity) -> ApiResult<()> {
        if activity.token.as_deref().is_some_and(|token| !hexadecimal(token)) {
            return Err(ApiError::invalid("bad_push_device", "malformed token"));
        }
        let swept = activity.token.is_none() && activity.dismissed;
        let shown = activity
            .token
            .map(|token| Shown { token, started_at_ms: activity.started_at_ms.min(now_ms()) });
        let known = self.change(|book| {
            let saved = book.devices.get_mut(device)?;
            // Une activité que l'agent a lui-même terminée n'a pas été balayée, quoi qu'en dise iOS.
            saved.dismissed = swept && (saved.activity.is_some() || saved.dismissed);
            let before = std::mem::replace(&mut saved.activity, shown);
            let token = |shown: &Option<Shown>| shown.as_ref().map(|shown| shown.token.clone());
            Some(token(&before) != token(&saved.activity))
        })?;
        if known.ok_or_else(unregistered)? {
            lock(&self.tracks).entry(device.to_owned()).or_default().memory.activity_known();
        }
        Ok(())
    }

    pub fn forget(&self, device: &str) -> ApiResult<()> {
        lock(&self.tracks).remove(device);
        if !lock(&self.book).devices.contains_key(device) {
            return Ok(());
        }
        self.change(|book| drop(book.devices.remove(device)))
    }

    /// Envoie une notification d'essai et rend la réponse d'Apple.
    pub async fn test(&self, device: &str) -> ApiResult<PushOutcome> {
        let saved = lock(&self.book).devices.get(device).cloned().ok_or_else(unregistered)?;
        let token = saved.alert_token.clone().ok_or_else(unregistered)?;
        self.send(device, &saved.trial(device, token)).await;
        lock(&self.tracks).get(device).and_then(|track| track.last.clone()).ok_or_else(unregistered)
    }

    async fn has_key(&self) -> bool {
        match &self.apns {
            Some(apns) => apns.ready().await,
            None => false,
        }
    }

    async fn ready(&self) -> bool {
        let (registered, relayed) = {
            let book = lock(&self.book);
            let relayed = book.devices.values().any(|saved| saved.relay.is_some());
            (!book.devices.is_empty(), relayed)
        };
        registered && (relayed || self.has_key().await)
    }

    /// Envoie, retient l'issue et oublie un jeton dont Apple ne veut plus.
    async fn send(&self, device: &str, message: &Message) -> bool {
        let Some(apns) = &self.apns else { return false };
        let sent = apns.send(message).await;
        let reason = sent.as_ref().err().map(|refusal| refusal.reason().to_owned());
        if let Some(reason) = &reason {
            tracing::warn!(reason, kind = ?message.kind, "notification not delivered");
        }
        let accepted = sent.is_ok();
        lock(&self.tracks).entry(device.to_owned()).or_default().last =
            Some(PushOutcome { at_ms: now_ms(), accepted, reason });
        if let Err(Refusal::Gone(_)) = sent {
            let drop_token = |book: &mut Book| {
                let Some(saved) = book.devices.get_mut(device) else { return };
                let same = |token: &Option<String>| token.as_ref() == Some(&message.token);
                if same(&saved.alert_token) {
                    saved.alert_token = None;
                }
                if same(&saved.start_token) {
                    saved.start_token = None;
                }
                if saved.activity.as_ref().is_some_and(|shown| shown.token == message.token) {
                    // Apple ne connaît plus un jeton que personne n'a rendu : l'activité a été balayée, app fermée.
                    (saved.activity, saved.dismissed) = (None, true);
                }
            };
            // Déjà journalisé par `change` : l'envoi suivant échouera de la même façon.
            let _ = self.change(drop_token);
            if message.kind == Kind::Activity {
                self.track(device, |track| track.memory.forget_activity());
            }
        }
        accepted
    }

    fn track<T>(&self, device: &str, with: impl FnOnce(&mut Track) -> T) -> T {
        with(lock(&self.tracks).entry(device.to_owned()).or_default())
    }

    async fn deliver(&self, reading: &Reading, seen: &HashMap<String, i64>, now: i64) {
        let own = self.has_key().await;
        let devices: Vec<(String, Saved)> = {
            let book = lock(&self.book);
            let reached = book.devices.iter().filter(|(_, saved)| own || saved.relay.is_some());
            reached.map(|(id, saved)| (id.clone(), saved.clone())).collect()
        };
        for (id, saved) in devices {
            let steps = self.track(&id, |track| {
                track.memory.next(reading, saved.reach(seen.get(&id).copied(), !own), now)
            });
            for step in steps {
                let ends = matches!(step, Step::End { .. });
                let stamp = self.track(&id, |track| {
                    track.stamp = (track.stamp + 1).max(now / 1000);
                    track.stamp
                });
                match saved.compose(&id, &step, &reading.live, now, stamp) {
                    Ok(Some(message)) => drop(self.send(&id, &message).await),
                    Ok(None) => {}
                    Err(error) => tracing::error!(%error, "notification not prepared"),
                }
                if ends {
                    let end = |book: &mut Book| {
                        if let Some(saved) = book.devices.get_mut(&id) {
                            saved.activity = None;
                        }
                    };
                    let _ = self.change(end);
                }
            }
        }
    }

    /// Suit les agents tant qu'un iPhone est inscrit et qu'une clé ou un relais permet de lui parler.
    pub async fn watch(app: Weak<App>) {
        let Some(mut events) = app.upgrade().map(|app| app.events.subscribe()) else { return };
        loop {
            let Some(running) = app.upgrade() else { return };
            let ready = running.push.ready().await;
            if ready {
                let reading = running.live.read(&running).await;
                let devices = running.devices.list(None).into_iter();
                let seen = devices.filter_map(|device| Some((device.id, device.last_seen_ms?)));
                running.push.deliver(&reading, &seen.collect(), now_ms()).await;
            }
            let changed = async {
                running.push.changed.notified().await;
            };
            tokio::select! {
                () = changed => {}
                () = tokio::time::sleep(TICK), if ready => {}
                () = moved(&mut events) => tokio::time::sleep(SETTLE).await,
            }
        }
    }
}

/// Attend un changement des sessions, d'un fil, ou du nom d'un dossier de travail.
async fn moved(events: &mut tokio::sync::broadcast::Receiver<Event>) {
    use merja_protocol::system::Topic;
    loop {
        match events.recv().await {
            Ok(Event::Changed {
                topic: Topic::Sessions | Topic::Chat | Topic::Projects, ..
            })
            | Err(RecvError::Lagged(_)) => return,
            Ok(_) => {}
            Err(RecvError::Closed) => return std::future::pending().await,
        }
    }
}

fn words(note: &Note) -> &'static str {
    match note {
        Note::Asks => "ask",
        Note::Done(_) => "done",
        Note::Limited(_) => "limit",
        Note::Working => "working",
    }
}

/// Sans son choisi, la clé manque : la notification s'affiche sans bruit.
fn ring(alert: &mut Value, sound: Option<&str>) {
    if let Some(sound) = sound {
        alert["sound"] = json!(sound);
    }
}

impl Saved {
    /// « En cours » ne sonne jamais, quel que soit le choix de l'iPhone.
    fn sound(&self, News { note, silent }: &News) -> Option<&str> {
        if *silent || *note == Note::Working {
            return None;
        }
        let Some(own) = &self.sounds else { return Some("default") };
        match note {
            Note::Asks => own.asks.as_deref(),
            Note::Done(_) => own.done.as_deref(),
            Note::Limited(_) => own.error.as_deref(),
            Note::Working => None,
        }
    }

    fn reach(&self, seen_ms: Option<i64>, relayed: bool) -> Reach {
        Reach {
            preferences: self.preferences,
            alerts: self.alert_token.is_some(),
            start: self.start_token.is_some() && !self.dismissed,
            activity: self.activity.as_ref().map(|shown| shown.started_at_ms),
            seen_ms,
            relayed,
        }
    }

    fn message(
        &self,
        token: String,
        kind: Kind,
        priority: u8,
        expires_at_ms: i64,
        body: Value,
    ) -> Message {
        Message {
            environment: self.environment,
            bundle: self.bundle.clone(),
            token,
            kind,
            priority,
            expires_at_ms,
            collapse: None,
            relay: self.relay.clone(),
            body,
        }
    }

    /// Notification d'essai, demandée depuis les réglages de l'app.
    fn trial(&self, device: &str, token: String) -> Message {
        let mut aps = json!({
            "alert": { "title-loc-key": "push.test.title", "loc-key": "push.test.body" },
        });
        ring(&mut aps, self.sound(&News { note: Note::Asks, silent: false }));
        let body = json!({ "aps": aps, "link": device });
        self.message(token, Kind::Alert, 10, now_ms() + ALERT_KEPT_MS, body)
    }

    /// Le texte visible par Apple est toujours générique : l'app le traduit, puis l'extension de
    /// notification et l'activité lisent le détail chiffré.
    fn compose(
        &self,
        device: &str,
        step: &Step,
        live: &Live,
        now: i64,
        stamp: i64,
    ) -> io::Result<Option<Message>> {
        let key = seal::key(&self.seal_key).ok_or_else(|| io::Error::other("bad seal key"))?;
        let sealed = seal::seal(&key, &seal::fit(live))?;
        let state = || json!({ "link": device, "at": now / 1000, "sealed": sealed });
        let heading = |news: &News| {
            let word = words(&news.note);
            let mut alert = json!({
                "title": { "loc-key": format!("push.{word}.title") },
                "body": { "loc-key": format!("push.{word}.body") },
            });
            ring(&mut alert, self.sound(news));
            alert
        };
        // De quoi écrire la nouvelle sur l'iPhone, avec l'état chiffré.
        let told = |aps: Value, note: &Note| {
            let mut body =
                json!({ "aps": aps, "link": device, "note": words(note), "sealed": sealed });
            if let Note::Done(name) | Note::Limited(name) = note {
                body["about"] = json!(seal::seal(&key, name.as_bytes()).unwrap_or_default());
            }
            body
        };
        let activity = |token: String, urgent: bool, aps: Value| {
            let priority = if urgent { 10 } else { 5 };
            let body = json!({ "aps": aps });
            self.message(token, Kind::Activity, priority, now + STALE_MS, body)
        };
        let shown = || self.activity.as_ref().map(|shown| shown.token.clone());
        let message = match step {
            Step::Start(note) => self.start_token.clone().map(|token| {
                let aps = json!({
                    "timestamp": stamp,
                    "event": "start",
                    "attributes-type": "AgentsAttributes",
                    "attributes": { "link": device },
                    "input-push-token": 1,
                    "content-state": state(),
                    "stale-date": (now + STALE_MS) / 1000,
                    "alert": heading(note),
                });
                activity(token, true, aps)
            }),
            Step::Update { urgent, note } => shown().map(|token| {
                let mut aps = json!({
                    "timestamp": stamp,
                    "event": "update",
                    "content-state": state(),
                    "stale-date": (now + STALE_MS) / 1000,
                });
                if let Some(note) = note {
                    aps["alert"] = heading(note);
                }
                activity(token, *urgent, aps)
            }),
            Step::End { dismiss_at_ms } => shown().map(|token| {
                let aps = json!({
                    "timestamp": stamp,
                    "event": "end",
                    "content-state": state(),
                    "dismissal-date": dismiss_at_ms.min(&(now + DISMISS_MS)) / 1000,
                });
                activity(token, true, aps)
            }),
            Step::Alert(news) => self.alert_token.clone().map(|token| {
                let note = &news.note;
                let word = words(note);
                let mut aps = json!({
                    "alert": {
                        "title-loc-key": format!("push.{word}.title"),
                        "loc-key": format!("push.{word}.body"),
                    },
                    "mutable-content": 1,
                    "thread-id": device,
                });
                ring(&mut aps, self.sound(news));
                if *note == Note::Asks {
                    aps["interruption-level"] = json!("time-sensitive");
                }
                let body = told(aps, note);
                let mut message = self.message(token, Kind::Alert, 10, now + ALERT_KEPT_MS, body);
                message.collapse = (*note == Note::Asks).then(|| format!("ask-{device}"));
                message
            }),
            Step::Wake(news) => self.alert_token.clone().map(|token| {
                let mut body = told(json!({ "content-available": 1 }), &news.note);
                if news.silent {
                    body["silent"] = json!(true);
                }
                self.message(token, Kind::Background, 5, now + ALERT_KEPT_MS, body)
            }),
            Step::Withdraw(requests) => self.alert_token.clone().map(|token| {
                let aps = json!({ "content-available": 1 });
                let body = json!({ "aps": aps, "link": device, "settled": requests });
                self.message(token, Kind::Background, 5, now + ALERT_KEPT_MS, body)
            }),
        };
        Ok(message)
    }
}

/// Lance la surveillance.
pub fn start(app: &Arc<App>) {
    tokio::spawn(Push::watch(Arc::downgrade(app)));
}

#[cfg(test)]
mod tests {
    use super::apns::fake::{Apple, key, start};
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use merja_protocol::live::{LiveAsk, LiveAskContent, LiveLine, LiveMood};
    use merja_protocol::push::PushWhen;
    use merja_protocol::sessions::SessionKind;

    fn device() -> PushDevice {
        PushDevice {
            environment: PushEnvironment::Sandbox,
            bundle: "app.test".into(),
            seal_key: STANDARD.encode([7; 32]),
            alert_token: Some("aa".into()),
            start_token: Some("bb".into()),
            preferences: PushPreferences::default(),
            sounds: None,
            relay: None,
        }
    }

    fn asking() -> Reading {
        let line = LiveLine {
            session: "s".into(),
            name: "Payer la facture secrète".into(),
            folder: None,
            kind: SessionKind::Claude,
            assistant: None,
            mood: LiveMood::Asking,
            since_ms: 0,
            step: None,
            tasks: None,
            agents: 0,
            worked_ms: None,
        };
        let ask = LiveAsk {
            session: "s".into(),
            request: "r".into(),
            at_ms: 0,
            content: LiveAskContent::Folder { path: "/secret".into(), choices: Vec::new() },
            others: 0,
        };
        let live = Live {
            at_ms: 0,
            server: "vps".into(),
            working: 0,
            waiting: 1,
            lines: vec![line],
            more: 0,
            ask: Some(ask.clone()),
        };
        Reading { live, asks: vec![ask], led: std::collections::HashSet::new() }
    }

    async fn push(apple: &Arc<Apple>) -> (tempfile::TempDir, Push) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("push.json");
        let push = Push::with(path, Book::default(), Some(start(Arc::clone(apple)).await));
        (dir, push)
    }

    #[tokio::test]
    async fn a_question_reaches_the_phone_and_apple_learns_nothing() {
        let apple = Arc::new(Apple::default());
        let (_dir, push) = push(&apple).await;
        push.register("phone", device()).unwrap();
        push.deliver(&asking(), &HashMap::new(), 10_000).await;
        push.show_activity(
            "phone",
            PushActivity { token: Some("cc".into()), started_at_ms: 0, dismissed: false },
        )
        .unwrap();
        push.deliver(&asking(), &HashMap::new(), 12_000).await;
        let received = apple.received.lock().unwrap().clone();
        let paths: Vec<&str> = received.iter().map(|one| one.path.as_str()).collect();
        assert_eq!(paths, ["/3/device/bb", "/3/device/aa", "/3/device/cc"]);
        // La notification sonne et perce « Ne pas déranger » ; l'activité lancée avec elle se tait.
        let alert = &received[1].body["aps"];
        assert_eq!(alert["interruption-level"], "time-sensitive");
        assert_eq!(alert["sound"], "default");
        assert!(received[0].body["aps"]["alert"].get("sound").is_none());
        let aps = &received[0].body["aps"];
        assert_eq!((&aps["event"], &aps["input-push-token"]), (&json!("start"), &json!(1)));
        assert_eq!(aps["alert"]["title"]["loc-key"], "push.ask.title");
        assert_eq!(received[2].body["aps"]["event"], "update");
        for one in &received {
            let text = one.body.to_string();
            assert!(!text.contains("secr") && !text.contains("vps"), "{text}");
            assert!(text.len() < 4096);
        }
        assert!(push.status("phone").last.unwrap().accepted);
    }

    #[test]
    fn each_notification_rings_as_chosen() {
        let saved = |sounds| {
            let device = device();
            Saved {
                environment: device.environment,
                bundle: device.bundle,
                seal_key: device.seal_key,
                alert_token: device.alert_token,
                start_token: device.start_token,
                preferences: device.preferences,
                sounds,
                relay: None,
                activity: Some(Shown { token: "cc".into(), started_at_ms: 0 }),
                dismissed: false,
            }
        };
        let heard = |saved: &Saved, note: Note, silent: bool| -> Vec<Value> {
            let news = News { note, silent };
            let steps = [
                Step::Alert(news.clone()),
                Step::Start(news.clone()),
                Step::Update { urgent: true, note: Some(news) },
            ];
            let sound = |step: &Step| {
                let body =
                    saved.compose("phone", step, &asking().live, 0, 1).unwrap().unwrap().body;
                let aps = &body["aps"];
                aps.get("sound").or_else(|| aps["alert"].get("sound")).cloned().unwrap_or_default()
            };
            steps.iter().map(sound).collect()
        };
        let all = |sound: Value| vec![sound; 3];
        // Un iPhone qui n'a rien choisi garde le son d'iOS.
        let before = saved(None);
        assert_eq!(heard(&before, Note::Asks, false), all(json!("default")));
        assert_eq!(heard(&before, Note::Working, false), all(Value::Null));
        let chosen = saved(Some(PushSounds {
            asks: Some("water-asks.wav".into()),
            done: None,
            error: Some("velvet-error.wav".into()),
        }));
        assert_eq!(heard(&chosen, Note::Asks, false), all(json!("water-asks.wav")));
        assert_eq!(
            heard(&chosen, Note::Limited("a".into()), false),
            all(json!("velvet-error.wav"))
        );
        assert_eq!(heard(&chosen, Note::Done("a".into()), false), all(Value::Null));
        assert_eq!(heard(&chosen, Note::Working, false), all(Value::Null));
        // Une session menée par une autre se montre, sans bruit.
        assert_eq!(heard(&chosen, Note::Asks, true), all(Value::Null));
        assert_eq!(heard(&before, Note::Done("a".into()), true), all(Value::Null));
    }

    #[tokio::test]
    async fn a_dead_token_is_forgotten_and_alerts_take_over() {
        let apple = Arc::new(Apple::default());
        *apple.answers.lock().unwrap() = vec![(410, "ExpiredToken")];
        let (_dir, push) = push(&apple).await;
        push.register("phone", PushDevice { start_token: None, ..device() }).unwrap();
        push.show_activity(
            "phone",
            PushActivity { token: Some("cc".into()), started_at_ms: 0, dismissed: false },
        )
        .unwrap();
        push.deliver(&asking(), &HashMap::new(), 1_000).await;
        let status = push.status("phone");
        assert!(status.registered && !status.activity);
        assert_eq!(status.last.unwrap().reason.as_deref(), Some("ExpiredToken"));
        push.deliver(&asking(), &HashMap::new(), 5_000).await;
        let received = apple.received.lock().unwrap().clone();
        assert_eq!(received[1].path, "/3/device/aa");
        assert_eq!(received[1].body["aps"]["interruption-level"], "time-sensitive");
        assert_eq!(received[1].headers["apns-push-type"], "alert");
    }

    #[tokio::test]
    async fn an_activity_swept_away_stays_away_until_the_app_shows_one() {
        let apple = Arc::new(Apple::default());
        *apple.answers.lock().unwrap() = vec![(410, "ExpiredToken")];
        let (_dir, push) = push(&apple).await;
        push.register("phone", device()).unwrap();
        let shown = |token: Option<&str>, dismissed| PushActivity {
            token: token.map(str::to_owned),
            started_at_ms: 0,
            dismissed,
        };
        let starts = || lock(&push.book).devices["phone"].reach(None, false).start;
        push.show_activity("phone", shown(Some("cc"), false)).unwrap();
        assert!(starts());
        // App fermée : seul le refus d'Apple le dit.
        push.deliver(&asking(), &HashMap::new(), 1_000).await;
        assert!(!starts());
        // Un réveil de l'app la réinscrit sans rien montrer.
        push.register("phone", device()).unwrap();
        assert!(!starts());
        push.show_activity("phone", shown(Some("dd"), false)).unwrap();
        assert!(starts());
        push.show_activity("phone", shown(None, true)).unwrap();
        assert!(!starts());
        // Finie d'elle-même, la suivante a le droit de venir, même si iOS n'a dit que sa disparition.
        push.show_activity("phone", shown(None, false)).unwrap();
        assert!(starts());
        push.show_activity("phone", shown(None, true)).unwrap();
        assert!(starts());
    }

    #[tokio::test]
    async fn an_open_app_is_woken_and_nothing_is_shown_for_it() {
        let apple = Arc::new(Apple::default());
        let (_dir, push) = push(&apple).await;
        let preferences = PushPreferences { when: PushWhen::Running, ..PushPreferences::default() };
        push.register("phone", PushDevice { preferences, ..device() }).unwrap();
        push.deliver(&asking(), &HashMap::new(), 10_000).await;
        let received = apple.received.lock().unwrap().clone();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].path, "/3/device/aa");
        assert_eq!(received[0].headers["apns-push-type"], "background");
        assert_eq!(received[0].body["aps"], json!({ "content-available": 1 }));
        assert_eq!(received[0].body["note"], "ask");
        assert!(received[0].body["sealed"].is_string());
    }

    fn relayed() -> PushDevice {
        let relay = PushRelay { host: "relay.test".into(), permit: "permit.ab.cd_ef-1".into() };
        PushDevice { relay: Some(relay), ..device() }
    }

    #[tokio::test]
    async fn without_a_key_the_relay_carries_the_same_message() {
        let apple = Arc::new(Apple::default());
        let (_dir, push) = push(&apple).await;
        push.remove_key().await.unwrap();
        push.register("phone", relayed()).unwrap();
        push.register("other", device()).unwrap();
        assert!(push.ready().await);
        push.deliver(&asking(), &HashMap::new(), 10_000).await;
        let received = apple.received.lock().unwrap().clone();
        // L'appareil que rien ne permet de joindre n'est pas tenté.
        let paths: Vec<&str> = received.iter().map(|one| one.path.as_str()).collect();
        assert_eq!(paths, ["/sandbox/3/device/bb", "/sandbox/3/device/aa"]);
        assert!(push.status("other").last.is_none());
        for one in &received {
            assert_eq!(one.host, "relay.test");
            assert_eq!(one.headers["authorization"], "bearer permit.ab.cd_ef-1");
            assert!(!one.body.to_string().contains("secr"));
        }
        let status = push.status("phone");
        assert!(status.relay && status.last.unwrap().accepted);
        assert!(!push.status("other").relay);
    }

    #[tokio::test]
    async fn a_server_with_its_own_key_never_uses_the_relay() {
        let apple = Arc::new(Apple::default());
        let (_dir, push) = push(&apple).await;
        push.set_key(key()).await.unwrap();
        push.register("phone", relayed()).unwrap();
        push.deliver(&asking(), &HashMap::new(), 10_000).await;
        let received = apple.received.lock().unwrap().clone();
        assert_eq!(received[0].host, "api.sandbox.push.apple.com");
        assert!(!received[0].headers["authorization"].to_str().unwrap().contains("permit"));
        assert!(!push.status("phone").relay);
    }

    #[tokio::test]
    async fn a_refused_permit_is_told_to_the_app() {
        let apple = Arc::new(Apple::default());
        *apple.answers.lock().unwrap() = vec![(403, "BadPermit")];
        let (_dir, push) = push(&apple).await;
        push.remove_key().await.unwrap();
        push.register("phone", relayed()).unwrap();
        let outcome = push.test("phone").await.unwrap();
        assert_eq!((outcome.accepted, outcome.reason.as_deref()), (false, Some("BadPermit")));
        // Les jetons restent : l'app rapporte un permis neuf.
        assert!(lock(&push.book).devices["phone"].alert_token.is_some());
        push.register("phone", relayed()).unwrap();
        assert!(push.status("phone").last.is_some());
        let relay = PushRelay { host: "relay.test".into(), permit: "permit.new".into() };
        push.register("phone", PushDevice { relay: Some(relay), ..device() }).unwrap();
        assert!(push.status("phone").last.is_none());
    }

    #[tokio::test]
    async fn only_a_plain_host_and_permit_make_a_relay() {
        let (_dir, push) = push(&Arc::default()).await;
        let with = |host: &str, permit: &str| {
            let relay = PushRelay { host: host.into(), permit: permit.into() };
            push.register("phone", PushDevice { relay: Some(relay), ..device() }).is_ok()
        };
        assert!(with("push.example.com", "permit.a.b"));
        for host in ["", "localhost", "a.b/c", "a.b:80", "user@a.bc", "a b.cd"] {
            assert!(!with(host, "permit.a.b"), "{host}");
        }
        for permit in ["", "a b", "a\r\nx: y"] {
            assert!(!with("push.example.com", permit), "{permit}");
        }
    }

    /// Le relais n'accepte que ces formes : les siennes sont relues dans ce fichier par `apps/relay/test`.
    /// Après un changement voulu : `MERJA_WRITE=1`, puis publier le relais avant l'agent.
    #[test]
    fn the_relay_knows_every_message() {
        let mut saved: Saved = serde_json::from_value(json!({
            "environment": "production", "bundle": "app.test", "seal_key": STANDARD.encode([7; 32]),
            "alert_token": "aa", "start_token": "bb", "preferences": {},
            "activity": { "token": "cc", "started_at_ms": 0 },
        }))
        .unwrap();
        let news = |note: Note, silent| News { note, silent };
        let steps = [
            Step::Alert(news(Note::Asks, false)),
            Step::Alert(news(Note::Done("atelier".into()), false)),
            Step::Alert(news(Note::Limited("compte".into()), true)),
            Step::Start(news(Note::Working, true)),
            Step::Start(news(Note::Asks, false)),
            Step::Update { urgent: false, note: None },
            Step::Update { urgent: true, note: Some(news(Note::Done("a".into()), false)) },
            Step::End { dismiss_at_ms: 9_000 },
            Step::Wake(news(Note::Done("atelier".into()), true)),
            Step::Withdraw(vec!["toolu_01A".into(), "codex:12/3".into()]),
        ];
        let live = asking().live;
        let mut all = Vec::new();
        for step in &steps {
            all.push(saved.compose("phone", step, &live, 0, 1).unwrap().unwrap());
            saved.sounds = Some(PushSounds {
                asks: Some("water-asks.wav".into()),
                done: Some("wood-done.wav".into()),
                error: None,
            });
        }
        all.push(saved.trial("phone", "aa".into()));
        let shown: Vec<Value> = all
            .into_iter()
            .map(|Message { kind, mut body, .. }| {
                // Un contenu chiffré change à chaque fois.
                let hide = |value: Option<&mut Value>| {
                    if let Some(value) = value {
                        *value = json!("c2NlbGzDqQ==");
                    }
                };
                hide(body.get_mut("sealed"));
                hide(body.get_mut("about"));
                hide(body.pointer_mut("/aps/content-state/sealed"));
                json!({ "type": kind.name(), "body": body })
            })
            .collect();
        let path =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/relay/test/fixtures/messages.json");
        let text = serde_json::to_string_pretty(&shown).unwrap() + "\n";
        if std::env::var_os("MERJA_WRITE").is_some() {
            std::fs::write(path, &text).unwrap();
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    }

    #[tokio::test]
    async fn registrations_are_checked_kept_and_removed() {
        let apple = Arc::new(Apple::default());
        let (dir, push) = push(&apple).await;
        let refused = |device: PushDevice| push.register("phone", device).is_err();
        assert!(refused(PushDevice { seal_key: "court".into(), ..device() }));
        assert!(refused(PushDevice { alert_token: Some("../x".into()), ..device() }));
        assert!(refused(PushDevice { bundle: "a b".into(), ..device() }));
        let sounds = PushSounds { done: Some("../x.wav".into()), ..PushSounds::default() };
        assert!(refused(PushDevice { sounds: Some(sounds), ..device() }));
        let activity =
            || PushActivity { token: Some("cc".into()), started_at_ms: 0, dismissed: false };
        assert!(push.show_activity("phone", activity()).is_err());

        push.set_key(key()).await.unwrap();
        assert!(push.set_key(PushKey { pem: "x".into(), ..key() }).await.is_err());
        push.register("phone", device()).unwrap();
        push.show_activity("phone", activity()).unwrap();
        // Un jeton d'alerte renouvelé garde l'activité ; une app réinstallée, non.
        push.register("phone", PushDevice { alert_token: Some("dd".into()), ..device() }).unwrap();
        assert!(push.status("phone").activity);

        let paths = dir.path().join("push.json");
        let book: Book = read_json(&paths).unwrap().unwrap();
        let again = Push::with(paths.clone(), book, None);
        assert!(again.status("phone").activity && again.status("phone").key.is_some());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&paths).unwrap().permissions().mode() & 0o777, 0o600);

        push.register("phone", PushDevice { seal_key: STANDARD.encode([8; 32]), ..device() })
            .unwrap();
        assert!(!push.status("phone").activity);
        push.forget("phone").unwrap();
        assert!(!push.status("phone").registered);
        push.remove_key().await.unwrap();
        assert_eq!(push.status("phone").key, None);
    }
}
