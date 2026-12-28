//! Texte des PDF joints, écrit à côté de l'original : l'outil le lit sans dépenser ses jetons à
//! regarder les pages. La lecture se fait dans un sous-processus du même programme, borné en mémoire
//! et en temps : un PDF piégé ou énorme ne touche ni l'agent ni l'envoi.

mod layout;
mod scripts;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use merja_protocol::chat::FileText;
use pdf_inspector::types::ItemType;
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use tokio::sync::{Semaphore, watch};

use self::scripts::Piece;

/// Sous-commande cachée du programme de l'agent.
pub const COMMAND: &str = "pdf-text";
const MEMORY: u64 = 1 << 30;
const TIME: Duration = Duration::from_secs(30);
/// Attente avant de répondre à l'envoi du fichier.
pub const ON_UPLOAD: Duration = Duration::from_secs(2);
/// Attente au départ du message.
pub const ON_SEND: Duration = Duration::from_secs(10);
/// Code de sortie d'un PDF lu sans y trouver de texte.
const NO_TEXT: u8 = 2;
/// Retient qu'il n'y a rien à attendre. Caché : aucun nom envoyé ne commence par un point.
const MISSING: &str = ".no-text";
const WRITING: &str = ".text.part";

static SLOTS: Semaphore = Semaphore::const_new(2);
/// Extractions en cours, par original. Le canal se ferme quand l'une finit.
static RUNNING: Mutex<BTreeMap<PathBuf, watch::Receiver<()>>> = Mutex::new(BTreeMap::new());

/// Le texte d'un original, écrit à côté de lui.
#[must_use]
pub fn beside(original: &Path) -> PathBuf {
    let mut name = original.as_os_str().to_owned();
    name.push(".md");
    name.into()
}

/// Reconnu à son contenu, quel que soit son nom.
#[must_use]
pub fn is_pdf(path: &Path) -> bool {
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(1029).read_to_end(&mut head));
    read.is_ok() && head.windows(5).any(|bytes| bytes == b"%PDF-")
}

/// `None` : pas un PDF, ou pas encore su.
#[must_use]
pub fn state(original: &Path) -> Option<FileText> {
    if beside(original).is_file() {
        Some(FileText::Extracted)
    } else {
        original.with_file_name(MISSING).is_file().then_some(FileText::Missing)
    }
}

/// Lance l'extraction, qui continue même si plus personne ne l'attend.
pub fn start(program: PathBuf, original: PathBuf) {
    let (done, running) = watch::channel(());
    lock().insert(original.clone(), running);
    tokio::spawn(async move {
        // Retirée même si la tâche est abandonnée.
        let _done = (Done(original.clone()), done);
        let Ok(_slot) = SLOTS.acquire().await else { return };
        extract(&program, &original, TIME).await;
    });
}

/// Attend au plus `limit` la fin d'une extraction en cours.
pub async fn wait(original: &Path, limit: Duration) {
    let running = lock().get(original).cloned();
    if let Some(mut running) = running {
        let _ = tokio::time::timeout(limit, running.changed()).await;
    }
}

fn lock() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, watch::Receiver<()>>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Done(PathBuf);

impl Drop for Done {
    fn drop(&mut self) {
        lock().remove(&self.0);
    }
}

async fn extract(program: &Path, original: &Path, limit: Duration) {
    let written = original.with_file_name(WRITING);
    let mut command = crate::run::command(program);
    command.arg(COMMAND).arg(original).arg(&written);
    // Un seul fil : chaque fil de plus réserve de la mémoire, comptée dans la borne.
    command.env_clear().env("RAYON_NUM_THREADS", "1").current_dir("/");
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        tracing::warn!("the PDF reader could not be started");
        return;
    };
    // Tué en quittant cette fonction s'il n'a pas fini.
    let ended = tokio::time::timeout(limit, child.wait()).await;
    let code = ended.as_ref().ok().and_then(|status| status.as_ref().ok()?.code());
    if code == Some(0) && std::fs::rename(&written, beside(original)).is_ok() {
        return;
    }
    if ended.is_err() {
        let _ = child.kill().await;
    }
    let _ = std::fs::remove_file(&written);
    if code != Some(i32::from(NO_TEXT)) {
        tracing::warn!(code, timed_out = ended.is_err(), "a PDF could not be read");
    }
    let _ = std::fs::write(original.with_file_name(MISSING), b"");
}

/// Le sous-processus : borne sa mémoire, lit, écrit. Muet, le contenu ne va nulle part ailleurs.
pub fn run(input: &Path, output: &Path) -> ExitCode {
    let held = getrlimit(Resource::As).maximum.map_or(MEMORY, |hard| hard.min(MEMORY));
    let bound = Rlimit { current: Some(held), maximum: Some(held) };
    if setrlimit(Resource::As, bound).is_err() {
        return ExitCode::FAILURE;
    }
    let name = input.file_name().unwrap_or_default().to_string_lossy();
    let Ok(bytes) = std::fs::read(input) else { return ExitCode::FAILURE };
    let Some(text) = convert(&name, &bytes) else { return ExitCode::from(NO_TEXT) };
    let mut options = std::fs::OpenOptions::new();
    let file = options.write(true).create(true).truncate(true).mode(0o600).open(output);
    match file.and_then(|mut file| file.write_all(text.as_bytes())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// `None` : illisible, protégé, ou sans texte.
fn convert(name: &str, bytes: &[u8]) -> Option<String> {
    let read = pdf_inspector::extract_text_with_positions_mem(bytes).ok()?;
    let extracted = pdf_inspector::extract_pages_markdown_mem(bytes, None).ok()?;
    let pages: Vec<layout::Page> = extracted
        .pages
        .into_iter()
        .map(|page| {
            let on_page: Vec<_> = read
                .iter()
                .filter(|item| {
                    item.page == page.page + 1 && matches!(item.item_type, ItemType::Text)
                })
                .collect();
            let pieces = on_page.iter().filter(|item| item.rotation == 0.0).map(|item| Piece {
                text: item.text.clone(),
                x: item.x,
                y: item.y,
                width: item.width,
                size: item.font_size,
            });
            layout::Page {
                read: on_page.iter().map(|item| item.text.as_str()).collect::<Vec<_>>().join(" "),
                pieces: pieces.collect(),
                markdown: page.markdown,
                needs_ocr: page.needs_ocr,
            }
        })
        .collect();
    layout::document(name, &pages)
}

#[cfg(test)]
mod tests;
