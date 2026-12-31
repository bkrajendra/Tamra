// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a new project: an empty schematic and an empty board with two copper layers, in the
//! format of KiCad 10, which every later one reads too.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use kicad_sexpr::sch::{empty_schematic, MIN_VERSION};
use serde_json::json;

use crate::pages::{self, Wanted};

const BOARD: &str = include_str!("starter.kicad_pcb");
const LONGEST_NAME: usize = 64;
/// Where the user's wishes are kept. The guide of the agents names it too.
const WISHES: &str = "docs/preferences.md";

/// Names that Windows keeps for devices, with any extension.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];

/// A project that was just made. Its folder holds nothing else yet.
#[derive(Debug)]
pub struct Starter {
    dir: PathBuf,
    files: Vec<PathBuf>,
}

impl Starter {
    /// Makes the folder `name` in `parent` with the project of that name. What is there already
    /// stays as it is, and nothing is left behind when this fails. `wishes` is what the user wants for
    /// this project, in Markdown, for whoever works on it. `page` is for all its sheets. Blocks.
    pub fn create(parent: &Path, name: &str, wishes: Option<&str>, page: Option<Wanted>) -> Result<Self, String> {
        check_name(name)?;
        if !parent.is_absolute() || !parent.is_dir() {
            return Err(format!("{} is no folder.", parent.display()));
        }
        let mut project = json!({ "meta": { "filename": format!("{name}.kicad_pro"), "version": 3 } });
        let mut schematic = empty_schematic(MIN_VERSION, "10.0");
        let more = match page {
            Some(wanted) => pages::for_new(wanted, &mut schematic, &mut project)?,
            None => vec![],
        };
        let dir = parent.join(name);
        fs::create_dir(&dir).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => format!("“{name}” exists already in this folder. Choose another name."),
            _ => format!("{} could not be made: {e}", dir.display()),
        })?;
        let mut made = Self { dir, files: vec![] };
        let mut contents = vec![
            (format!("{name}.kicad_sch"), schematic),
            (format!("{name}.kicad_pcb"), BOARD.to_owned()),
            (format!("{name}.kicad_pro"), format!("{project:#}\n")),
        ];
        contents.extend(wishes.map(|text| (WISHES.to_owned(), text.to_owned())));
        contents.extend(more);
        for (file, text) in contents {
            if let Err(why) = made.add(&file, &text) {
                made.remove();
                return Err(why);
            }
        }
        Ok(made)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Puts one more file into the new project, by its path in there.
    pub fn add(&mut self, file: &str, text: &str) -> Result<(), String> {
        let path = self.dir.join(file);
        self.write(&path, text)
            .map_err(|e| format!("{} could not be written: {e}", path.display()))
    }

    fn write(&mut self, path: &Path, text: &str) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        self.files.push(path.to_owned());
        file.write_all(text.as_bytes())
    }

    /// Takes back what was made, for a project that could not be opened. Anything else in the folder stays.
    pub fn remove(self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
        // Fails when something else is in it.
        for folder in self.files.iter().filter_map(|f| f.parent()).filter(|f| *f != self.dir) {
            let _ = fs::remove_dir(folder);
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

/// Whether every system and KiCad can use this as the name of a folder and of files.
fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Give the project a name.".to_owned());
    }
    if name.chars().count() > LONGEST_NAME {
        return Err(format!("The name can have at most {LONGEST_NAME} characters."));
    }
    // KiCad takes `$` and `%` in a path for the start of a variable.
    if let Some(bad) = name.chars().find(|c| c.is_control() || r#"<>:"/\|?*$%"#.contains(*c)) {
        return Err(if bad.is_control() {
            "The name must be a single line.".to_owned()
        } else {
            format!("The name cannot have a “{bad}” in it.")
        });
    }
    if name.starts_with(['.', '-', ' ']) || name.ends_with(['.', ' ']) {
        return Err("The name cannot begin with a dot, a dash or a space, or end with a dot or a space.".to_owned());
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = NUMBERED_DEVICES.iter().filter_map(|d| stem.strip_prefix(d));
    let mut numbers = numbered.filter(|n| n.chars().count() == 1);
    if DEVICES.contains(&stem.as_str()) || numbers.any(|n| "123456789¹²³".contains(n)) {
        return Err(format!(
            "Windows keeps the name “{name}” for itself. Choose another one."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn makes_a_project_that_opens() {
        let dir = tempfile::tempdir().unwrap();
        let made = Starter::create(dir.path(), "Sensor Größe 1.2", None, None).unwrap();
        let project = Project::locate(made.dir()).unwrap();
        assert_eq!(project.name, "Sensor Größe 1.2");
        let loaded = project.load(&Default::default()).unwrap();
        assert_eq!(loaded.sheets.unwrap().unwrap().items.len(), 1);
        let layers = loaded.layers.unwrap().unwrap();
        assert!(layers.details.is_some());
        assert_eq!(layers.items.len(), 20);
        let ids = |starter: &Starter| fs::read_to_string(&starter.files[0]).unwrap();
        let other = Starter::create(dir.path(), "other", None, None).unwrap();
        assert_ne!(ids(&made), ids(&other), "each schematic has an id of its own");
    }

    #[test]
    fn touches_nothing_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        for (taken, is_dir) in [("folder", true), ("file", false)] {
            let path = dir.path().join(taken);
            if is_dir {
                fs::create_dir(&path).unwrap();
            } else {
                fs::write(&path, "mine").unwrap();
            }
            assert!(Starter::create(dir.path(), taken, None, None)
                .unwrap_err()
                .contains("exists already"));
        }
        assert_eq!(fs::read_dir(dir.path().join("folder")).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(dir.path().join("file")).unwrap(), "mine");
        assert!(Starter::create(&dir.path().join("gone"), "a", None, None).is_err());
        assert!(Starter::create(Path::new("."), "a", None, None).is_err());

        let made = Starter::create(dir.path(), "a", None, None).unwrap();
        fs::write(made.dir().join("notes.txt"), "mine").unwrap();
        made.remove();
        let left: Vec<_> = fs::read_dir(dir.path().join("a")).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "only what Tamra made is taken back");
        let mut made = Starter::create(dir.path(), "b", Some("# Mine"), None).unwrap();
        assert_eq!(fs::read_to_string(made.dir().join(WISHES)).unwrap(), "# Mine");
        made.add(".tamra/more.json", "{}").unwrap();
        assert!(made.add(".tamra/more.json", "[]").is_err());
        made.remove();
        assert!(!dir.path().join("b").exists());
    }

    #[test]
    fn gives_the_first_sheet_the_page_that_was_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let page = |size: &str| Wanted {
            settings: serde_json::from_value(json!({ "paper": { "size": size }, "company": "Copper" })).unwrap(),
            template: "signOff".to_owned(),
        };
        assert!(Starter::create(dir.path(), "a", None, Some(page("A9"))).is_err());
        assert!(!dir.path().join("a").exists());
        let made = Starter::create(dir.path(), "a", None, Some(page("A3"))).unwrap();
        let pages = Project::locate(made.dir()).unwrap().pages().unwrap();
        let pages = serde_json::to_value(pages).unwrap();
        assert_eq!(pages["template"], "signOff");
        let sheet = &pages["sheets"]["a.kicad_sch"];
        assert_eq!(sheet["settings"], pages["project"]);
        assert_eq!(
            (&sheet["settings"]["paper"]["size"], &sheet["behind"]),
            (&json!("A3"), &json!(false))
        );
        made.remove();
        assert!(!dir.path().join("a").exists());
    }

    #[test]
    fn refuses_names_that_some_system_cannot_use() {
        let long = "x".repeat(65);
        let bad = [
            "", " a", "a ", "a.", ".a", "..", "-a", "a/b", r"a\b", "a:b", "a\nb", "${HOME}", "50%", "nul", "Con.txt",
            "COM1", "lpt9.a", &long,
        ];
        for name in bad {
            assert!(check_name(name).is_err(), "{name:?}");
        }
        for name in ["a", "USB-C lamp", "Lüfter_2", "com", "COM10", "console", "v1.2", "नमस्ते"] {
            assert_eq!(check_name(name), Ok(()), "{name:?}");
        }
    }
}
