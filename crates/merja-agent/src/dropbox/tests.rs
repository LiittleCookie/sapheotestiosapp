use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

struct Stage {
    dir: tempfile::TempDir,
    folder: PathBuf,
}

fn stage() -> Stage {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("depots/session");
    create_private_dir(&folder).unwrap();
    Stage { dir, folder }
}

impl Stage {
    fn outside(&self) -> PathBuf {
        let path = self.dir.path().join("ailleurs");
        std::fs::write(&path, b"secret").unwrap();
        path
    }
}

#[test]
fn only_plain_bounded_files_are_read() {
    let stage = stage();
    let folder = &stage.folder;
    std::fs::write(folder.join("0a.req"), b"bon").unwrap();
    symlink(stage.outside(), folder.join("0b.req")).unwrap();
    std::fs::write(folder.join("0c.req"), vec![b'x'; 64 * 1024 + 1]).unwrap();
    create_private_dir(&folder.join("0d.req")).unwrap();
    let fifo = folder.join("0e.req");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    std::fs::write(folder.join("notes.txt"), b"autre").unwrap();
    let mut taken = take(folder);
    taken.sort();
    let read: Vec<(&str, Option<&[u8]>)> =
        taken.iter().map(|(name, content)| (name.as_str(), content.as_deref())).collect();
    assert_eq!(read, [("0a", Some(&b"bon"[..])), ("0b", None), ("0c", None), ("0e", None)]);
    // Retirées, elles ne sont pas refaites ; ce que le lien visait reste.
    assert!(take(folder).is_empty());
    assert_eq!(std::fs::read(stage.outside()).unwrap(), b"secret");
}

#[test]
fn a_folder_that_is_a_link_or_open_to_others_is_refused() {
    let stage = stage();
    std::fs::write(stage.folder.join("0a.req"), b"bon").unwrap();
    let link = stage.dir.path().join("depots/lien");
    symlink(&stage.folder, &link).unwrap();
    assert!(take(&link).is_empty());
    assert!(put(&link, "x.rep", b"y").is_err());
    // Le parent remplacé par un lien ne mène nulle part non plus.
    let parent = stage.dir.path().join("faux");
    symlink(stage.dir.path().join("depots"), &parent).unwrap();
    assert!(take(&parent.join("session")).is_empty());
    std::fs::set_permissions(&stage.folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(take(&stage.folder).is_empty());
    assert!(stage.folder.join("0a.req").exists());
}

#[test]
fn an_answer_replaces_a_link_without_following_it() {
    let stage = stage();
    let outside = stage.outside();
    symlink(&outside, stage.folder.join("0a.rep")).unwrap();
    put(&stage.folder, "0a.rep", b"oui").unwrap();
    assert_eq!(std::fs::read(stage.folder.join("0a.rep")).unwrap(), b"oui");
    assert_eq!(std::fs::read(outside).unwrap(), b"secret");
}

#[test]
fn a_folder_name_cannot_leave_its_root() {
    assert!(folder(&"a".repeat(32)).is_some());
    for name in ["", "..", "../../etc", &"a".repeat(31), &"g".repeat(32)] {
        assert!(folder(name).is_none(), "{name}");
    }
}
