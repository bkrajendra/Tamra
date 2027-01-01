// SPDX-License-Identifier: GPL-3.0-or-later
//! Private copies of a project's files. Parsing and exports only ever see a copy, so a file that is
//! being saved cannot be read half-written, and nothing can write to the source project.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

const ATTEMPTS: u32 = 10;
const SETTLE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: PathBuf,
    /// Where the copy goes, relative to the snapshot's folder.
    pub relative: PathBuf,
    /// Used in place of what the file holds, for a document with unsaved changes.
    pub content: Option<Arc<str>>,
}

#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{0} is outside the project's folder")]
    Outside(PathBuf),
    #[error("{0} kept changing while it was being copied")]
    Unsettled(PathBuf),
}

/// A copy of the project's files, deleted when dropped.
#[derive(Debug)]
pub struct Snapshot {
    dir: TempDir,
    /// The SHA-256 of each file, by its relative path.
    files: BTreeMap<PathBuf, [u8; 32]>,
}

impl Snapshot {
    /// Copies `files`, starting again if any of them changes meanwhile. Blocks.
    pub fn capture(files: &[SourceFile]) -> Result<Self, SnapshotError> {
        for f in files {
            if !f.relative.components().all(|c| matches!(c, Component::Normal(_))) {
                return Err(SnapshotError::Outside(f.path.clone()));
            }
        }
        let mut changed = PathBuf::new();
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(SETTLE);
            }
            match copy_once(files)? {
                Ok(snapshot) => return Ok(snapshot),
                Err(path) => changed = path,
            }
        }
        Err(SnapshotError::Unsettled(changed))
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// The SHA-256 of each file, by its relative path.
    pub fn files(&self) -> impl Iterator<Item = (&Path, &[u8; 32])> {
        self.files.iter().map(|(path, hash)| (path.as_path(), hash))
    }

    /// SHA-256 over the names and contents of all files.
    pub fn hash_of_all(&self) -> String {
        self.hash_of(|_| true)
    }

    /// SHA-256 over the names and contents of the files with one of `extensions`.
    pub fn hash(&self, extensions: &[&str]) -> String {
        self.hash_of(|path| extensions.iter().any(|e| path.extension().is_some_and(|x| x == *e)))
    }

    fn hash_of(&self, wanted: impl Fn(&Path) -> bool) -> String {
        let mut hash = Sha256::new();
        for (path, content) in &self.files {
            if wanted(path) {
                let name = path.to_string_lossy();
                hash.update((name.len() as u64).to_le_bytes());
                hash.update(name.as_bytes());
                hash.update(content);
            }
        }
        hex(&hash.finalize())
    }
}

type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Result<Stamp, SnapshotError> {
    let meta = std::fs::metadata(path).map_err(|e| io(path, e))?;
    Ok((meta.len(), meta.modified().ok()))
}

fn io(path: &Path, source: std::io::Error) -> SnapshotError {
    SnapshotError::Io {
        path: path.to_owned(),
        source,
    }
}

/// One attempt. The inner error names a file that changed during it.
fn copy_once(files: &[SourceFile]) -> Result<Result<Snapshot, PathBuf>, SnapshotError> {
    let dir = tempfile::Builder::new()
        .prefix("tamra-")
        .tempdir()
        .map_err(|e| io(&std::env::temp_dir(), e))?;
    let on_disk = || files.iter().filter(|f| f.content.is_none());
    let before = on_disk().map(|f| stamp(&f.path)).collect::<Result<Vec<_>, _>>()?;

    let mut hashes = BTreeMap::new();
    for f in files {
        let content = match &f.content {
            Some(text) => text.as_bytes().to_vec(),
            None => std::fs::read(&f.path).map_err(|e| io(&f.path, e))?,
        };
        hashes.insert(f.relative.clone(), Sha256::digest(&content).into());
        let target = dir.path().join(&f.relative);
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder).map_err(|e| io(folder, e))?;
        }
        std::fs::write(&target, content).map_err(|e| io(&target, e))?;
    }

    for (f, before) in on_disk().zip(before) {
        if stamp(&f.path)? != before {
            return Ok(Err(f.path.clone()));
        }
    }
    Ok(Ok(Snapshot { dir, files: hashes }))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(dir: &Path, name: &str, content: &str) -> SourceFile {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        SourceFile {
            path,
            relative: name.into(),
            content: None,
        }
    }

    #[test]
    fn copies_nested_files_and_removes_them_on_drop() {
        let project = tempfile::tempdir().unwrap();
        let files = [
            source(project.path(), "a.kicad_sch", "root"),
            source(project.path(), "sheets/b.kicad_sch", "sub"),
        ];
        let snapshot = Snapshot::capture(&files).unwrap();
        let copy = snapshot.dir().to_owned();
        assert_eq!(std::fs::read_to_string(copy.join("sheets/b.kicad_sch")).unwrap(), "sub");
        drop(snapshot);
        assert!(!copy.exists());
    }

    #[test]
    fn hash_follows_content_and_only_the_files_asked_for() {
        let project = tempfile::tempdir().unwrap();
        let sheet = source(project.path(), "a.kicad_sch", "1");
        let mut board = source(project.path(), "a.kicad_pcb", "2");
        let hashes = |files: &[SourceFile]| {
            let snapshot = Snapshot::capture(files).unwrap();
            (snapshot.hash(&["kicad_sch"]), snapshot.hash(&["kicad_pcb"]))
        };
        let first = hashes(&[sheet.clone(), board.clone()]);
        assert_eq!(first, hashes(&[board.clone(), sheet.clone()]));
        board.content = Some("3".into());
        let second = hashes(&[sheet, board]);
        assert_eq!(first.0, second.0);
        assert_ne!(first.1, second.1);
    }

    #[test]
    fn unsaved_content_replaces_the_file_in_the_copy_only() {
        let project = tempfile::tempdir().unwrap();
        let mut file = source(project.path(), "a.kicad_pcb", "saved");
        file.content = Some("unsaved".into());
        let snapshot = Snapshot::capture(&[file.clone()]).unwrap();
        let copy = std::fs::read_to_string(snapshot.dir().join("a.kicad_pcb")).unwrap();
        assert_eq!(copy, "unsaved");
        assert_eq!(std::fs::read_to_string(&file.path).unwrap(), "saved");
    }

    #[test]
    fn refuses_a_file_outside_the_project() {
        let file = SourceFile {
            path: "/x/shared.kicad_sch".into(),
            relative: "../shared.kicad_sch".into(),
            content: None,
        };
        assert!(matches!(Snapshot::capture(&[file]), Err(SnapshotError::Outside(_))));
    }
}
