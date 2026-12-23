// SPDX-License-Identifier: GPL-3.0-or-later
//! Private copies of a project's files. Parsing and exports only ever see a copy, so a file that is
//! being saved cannot be read half-written, and nothing can write to the source project.

use std::path::{Component, Path, PathBuf};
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
    hash: String,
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

    /// SHA-256 over every file's name and content.
    pub fn hash(&self) -> &str {
        &self.hash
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
    let before = files.iter().map(|f| stamp(&f.path)).collect::<Result<Vec<_>, _>>()?;

    let mut sorted: Vec<&SourceFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.relative.cmp(&b.relative));
    let mut hash = Sha256::new();
    for f in sorted {
        let content = std::fs::read(&f.path).map_err(|e| io(&f.path, e))?;
        let name = f.relative.to_string_lossy();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((content.len() as u64).to_le_bytes());
        hash.update(&content);
        let target = dir.path().join(&f.relative);
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder).map_err(|e| io(folder, e))?;
        }
        std::fs::write(&target, content).map_err(|e| io(&target, e))?;
    }

    for (f, before) in files.iter().zip(before) {
        if stamp(&f.path)? != before {
            return Ok(Err(f.path.clone()));
        }
    }
    let hash = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(Ok(Snapshot { dir, hash }))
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
    fn hash_follows_content_and_not_order() {
        let project = tempfile::tempdir().unwrap();
        let a = source(project.path(), "a", "1");
        let b = source(project.path(), "b", "2");
        let first = Snapshot::capture(&[a.clone(), b.clone()]).unwrap();
        let again = Snapshot::capture(&[b.clone(), a.clone()]).unwrap();
        assert_eq!(first.hash(), again.hash());
        std::fs::write(&b.path, "3").unwrap();
        assert_ne!(first.hash(), Snapshot::capture(&[a, b]).unwrap().hash());
    }

    #[test]
    fn refuses_a_file_outside_the_project() {
        let file = SourceFile {
            path: "/x/shared.kicad_sch".into(),
            relative: "../shared.kicad_sch".into(),
        };
        assert!(matches!(Snapshot::capture(&[file]), Err(SnapshotError::Outside(_))));
    }
}
