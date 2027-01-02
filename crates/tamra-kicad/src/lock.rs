//! Whether a KiCad has a document open.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

/// KiCad has this file beside each document that it has open.
fn lock_of(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("~{name}.lck"))
}

/// Whether a KiCad has the document open. A KiCad that was ended or crashed leaves its file behind.
/// From KiCad 11 on, which writes a token into the file, the system keeps it locked for as long as
/// that KiCad runs. An older one only makes the file, so there it always counts.
pub(crate) fn is_open(document: &Path) -> bool {
    let lock = lock_of(document);
    let Ok(file) = File::open(&lock) else {
        return lock.exists();
    };
    let record: Option<serde_json::Value> = serde_json::from_reader(&file).ok();
    if record.is_none_or(|r| r.get("token").is_none()) {
        return true;
    }
    // Shared, so that two that ask at once do not take each other for a KiCad. A program that is
    // started meanwhile has `file` for a moment too, so closing it would not be enough.
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock | TryLockError::Error(_)) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn tells_a_left_over_lock_from_one_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let document = dir.path().join("a.kicad_pro");
        let lock = dir.path().join("~a.kicad_pro.lck");
        assert!(!is_open(&document));

        fs::write(&lock, r#"{"hostname":"h","token":"1f","username":"u"}"#).unwrap();
        assert!(!is_open(&document));
        let kicad = File::options().read(true).write(true).open(&lock).unwrap();
        kicad.try_lock().unwrap();
        assert!(is_open(&document));
        kicad.unlock().unwrap();
        assert!(!is_open(&document));
        assert!(lock.exists());

        // KiCad 10 does not lock its file, and a file that is being written says nothing yet.
        for text in [r#"{"hostname":"h","username":"u"}"#, ""] {
            fs::write(&lock, text).unwrap();
            assert!(is_open(&document), "{text}");
        }
    }
}
