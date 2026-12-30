// SPDX-License-Identifier: GPL-3.0-or-later
//! Which files of a project folder matter to the drawings, and whether any of them changed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const EXTENSIONS: [&str; 5] = ["kicad_pro", "kicad_sch", "kicad_pcb", "kicad_dru", "kicad_wks"];
/// Folders this far below the project's are not looked at.
const DEPTH: usize = 12;

/// The size and time of every file that matters.
pub type Files = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;

/// Whether a change to `path` can change a drawing. Copies that KiCad saves by itself do not count.
pub fn matters(path: &Path) -> bool {
    let known = path.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e == *x));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    known && !name.starts_with(['.', '~', '#']) && !name.starts_with("_autosave-")
}

fn skipped(folder: &str) -> bool {
    folder.starts_with('.') || folder.ends_with("-backups") || folder == "node_modules" || folder == "target"
}

/// Looks through `dir`, without following links. What cannot be read counts as not there.
pub fn scan(dir: &Path) -> Files {
    let mut files = Files::new();
    let mut folders = vec![(dir.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < DEPTH && !skipped(&entry.file_name().to_string_lossy()) {
                    folders.push((path, depth + 1));
                }
            } else if matters(&path) {
                // Follows a link to a file: what it points to is what gets drawn.
                if let Ok(meta) = std::fs::metadata(&path) {
                    files.insert(path, (meta.len(), meta.modified().ok()));
                }
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_design_files_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        for name in [
            "a.kicad_pcb",
            "sheets/b.kicad_sch",
            "a.kicad_prl",
            "a.kicad_pcb.lck",
            "~a.kicad_pcb.lck",
            "_autosave-a.kicad_pcb",
            "a-backups/a.kicad_pcb",
            ".history/a.kicad_sch",
        ] {
            write(name);
        }
        let first = scan(dir.path());
        let names: Vec<_> = first.keys().map(|p| p.strip_prefix(dir.path()).unwrap()).collect();
        assert_eq!(names, [Path::new("a.kicad_pcb"), Path::new("sheets/b.kicad_sch")]);

        write("a.kicad_prl");
        assert_eq!(first, scan(dir.path()));
        std::fs::write(dir.path().join("a.kicad_pcb"), "longer").unwrap();
        assert_ne!(first, scan(dir.path()));
        assert!(scan(&dir.path().join("gone")).is_empty());
    }
}
