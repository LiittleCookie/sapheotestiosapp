//! Ce que chaque conversation a déjà vu : des empreintes et des chemins, jamais une image.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::util::{create_private_dir, read_json, write_json};

const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);
/// Par conversation, au-delà les plus anciennes sont oubliées.
const MOST: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Same,
    Smaller,
    Whole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub path: PathBuf,
    /// Le même fichier repris depuis n'est pas une relecture.
    pub changed_at_ms: Option<i64>,
    pub print: String,
    pub at_ms: i64,
    pub choice: Choice,
}

type Book = BTreeMap<String, Vec<Seen>>;

fn folder(paths: &Paths) -> PathBuf {
    paths.state().join("captures")
}

fn file(paths: &Paths, session: &str) -> PathBuf {
    folder(paths).join(format!("{session}.json"))
}

/// Décide, puis s'en souvient. Rend aussi la capture à laquelle celle-ci est identique. `None` si rien
/// ne peut être noté : mieux vaut l'original qu'une promesse de pleine taille qui ne viendrait pas.
pub fn record(
    paths: &Paths,
    session: &str,
    reader: &str,
    this: Seen,
    smaller: bool,
) -> Option<(Choice, Option<Seen>)> {
    if session.is_empty() || session.contains(['/', '.']) {
        return None;
    }
    create_private_dir(&folder(paths)).ok()?;
    // Des lectures en parallèle appellent chacune leur processus.
    let lock = std::fs::File::create(folder(paths).join(".lock")).ok()?;
    flock(&lock, FlockOperation::LockExclusive).ok()?;
    let file = file(paths, session);
    let mut book: Book = read_json(&file).ok()?.unwrap_or_default();
    let list = book.entry(reader.to_owned()).or_default();
    let decided = decide(list, &this, smaller);
    list.retain(|seen| seen.path != this.path);
    list.push(Seen { choice: decided.0, ..this });
    let old = list.len().saturating_sub(MOST);
    list.drain(..old);
    write_json(&file, &book).ok()?;
    Some(decided)
}

fn decide(list: &[Seen], this: &Seen, smaller: bool) -> (Choice, Option<Seen>) {
    let first = if smaller { Choice::Smaller } else { Choice::Whole };
    let again = list.iter().find(|seen| {
        seen.path == this.path
            && seen.print == this.print
            && seen.changed_at_ms == this.changed_at_ms
    });
    match again.map(|seen| seen.choice) {
        // Elle ne l'a plus sous les yeux : l'image d'abord, comme à une première lecture.
        Some(Choice::Same) => return (first, None),
        Some(_) => return (Choice::Whole, None),
        None => {}
    }
    let twin = list.iter().find(|seen| seen.print == this.print && seen.choice != Choice::Same);
    twin.map_or((first, None), |twin| (Choice::Same, Some(twin.clone())))
}

pub fn forget(paths: &Paths, session: &str) {
    let _ = std::fs::remove_file(file(paths, session));
}

pub fn sweep(paths: &Paths) {
    let limit = SystemTime::now() - KEPT;
    let old = |path: &Path| {
        let changed = std::fs::metadata(path).and_then(|data| data.modified());
        changed.is_ok_and(|at| at < limit)
    };
    for entry in std::fs::read_dir(folder(paths)).into_iter().flatten().flatten() {
        if old(&entry.path()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
