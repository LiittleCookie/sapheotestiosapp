//! Dépôt de fichiers : le bac à sable de certains outils refuse la socket de l'agent. Chaque session
//! a son dossier sous `/tmp`, au nom aléatoire, et ce qu'on y dépose ne vaut que pour elle.
//!
//! L'outil peut écrire ce qu'il veut dans ce dossier : aucun lien symbolique n'y est suivi, et seuls
//! les fichiers ordinaires et bornés de l'utilisateur sont lus.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};

use crate::paths::Paths;
use crate::shortcmd;
use crate::util::{create_private_dir, random_hex};

/// Variable qui donne son dossier à la session.
pub const VARIABLE: &str = "MERJA_DROP";
pub const MAX_FILE: u64 = 64 * 1024;
/// Demandes traitées à chaque passage.
const MAX_REQUESTS: usize = 20;
/// Au-delà, les dépôts ne sont pas parcourus davantage.
const MAX_ENTRIES: usize = 500;

fn root() -> PathBuf {
    PathBuf::from(format!("/tmp/merja-{}", rustix::process::getuid().as_raw()))
}

/// Dossier d'un nom connu, qui n'existe pas forcément.
#[must_use]
pub fn folder(name: &str) -> Option<PathBuf> {
    let plain = name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
    plain.then(|| root().join(name))
}

/// Crée le dossier au besoin. `None` s'il n'est pas sûr : la session n'a alors que la socket.
#[must_use]
pub fn prepare(name: &str) -> Option<PathBuf> {
    let folder = folder(name)?;
    create_private_dir(&folder).ok()?;
    open(&folder).ok()?;
    Some(folder)
}

pub fn remove(folder: &Path) {
    // Un lien mis à la place du dossier est retiré sans être suivi.
    let _ = std::fs::remove_dir_all(folder);
}

/// Les commandes courtes, liens vers l'agent actif : il reconnaît le nom par lequel il est appelé.
pub fn link(paths: &Paths) -> std::io::Result<()> {
    let folder = paths.tools_bin();
    create_private_dir(&folder)?;
    for name in [shortcmd::WAITER, shortcmd::LAUNCHER] {
        let link = folder.join(name);
        if std::fs::read_link(&link).is_ok_and(|target| target == paths.binary()) {
            continue;
        }
        let temporary = folder.join(format!(".{name}.{}", random_hex(6)?));
        std::os::unix::fs::symlink(paths.binary(), &temporary)?;
        std::fs::rename(temporary, link)?;
    }
    Ok(())
}

const DIRECTORY: OFlags =
    OFlags::DIRECTORY.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC).union(OFlags::RDONLY);

/// Un dossier de l'utilisateur, fermé aux autres, et qui n'est pas un lien.
fn private(fd: OwnedFd) -> std::io::Result<OwnedFd> {
    let data = rustix::fs::fstat(&fd)?;
    let mine = data.st_uid == rustix::process::getuid().as_raw();
    if !mine || data.st_mode & 0o077 != 0 {
        return Err(std::io::Error::other("the folder is not private"));
    }
    Ok(fd)
}

/// Ouvre `folder`, après son parent : aucun des deux n'est suivi s'il est un lien.
pub fn open(folder: &Path) -> std::io::Result<OwnedFd> {
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Err(std::io::Error::other("the folder has no parent"));
    };
    let parent = private(rustix::fs::open(parent, DIRECTORY, Mode::empty())?)?;
    private(rustix::fs::openat(&parent, name, DIRECTORY, Mode::empty())?)
}

/// Contenu d'un fichier ordinaire de l'utilisateur, 64 Ko au plus.
pub fn read_at(folder: &OwnedFd, name: &str) -> Option<Vec<u8>> {
    // `NONBLOCK` : une file nommée ne doit pas retenir l'agent.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = rustix::fs::openat(folder, name, flags, Mode::empty()).ok()?;
    let data = rustix::fs::fstat(&file).ok()?;
    let regular = FileType::from_raw_mode(data.st_mode) == FileType::RegularFile;
    let mine = data.st_uid == rustix::process::getuid().as_raw();
    if !regular || !mine || u64::try_from(data.st_size).ok()? > MAX_FILE {
        return None;
    }
    let mut content = Vec::new();
    std::fs::File::from(file).take(MAX_FILE + 1).read_to_end(&mut content).ok()?;
    (content.len() as u64 <= MAX_FILE).then_some(content)
}

/// Retire les demandes déposées et les rend, avec leur nom. Une demande illisible est rendue vide.
pub fn take(folder: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let Ok(folder) = open(folder) else { return Vec::new() };
    let Ok(entries) = Dir::read_from(&folder) else { return Vec::new() };
    let names = entries.filter_map(Result::ok).take(MAX_ENTRIES);
    let names = names.filter_map(|entry| entry.file_name().to_str().ok().map(str::to_owned));
    let stems = names.filter_map(|name| {
        let stem = name.strip_suffix(".req")?;
        let plain = !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_hexdigit());
        plain.then(|| stem.to_owned())
    });
    let mut taken = Vec::new();
    for stem in stems.take(MAX_REQUESTS) {
        let name = format!("{stem}.req");
        let content = read_at(&folder, &name);
        // Sans pouvoir la retirer, elle serait faite à chaque passage.
        if rustix::fs::unlinkat(&folder, &name, AtFlags::empty()).is_ok() {
            taken.push((stem, content));
        }
    }
    taken
}

/// Dépose un fichier d'un seul coup, sans suivre ce qui porterait déjà son nom.
pub fn put(folder: &Path, name: &str, content: &[u8]) -> std::io::Result<()> {
    let folder = open(folder)?;
    let temporary = format!(".{name}.{}", random_hex(8)?);
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file = rustix::fs::openat(&folder, &temporary, flags, Mode::RUSR | Mode::WUSR)?;
    let written = std::fs::File::from(file)
        .write_all(content)
        .and_then(|()| Ok(rustix::fs::renameat(&folder, &temporary, &folder, name)?));
    if written.is_err() {
        let _ = rustix::fs::unlinkat(&folder, &temporary, AtFlags::empty());
    }
    written
}

#[cfg(test)]
mod tests;
