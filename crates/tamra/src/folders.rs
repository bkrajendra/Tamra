// SPDX-License-Identifier: GPL-3.0-or-later
//! What the browser is told about folders, so that the user can choose a project in one.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Folder {
    path: String,
    parent: Option<String>,
    /// Other places to start from: the user's folder, and the drives on Windows.
    places: Vec<Entry>,
    folders: Vec<Entry>,
    projects: Vec<Entry>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Entry {
    name: String,
    path: String,
}

/// A path as people write it. Windows' own full form begins with `\\?\`.
pub fn shown(path: &Path) -> String {
    let path = path.to_string_lossy();
    match path.strip_prefix(r"\\?\") {
        Some(rest) => rest
            .strip_prefix(r"UNC\")
            .map_or_else(|| rest.to_owned(), |share| format!(r"\\{share}")),
        None => path.into_owned(),
    }
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn places() -> Vec<Entry> {
    let mut places: Vec<Entry> = home()
        .into_iter()
        .map(|h| Entry {
            name: "Home".into(),
            path: shown(&h),
        })
        .collect();
    if cfg!(windows) {
        let drives = ('A'..='Z').map(|d| format!(r"{d}:\"));
        places.extend(drives.filter(|d| Path::new(d).is_dir()).map(|d| Entry {
            name: d.clone(),
            path: d,
        }));
    }
    places
}

/// The folders and projects in `path`, or in the user's folder. For a file, in the folder it is in. Blocks.
pub fn list(path: Option<&Path>) -> Result<Folder, String> {
    let start = path
        .map(Path::to_owned)
        .or_else(home)
        .unwrap_or_else(|| std::path::MAIN_SEPARATOR_STR.into());
    let unreadable = |e: std::io::Error| format!("{}: {e}", start.display());
    let mut dir = start.canonicalize().map_err(unreadable)?;
    if dir.is_file() {
        dir.pop();
    }
    let (mut folders, mut projects) = (vec![], vec![]);
    for entry in std::fs::read_dir(&dir).map_err(unreadable)?.flatten() {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if name.starts_with('.') {
            continue;
        }
        let project = path.extension().is_some_and(|e| e == "kicad_pro");
        // Follows links, as opening does.
        let entry = |name: &str| Entry {
            name: name.to_owned(),
            path: shown(&path),
        };
        if path.is_dir() {
            folders.push(entry(&name));
        } else if project {
            projects.push(entry(name.trim_end_matches(".kicad_pro")));
        }
    }
    for entries in [&mut folders, &mut projects] {
        entries.sort_by_cached_key(|e| e.name.to_lowercase());
    }
    Ok(Folder {
        parent: dir.parent().map(shown),
        path: shown(&dir),
        places: places(),
        folders,
        projects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_folders_and_projects_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["b", "A", ".git"] {
            std::fs::create_dir(dir.path().join(folder)).unwrap();
        }
        for file in ["node.kicad_pro", "node.kicad_pcb", "secret.txt"] {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let names = |entries: &[Entry]| entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let found = list(Some(dir.path())).unwrap();
        assert_eq!(names(&found.folders), ["A", "b"]);
        assert_eq!(names(&found.projects), ["node"]);
        let beside = list(Some(Path::new(&found.projects[0].path))).unwrap();
        assert_eq!(beside.path, found.path);
        assert_eq!(
            list(Some(Path::new(&found.folders[0].path))).unwrap().parent,
            Some(found.path)
        );
        assert!(list(Some(&dir.path().join("gone"))).is_err());
    }

    #[test]
    fn paths_are_shown_as_people_write_them() {
        assert_eq!(shown(Path::new(r"\\?\D:\projects\a")), r"D:\projects\a");
        assert_eq!(shown(Path::new(r"\\?\UNC\nas\work")), r"\\nas\work");
        assert_eq!(shown(Path::new("/home/me/a")), "/home/me/a");
    }
}
