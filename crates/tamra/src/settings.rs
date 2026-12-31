// SPDX-License-Identifier: GPL-3.0-or-later
//! What the user chose for Tamra, kept in the user's own state folder.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::json;
use crate::skills::Id;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The setup was finished or skipped.
    pub setup_done: bool,
    /// The `kicad-cli` to use before any that is found.
    pub kicad_cli: Option<PathBuf>,
    /// Look for a new version of Tamra at each start.
    pub check_updates: bool,
    /// Offer the chat beside an open project.
    pub chat: bool,
    pub skills: Skills,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Skills {
    /// Tamra suggests skills for a message by itself.
    pub suggest: bool,
    /// More folders to look for skills in.
    pub folders: Vec<PathBuf>,
    pub off: BTreeSet<Id>,
}

impl Default for Skills {
    fn default() -> Self {
        Self {
            suggest: true,
            folders: vec![],
            off: BTreeSet::new(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            setup_done: false,
            kicad_cli: None,
            check_updates: true,
            chat: true,
            skills: Skills::default(),
        }
    }
}

/// What a page asks to change. What it leaves out stays.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Change {
    setup_done: Option<bool>,
    /// Empty for none.
    kicad_cli: Option<String>,
    check_updates: Option<bool>,
    chat: Option<bool>,
}

pub struct Kept {
    /// `None` when the system names no folder for the user.
    file: Option<PathBuf>,
    now: watch::Sender<Settings>,
}

impl Kept {
    pub fn of_user() -> Self {
        Self::at(crate::bridge::state_dir().map(|d| d.join("settings.json")))
    }

    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self::at(None)
    }

    fn at(file: Option<PathBuf>) -> Self {
        let kept = file.as_deref().and_then(json::read).unwrap_or_default();
        Self {
            file,
            now: watch::Sender::new(kept),
        }
    }

    pub fn now(&self) -> Settings {
        self.now.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<Settings> {
        self.now.subscribe()
    }

    pub fn change_skills(&self, change: impl FnOnce(&mut Skills)) -> Result<(), String> {
        let mut result = Ok(());
        self.now.send_modify(|now| {
            change(&mut now.skills);
            result = self.write(now);
        });
        result
    }

    fn write(&self, now: &Settings) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        json::write(file, now).map_err(|e| format!("The settings could not be saved: {e}"))
    }

    pub fn change(&self, change: Change) -> Result<(), String> {
        let kicad_cli = change.kicad_cli.as_deref().map(str::trim);
        let kicad_cli = match kicad_cli {
            Some("") => Some(None),
            Some(path) => Some(Some(kicad_cli_at(Path::new(path)).ok_or_else(|| {
                format!(
                    "There is no kicad-cli at {path}. Give the program itself, or the folder KiCad is installed in."
                )
            })?)),
            None => None,
        };
        let mut result = Ok(());
        self.now.send_modify(|now| {
            if let Some(done) = change.setup_done {
                now.setup_done = done;
            }
            if let Some(check) = change.check_updates {
                now.check_updates = check;
            }
            if let Some(chat) = change.chat {
                now.chat = chat;
            }
            if let Some(cli) = kicad_cli {
                now.kicad_cli = cli;
            }
            result = self.write(now);
        });
        result
    }
}

/// Tamra runs this program, so nothing with another name is taken for it.
fn kicad_cli_at(path: &Path) -> Option<PathBuf> {
    let name = format!("kicad-cli{}", std::env::consts::EXE_SUFFIX);
    if path.is_dir() {
        let places = ["", "bin", "Contents/MacOS", "KiCad.app/Contents/MacOS"];
        return places.iter().map(|p| path.join(p).join(&name)).find(|p| p.is_file());
    }
    let named = path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name.as_str()));
    (path.is_absolute() && named && path.is_file()).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_was_chosen_and_takes_only_kicads_program() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/settings.json");
        let kept = Kept::at(Some(file.clone()));
        assert_eq!(kept.now(), Settings::default());

        let bin = dir.path().join("KiCad/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let cli = bin.join(format!("kicad-cli{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&cli, "").unwrap();
        let other = bin.join("other");
        std::fs::write(&other, "").unwrap();
        let choose = |path: &Path| Change {
            kicad_cli: Some(path.display().to_string()),
            ..Default::default()
        };
        assert!(kept.change(choose(&other)).is_err());
        assert!(kept.change(choose(&dir.path().join("none"))).is_err());
        kept.change(choose(bin.parent().unwrap())).unwrap();
        kept.change(Change {
            setup_done: Some(true),
            ..Default::default()
        })
        .unwrap();

        let again = Kept::at(Some(file));
        let expected = Settings {
            setup_done: true,
            kicad_cli: Some(cli),
            check_updates: true,
            chat: true,
            skills: Skills::default(),
        };
        assert_eq!(again.now(), expected);
        again.change(choose(Path::new(""))).unwrap();
        assert_eq!(again.now().kicad_cli, None);
    }
}
