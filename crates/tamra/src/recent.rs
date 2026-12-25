// SPDX-License-Identifier: GPL-3.0-or-later
//! The projects opened last, kept in the user's own state folder.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEPT: usize = 10;

pub struct Recent {
    /// `None` when the system names no folder for the user.
    file: Option<PathBuf>,
    /// Held while the file is read and written.
    writing: Mutex<()>,
}

impl Recent {
    /// `TAMRA_RECENT_FILE` overrides the place, for tests.
    pub fn of_user() -> Self {
        let file = std::env::var_os("TAMRA_RECENT_FILE").map(PathBuf::from);
        Self::at(file.or_else(|| crate::bridge::state_dir().map(|d| d.join("recent.json"))))
    }

    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self::at(None)
    }

    fn at(file: Option<PathBuf>) -> Self {
        Self {
            file,
            writing: Mutex::new(()),
        }
    }

    /// Paths of the projects' files, the last opened first. Leaves out the ones that are gone.
    pub fn list(&self) -> Vec<String> {
        let mut paths = self.read();
        paths.retain(|p| Path::new(p).is_file());
        paths
    }

    pub fn add(&self, path: &str) {
        let Some(file) = &self.file else { return };
        let _writing = self.writing.lock().unwrap();
        let mut paths = self.read();
        paths.retain(|p| p != path);
        paths.insert(0, path.to_owned());
        paths.truncate(KEPT);
        if let Err(error) = write(file, &paths) {
            tracing::warn!(file = %file.display(), %error, "could not note the project as opened");
        }
    }

    /// Nothing, if the file is not there or not readable: it is only a convenience.
    fn read(&self) -> Vec<String> {
        let text = self.file.as_ref().and_then(|f| std::fs::read(f).ok());
        text.and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
    }
}

fn write(file: &Path, paths: &[String]) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    // Moved into place whole, because another Tamra may be reading it.
    let new = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&new, paths)?;
    new.persist(file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_opened_first_and_drops_what_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let recent = Recent::at(Some(dir.path().join("state/recent.json")));
        assert!(recent.list().is_empty());
        let project = |name: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("a.kicad_pro"), "").unwrap();
            folder.join("a.kicad_pro").to_str().unwrap().to_owned()
        };
        let all: Vec<_> = (0..12).map(|i| project(&format!("p{i}"))).collect();
        for path in &all {
            recent.add(path);
        }
        recent.add(&all[5]);
        let list = recent.list();
        assert_eq!((list.len(), &list[0], &list[1]), (KEPT, &all[5], &all[11]));
        std::fs::remove_dir_all(dir.path().join("p11")).unwrap();
        assert_eq!(recent.list()[1], all[10]);
        std::fs::write(dir.path().join("state/recent.json"), "[\"half").unwrap();
        assert!(recent.list().is_empty());
    }
}
