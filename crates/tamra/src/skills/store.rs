// SPDX-License-Identifier: GPL-3.0-or-later
//! Exact copies of the skills that may be offered, each in a folder named by its digest.
//!
//! The assistant reads these and never the source, so a turn keeps the text it was given whatever
//! happens to the files.

use std::collections::BTreeSet;
use std::io::{Error, Result, Write};
use std::path::{Path, PathBuf};

use super::package::Files;
use crate::bridge::{create_private_dir, state_dir};

/// How long a copy is kept that nothing refers to, in milliseconds.
const KEPT: u64 = 30 * 24 * 60 * 60 * 1000;
/// What a copy is called while it is written.
const UNFINISHED: &str = "new-";

pub struct Store {
    /// `None` when the system names no folder for the user.
    dir: Option<PathBuf>,
}

impl Store {
    pub fn of_user() -> Self {
        Self::at(state_dir().map(|d| d.join("skills-store")))
    }

    pub fn at(dir: Option<PathBuf>) -> Self {
        Self { dir }
    }

    /// Where the copy with this digest is, if it is there and still whole. Blocks.
    pub fn get(&self, digest: &str) -> Option<PathBuf> {
        let folder = self.dir.as_ref().filter(|_| is_digest(digest))?.join(digest);
        let whole = Files::read(&folder).is_ok_and(|files| files.digest() == digest);
        whole.then_some(folder)
    }

    /// Makes sure that there is a copy, and tells where. `now` is in milliseconds since 1970. Blocks.
    pub fn put(&self, files: &Files, now: u64) -> Result<PathBuf> {
        let dir = self
            .dir
            .as_deref()
            .ok_or_else(|| Error::other("the system names no folder for the user's files"))?;
        create_private_dir(dir)?;
        let digest = files.digest();
        std::fs::write(used(dir, &digest), now.to_string())?;
        if let Some(folder) = self.get(&digest) {
            return Ok(folder);
        }
        let folder = dir.join(&digest);
        // Somebody changed or broke it.
        remove(&folder)?;
        let new = tempfile::Builder::new().prefix(UNFINISHED).tempdir_in(dir)?;
        for (path, content) in files.iter() {
            let path = new.path().join(path);
            create_private_dir(path.parent().unwrap_or(new.path()))?;
            let mut file = std::fs::File::create_new(&path)?;
            file.write_all(content)?;
            protect(&file)?;
        }
        // Moved into place whole. Another Tamra may have been faster, which is as good.
        match std::fs::rename(new.path(), &folder) {
            Ok(()) => drop(new.keep()),
            Err(error) => return self.get(&digest).ok_or(error),
        }
        Ok(folder)
    }

    /// Removes what is not in `keep` and was not used for 30 days. Blocks.
    pub fn clean(&self, keep: &BTreeSet<String>, now: u64) {
        let Some(dir) = &self.dir else { return };
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let old = if is_digest(name) {
                let last = std::fs::read_to_string(used(dir, name)).ok();
                match last.and_then(|t| t.parse::<u64>().ok()) {
                    Some(last) => !keep.contains(name) && now.saturating_sub(last) > KEPT,
                    // Nobody knows how old it is, so it counts from now.
                    None => {
                        let _ = std::fs::write(used(dir, name), now.to_string());
                        false
                    }
                }
            } else {
                let changed = entry.metadata().and_then(|m| m.modified()).ok();
                let age = changed.and_then(|t| t.elapsed().ok()).unwrap_or_default();
                name.starts_with(UNFINISHED) && age.as_millis() > u128::from(KEPT)
            };
            if old && remove(&entry.path()).is_ok() {
                let _ = std::fs::remove_file(used(dir, name));
            }
        }
    }
}

/// Holds when the copy was needed last. Beside the folder, as nothing in there may change.
fn used(dir: &Path, digest: &str) -> PathBuf {
    dir.join(format!("{digest}.used"))
}

fn is_digest(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// For the user only, and not to be written.
fn protect(file: &std::fs::File) -> Result<()> {
    let mut permissions = file.metadata()?.permissions();
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o400);
    #[cfg(not(unix))]
    permissions.set_readonly(true);
    file.set_permissions(permissions)
}

fn remove(folder: &Path) -> Result<()> {
    #[cfg(windows)]
    allow_removal(folder);
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Windows may refuse to remove what must not be written.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false, reason = "that is about Unix")]
fn allow_removal(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            allow_removal(&entry.path());
        } else if let Ok(metadata) = entry.metadata() {
            let mut permissions = metadata.permissions();
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(entry.path(), permissions);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::package::tests::{files, skill};
    use super::super::package::SKILL;
    use super::*;

    #[test]
    fn a_copy_is_exact_read_only_and_repaired() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(Some(dir.path().join("store")));
        let skill = skill("a");
        let package = files(&[(SKILL, skill.as_bytes()), ("references/x.md", b"x")]).unwrap();
        let folder = store.put(&package, 1).unwrap();
        assert_eq!(folder, store.put(&package, 2).unwrap());
        assert_eq!(Some(&folder), store.get(&package.digest()).as_ref());
        let file = folder.join("references/x.md");
        assert!(std::fs::metadata(&file).unwrap().permissions().readonly());

        std::fs::write(folder.join("more.md"), "more").unwrap();
        assert_eq!(store.get(&package.digest()), None);
        store.put(&package, 3).unwrap();
        assert!(!folder.join("more.md").exists() && file.exists());
        assert_eq!(store.get("../store"), None);
        assert!(Store::at(None).put(&package, 1).is_err());
    }

    #[test]
    fn what_nobody_needs_goes_after_30_days() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(Some(dir.path().to_owned()));
        let [kept, old, new] = [(b"1", 0), (b"2", 0), (b"3", KEPT)].map(|(text, time)| {
            let package = files(&[(SKILL, text)]).unwrap();
            store.put(&package, time).unwrap();
            package.digest()
        });
        std::fs::write(dir.path().join("other"), "").unwrap();
        store.clean(&BTreeSet::from([kept.clone()]), KEPT + 1);
        assert!(store.get(&kept).is_some() && store.get(&new).is_some());
        assert!(!dir.path().join(&old).exists() && !used(dir.path(), &old).exists());
        assert!(dir.path().join("other").exists());

        std::fs::remove_file(used(dir.path(), &new)).unwrap();
        store.clean(&BTreeSet::new(), 3 * KEPT);
        assert!(store.get(&new).is_some() && store.get(&kept).is_none());
    }
}
