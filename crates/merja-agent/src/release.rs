//! Version publiée de l'agent : lue à son adresse, vérifiée, puis essayée comme une mise à jour envoyée.
//!
//! La signature couvre le binaire et son commentaire, qui porte la version et l'architecture : rien d'autre
//! n'est cru dans `agent.json`. Une version ancienne resservie sous un numéro récent est donc refusée.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use merja_protocol::system::AgentRelease;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::paths::Paths;
use crate::tools::is_newer;
use crate::util::{create_private_dir, now_ms};
use crate::{needs, run};

const NOTICE_LIMIT: usize = 64 << 10;
const BINARY_LIMIT: usize = 64 << 20;
const NOTICE_TIME: u64 = 12;
const BINARY_TIME: u64 = 240;
/// Une version publiée ne change pas d'une minute à l'autre ; un échec, si.
const KEPT: Duration = Duration::from_secs(600);

/// Contenu de `agent.json`.
#[derive(Debug, Clone, Deserialize)]
struct Notice {
    version: String,
    builds: HashMap<String, Build>,
}

#[derive(Debug, Clone, Deserialize)]
struct Build {
    url: String,
    /// Fichier `.sig` de `tauri signer sign` : du minisign emballé en base64.
    signature: String,
}

/// Où lire la version publiée, et la clé qui la vérifie : inscrites à la compilation, jamais réglables.
#[derive(Debug)]
struct Source {
    url: String,
    key: PublicKey,
}

#[derive(Debug, Default)]
pub struct Releases {
    source: Option<Source>,
    known: Mutex<Option<(Instant, Notice)>>,
}

fn unwrap_minisign(text: &str) -> Option<String> {
    String::from_utf8(BASE64.decode(text.trim()).ok()?).ok()
}

/// Valeur inscrite à la compilation. Un essai la remplace, jamais une version livrée.
fn inscribed(name: &str, built: Option<&'static str>) -> Option<String> {
    let given = std::env::var(name).ok().filter(|_| cfg!(debug_assertions));
    given.or_else(|| built.map(str::to_owned)).filter(|value| !value.trim().is_empty())
}

impl Releases {
    #[must_use]
    pub fn new() -> Self {
        let source = || {
            let url = inscribed("MERJA_AGENT_URL", option_env!("MERJA_AGENT_URL"))?;
            let key = inscribed("MERJA_UPDATE_PUBKEY", option_env!("MERJA_UPDATE_PUBKEY"))?;
            Some(Source { url, key: PublicKey::decode(&unwrap_minisign(&key)?).ok()? })
        };
        Self { source: source(), known: Mutex::default() }
    }

    /// Compilé chez soi, l'agent ne sait pas d'où viendrait sa mise à jour : elle arrive alors du Mac.
    #[must_use]
    pub fn known_source(&self) -> bool {
        self.source.is_some()
    }

    /// Dernière version publiée. Injoignable ou illisible, elle reste inconnue.
    pub async fn look(&self, paths: &Paths, current: &str) -> AgentRelease {
        match self.notice(paths, KEPT).await {
            Ok(notice) => AgentRelease {
                update_available: Some(is_newer(&notice.version, current)),
                version: Some(notice.version),
                checked_at_ms: Some(now_ms()),
            },
            Err(error) => {
                tracing::warn!(reason = error.message, "published agent not read");
                AgentRelease { version: None, update_available: None, checked_at_ms: None }
            }
        }
    }

    /// Télécharge et vérifie le binaire publié pour cette machine, s'il est plus récent que `current`.
    pub async fn fetch(&self, paths: &Paths, current: &str) -> ApiResult<Vec<u8>> {
        let source = self.source.as_ref().ok_or_else(no_source)?;
        let notice = self.notice(paths, Duration::ZERO).await?;
        let up_to_date =
            || ApiError::conflict("already_installed", "this version is already running");
        if !is_newer(&notice.version, current) {
            return Err(up_to_date());
        }
        let arch = std::env::consts::ARCH;
        let build = notice.builds.get(arch).ok_or_else(|| {
            ApiError::conflict("release_missing", format!("nothing is published for {arch}"))
        })?;
        let binary = download(paths, &build.url, BINARY_LIMIT, BINARY_TIME).await?;
        verify(&source.key, &binary, &build.signature, &notice.version, arch).map_err(
            |reason| {
                tracing::error!(reason, "published agent refused");
                ApiError::invalid("signature_refused", reason)
            },
        )?;
        Ok(binary)
    }

    async fn notice(&self, paths: &Paths, kept: Duration) -> ApiResult<Notice> {
        let source = self.source.as_ref().ok_or_else(no_source)?;
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, notice)) = known.filter(|(at, _)| at.elapsed() < kept) {
            return Ok(notice);
        }
        let text = download(paths, &source.url, NOTICE_LIMIT, NOTICE_TIME).await?;
        let notice: Notice = serde_json::from_slice(&text)
            .map_err(|error| unreachable_release(&format!("unreadable notice: {error}")))?;
        *self.known.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((Instant::now(), notice.clone()));
        Ok(notice)
    }
}

fn no_source() -> ApiError {
    ApiError::conflict("release_unknown", "this agent was built without a release address")
}

fn unreachable_release(reason: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, "release_unreachable", reason)
}

/// La signature vaut pour ces octets, cette version et cette architecture, ou pour rien.
fn verify(
    key: &PublicKey,
    binary: &[u8],
    signature: &str,
    version: &str,
    arch: &str,
) -> Result<(), &'static str> {
    let signature = unwrap_minisign(signature).ok_or("unreadable signature")?;
    let signature = Signature::decode(&signature).map_err(|_| "unreadable signature")?;
    key.verify(binary, &signature, false).map_err(|_| "the signature does not match")?;
    let said = |name: &str| {
        let mut parts = signature.trusted_comment().split('\t');
        parts.find_map(|part| part.strip_prefix(name)?.strip_prefix(':'))
    };
    if said("version") != Some(version) {
        return Err("signed for another version");
    }
    if said("file") != Some(&*format!("merja-agent-{arch}")) {
        return Err("signed for another architecture");
    }
    Ok(())
}

/// Télécharge par `https` seulement, redirections comprises.
async fn download(paths: &Paths, url: &str, limit: usize, seconds: u64) -> ApiResult<Vec<u8>> {
    if !needs::installed("curl") {
        return Err(ApiError::conflict("curl_missing", "curl is not installed on this server"));
    }
    let failed =
        |error: std::io::Error| ApiError::internal("the download could not be kept", error);
    let folder = paths.state().join("download");
    create_private_dir(&folder).map_err(failed)?;
    let place = tempfile_in(&folder);
    let mut command = run::command("curl");
    command
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "5"])
        .args(["--connect-timeout", "8", "--max-time", &seconds.to_string()])
        .args(["--max-filesize", &limit.to_string(), "--output"])
        .arg(&place)
        .args(["--", url]);
    let output = run::capture(&mut command, Duration::from_secs(seconds + 5)).await;
    let content = std::fs::read(&place);
    let _ = std::fs::remove_file(&place);
    match output {
        Ok(output) if output.success => {
            let content = content.map_err(failed)?;
            // Un vieux curl ne connaît la taille qu'après coup.
            if content.len() > limit {
                return Err(unreachable_release("the answer is too large"));
            }
            Ok(content)
        }
        Ok(output) => Err(unreachable_release(&format!(
            "curl stopped with {}",
            output.code.map_or_else(|| "a signal".to_owned(), |code| code.to_string())
        ))),
        Err(error) => Err(unreachable_release(&error.to_string())),
    }
}

fn tempfile_in(folder: &std::path::Path) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    folder.join(format!("{}-{number}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use minisign::{KeyAlgorithm, KeyPair};

    use super::*;

    fn signed(keys: &KeyPair, content: &[u8], comment: &str) -> String {
        let made = minisign::sign(Some(&keys.pk), &keys.sk, content, Some(comment), None).unwrap();
        BASE64.encode(made.to_string())
    }

    fn public(keys: &KeyPair) -> PublicKey {
        PublicKey::decode(&keys.pk.to_box().unwrap().to_string()).unwrap()
    }

    #[test]
    fn a_signature_covers_the_bytes_the_version_and_the_architecture() {
        let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let key = public(&keys);
        let comment = "timestamp:1798403314\tfile:merja-agent-x86_64\tversion:0.7.0";
        let signature = signed(&keys, b"agent", comment);
        assert_eq!(verify(&key, b"agent", &signature, "0.7.0", "x86_64"), Ok(()));

        let wrong_bytes = verify(&key, b"agenT", &signature, "0.7.0", "x86_64");
        assert_eq!(wrong_bytes, Err("the signature does not match"));
        let renumbered = verify(&key, b"agent", &signature, "0.8.0", "x86_64");
        assert_eq!(renumbered, Err("signed for another version"));
        let other_machine = verify(&key, b"agent", &signature, "0.7.0", "aarch64");
        assert_eq!(other_machine, Err("signed for another architecture"));
        let stranger =
            public(&KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap());
        assert!(verify(&stranger, b"agent", &signature, "0.7.0", "x86_64").is_err());
        assert_eq!(
            verify(&key, b"agent", "pas du base64 !", "0.7.0", "x86_64"),
            Err("unreadable signature")
        );
        // Le commentaire est signé lui aussi : le réécrire ne suffit pas.
        let text = unwrap_minisign(&signature).unwrap().replace("0.7.0", "0.8.0");
        assert!(verify(&key, b"agent", &BASE64.encode(text), "0.8.0", "x86_64").is_err());
    }
}
