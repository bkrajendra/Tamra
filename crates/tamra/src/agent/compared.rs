// SPDX-License-Identifier: GPL-3.0-or-later
//! What a turn changed: the project before and after it, side by side.

use std::collections::BTreeMap;
use std::path::{Component, Path};
use std::sync::LazyLock;

use serde::Serialize;
use tamra_core::compare::{boards, schematics, settings, BoardChanges, Change, SchematicChanges};
use tamra_core::details::Details;
use tamra_core::history::Entry;
use tamra_core::model::ProjectView;
use tamra_kicad::{Contents, KicadInstall, Loaded, Project};
use tempfile::TempDir;
use tokio::sync::OnceCell;

use crate::render::{State, BOARD_FILES, SCHEMATIC_FILES};

/// The parts of a project's file that belong to the design. The rest is how KiCad's windows look.
const SETTINGS: [&str; 5] = [
    "board.design_settings",
    "erc",
    "net_settings",
    "schematic",
    "text_variables",
];

const TOP_SHEETS: &str = "schematic.top_level_sheets";

/// The settings that KiCad 11 writes into a project that has none, at the first time it saves.
static DEFAULTS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    let defaults = serde_json::from_str(include_str!("kicad_defaults.json")).unwrap_or_default();
    let all = settings(&serde_json::Value::Null, &defaults).into_iter();
    all.filter_map(|c| Some((c.property, c.after?))).collect()
});

/// Files by their path in the project.
pub type Files = BTreeMap<String, Vec<u8>>;

pub struct Compared {
    before: Side,
    after: Side,
    lists: Lists,
    drawn: OnceCell<()>,
}

/// One of the two states, in a folder of its own.
struct Side {
    /// `None` if there was no design yet.
    read: Option<(State, Loaded)>,
    _dir: TempDir,
}

/// What is different, in lists.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Lists {
    /// `None` if it is the same, or could not be read.
    schematic: Option<SchematicChanges>,
    board: Option<BoardChanges>,
    /// Rules, net classes and the like.
    settings: Vec<Change>,
    /// The names of the sheets, by their ids.
    sheets: BTreeMap<String, String>,
    /// What could not be compared, in words.
    problems: Vec<String>,
}

#[derive(Serialize)]
pub struct Drawings {
    before: Option<ProjectView>,
    after: Option<ProjectView>,
}

impl Compared {
    /// `files` are those before and after.
    pub async fn new(name: &str, files: [Files; 2], install: Option<&KicadInstall>) -> Result<Self, String> {
        let mut lists = Lists {
            settings: settings_changes(name, &files),
            ..Lists::default()
        };
        let [before, after] = files;
        let (before, after) = tokio::try_join!(Side::new(name, before, install), Side::new(name, after, install))?;
        lists.compare(&before, &after);
        Ok(Self {
            before,
            after,
            lists,
            drawn: OnceCell::new(),
        })
    }

    pub fn lists(&self) -> &Lists {
        &self.lists
    }

    /// Has KiCad draw both, which takes a while the first time.
    pub async fn drawings(&self, install: &KicadInstall) -> Drawings {
        let draw = async || {
            tokio::join!(self.before.draw(install), self.after.draw(install));
        };
        self.drawn.get_or_init(draw).await;
        let view = |side: &Side| side.read.as_ref().map(|(state, _)| state.view());
        Drawings {
            before: view(&self.before),
            after: view(&self.after),
        }
    }

    pub async fn asset(&self, id: &str) -> Option<std::io::Result<Vec<u8>>> {
        for (state, _) in [&self.before, &self.after].into_iter().filter_map(|s| s.read.as_ref()) {
            if let Some(content) = state.asset(id).await {
                return Some(content);
            }
        }
        None
    }
}

impl Side {
    async fn new(name: &str, files: Files, install: Option<&KicadInstall>) -> Result<Self, String> {
        let has = |extension: &str| files.contains_key(&format!("{name}.{extension}"));
        let is_design = has("kicad_sch") || has("kicad_pcb");
        let written = tokio::task::spawn_blocking(move || write(&files)).await;
        let dir = written.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let read = if is_design {
            let project = Project {
                dir: dir.path().canonicalize().map_err(|e| e.to_string())?,
                name: name.to_owned(),
            };
            Some(State::of_the_past(project, install).await?)
        } else {
            None
        };
        Ok(Self { read, _dir: dir })
    }

    async fn draw(&self, install: &KicadInstall) {
        if let Some((state, _)) = &self.read {
            state.draw(install).await;
        }
    }

    /// Names files as the user knows them in what went wrong.
    fn named<T>(&self, found: Result<T, String>) -> Result<T, String> {
        let Some((state, _)) = &self.read else { return found };
        let dir = format!("{}{}", state.dir().display(), std::path::MAIN_SEPARATOR);
        found.map_err(|why| why.replace(&dir, ""))
    }

    fn hash(&self, extensions: &[&str]) -> Option<String> {
        self.read.as_ref().map(|(_, loaded)| loaded.snapshot.hash(extensions))
    }
}

/// What a document holds. `Ok(None)` if there is none.
fn details<T>(read: Option<&Option<Result<Contents<T>, String>>>) -> Result<Option<&Details>, String> {
    match read.and_then(Option::as_ref) {
        None => Ok(None),
        Some(Err(why)) => Err(why.clone()),
        Some(Ok(contents)) => match &contents.details {
            Some(details) => Ok(Some(details)),
            None => Err("Tamra could not read what it holds".into()),
        },
    }
}

impl Lists {
    fn compare(&mut self, before: &Side, after: &Side) {
        for side in [before, after] {
            let sheets = side.read.as_ref().and_then(|(_, l)| l.sheets.as_ref()?.as_ref().ok());
            let sheets = sheets.into_iter().flat_map(|s| &s.items);
            self.sheets.extend(sheets.map(|s| (s.id.clone(), s.name.clone())));
        }
        if before.hash(&SCHEMATIC_FILES) != after.hash(&SCHEMATIC_FILES) {
            let of = |side: &Side| match details(side.read.as_ref().map(|(_, l)| &l.sheets))? {
                Some(Details::Schematic(details)) => Ok(details.clone()),
                _ => Ok(Default::default()),
            };
            self.schematic = self
                .both("schematic", before.named(of(before)), after.named(of(after)))
                .map(|(a, b)| schematics(&a, &b))
                .filter(|found| *found != no_connection_changed());
        }
        if before.hash(&BOARD_FILES) != after.hash(&BOARD_FILES) {
            let of = |side: &Side| match details(side.read.as_ref().map(|(_, l)| &l.layers))? {
                Some(Details::Board(details)) => Ok(details.clone()),
                _ => Ok(Default::default()),
            };
            self.board = self
                .both("board", before.named(of(before)), after.named(of(after)))
                .map(|(a, b)| boards(&a, &b))
                .filter(|found| *found != BoardChanges::default());
        }
    }

    fn both<T>(&mut self, what: &str, before: Result<T, String>, after: Result<T, String>) -> Option<(T, T)> {
        let (when, why) = match (before, after) {
            (Ok(before), Ok(after)) => return Some((before, after)),
            (Err(why), _) => ("before", why),
            (_, Err(why)) => ("after", why),
        };
        self.problems
            .push(format!("The {what} from {when} the change cannot be compared: {why}"));
        None
    }
}

fn no_connection_changed() -> SchematicChanges {
    SchematicChanges {
        connections: Some(Default::default()),
        ..SchematicChanges::default()
    }
}

fn settings_changes(name: &str, [before, after]: &[Files; 2]) -> Vec<Change> {
    let json = |files: &Files| {
        let file = files.get(&format!("{name}.kicad_pro"));
        file.and_then(|f| serde_json::from_slice(f).ok()).unwrap_or_default()
    };
    let mut changes = settings(&json(before), &json(after));
    changes.retain(|change| {
        let is_design = SETTINGS.iter().any(|place| change.property.starts_with(*place));
        // KiCad counts the format of each group there, and lists the sheets that are compared already.
        let is_kept = change.property.ends_with("meta.version") || change.property.starts_with(TOP_SHEETS);
        // A setting that is missing has its default, so nothing is different when KiCad writes it down.
        let is_default = match (&change.before, &change.after) {
            (None, Some(value)) | (Some(value), None) => DEFAULTS.get(&change.property) == Some(value),
            _ => false,
        };
        is_design && !is_kept && !is_default
    });
    // Rules are text, so the lines that came and went say the most.
    let lines = |files: &Files| -> Vec<String> {
        let file = files
            .get(&format!("{name}.kicad_dru"))
            .map(|f| String::from_utf8_lossy(f));
        let lines = file.iter().flat_map(|f| f.lines()).map(|l| l.trim().to_owned());
        lines.filter(|l| !l.is_empty()).collect()
    };
    let (old, new) = (lines(before), lines(after));
    let only = |a: &[String], b: &[String]| {
        let lines: Vec<&str> = a.iter().filter(|l| !b.contains(l)).map(String::as_str).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    };
    let (gone, come) = (only(&old, &new), only(&new, &old));
    if gone.is_some() || come.is_some() {
        changes.push(Change {
            property: "Custom rules".into(),
            before: gone,
            after: come,
        });
    }
    changes
}

fn write(files: &Files) -> std::io::Result<TempDir> {
    let dir = tempfile::Builder::new().prefix("tamra-past-").tempdir()?;
    for (path, content) in files {
        let path = Path::new(path);
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(std::io::Error::other(format!(
                "{} is not in the project",
                path.display()
            )));
        }
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(dir.path()))?;
        std::fs::write(path, content)?;
    }
    Ok(dir)
}

/// The files of an entry before and after. `None` as long as its turn runs.
pub fn files_of(
    entry: &Entry,
    content: impl Fn(&str) -> std::io::Result<Vec<u8>>,
) -> std::io::Result<Option<[Files; 2]>> {
    let Some(after) = &entry.after else { return Ok(None) };
    let read = |state: &tamra_core::history::State| -> std::io::Result<Files> {
        let files = state.files.iter();
        files.map(|(path, hash)| Ok((path.clone(), content(hash)?))).collect()
    };
    Ok(Some([read(&entry.before)?, read(after)?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(rule: &str, rules: &str) -> Files {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer");
        let read = |file: &str| std::fs::read(fixture.join(file)).unwrap();
        let settings = format!(
            r#"{{"board":{{"design_settings":{{"meta":{{"version":{rule}}},"rules":{{"min_clearance":{rule}}}}},"layer_presets":[{rule}]}}}}"#
        );
        Files::from([
            ("mixer.kicad_sch".into(), read("mixer.kicad_sch")),
            ("channel.kicad_sch".into(), read("channel.kicad_sch")),
            ("mixer.kicad_pcb".into(), read("mixer.kicad_pcb")),
            ("mixer.kicad_pro".into(), settings.into()),
            ("mixer.kicad_dru".into(), rules.into()),
        ])
    }

    #[tokio::test]
    async fn lists_rules_and_not_how_windows_look() {
        let sides = [files("0.2", "(version 1)\n(a)\n"), files("0.1", "(version 1)\n(b)\n")];
        let compared = Compared::new("mixer", sides, None).await.unwrap();
        let lists = compared.lists();
        assert_eq!(lists.problems, Vec::<String>::new());
        assert!(lists.schematic.is_none() && lists.board.is_none());
        let found: Vec<_> = lists.settings.iter().map(|c| c.property.as_str()).collect();
        assert_eq!(found, ["board.design_settings.rules.min_clearance", "Custom rules"]);
        assert_eq!(lists.settings[1].before.as_deref(), Some("(a)"));
    }

    #[test]
    fn leaves_out_what_kicad_writes_at_its_first_save() {
        let saved = |change: fn(&mut serde_json::Value)| {
            let mut all = serde_json::from_str(include_str!("kicad_defaults.json")).unwrap();
            change(&mut all);
            Files::from([("a.kicad_pro".into(), all.to_string().into())])
        };
        let new = || Files::from([("a.kicad_pro".into(), b"{}".to_vec())]);
        let names = |sides| -> Vec<String> {
            let changes = settings_changes("a", &sides).into_iter();
            changes.map(|c| c.property).collect()
        };
        let first = saved(|all| all["schematic"]["top_level_sheets"] = serde_json::json!([{ "name": "a" }]));
        assert_eq!(names([new(), first.clone()]), Vec::<String>::new());
        assert_eq!(names([first, new()]), Vec::<String>::new());

        let set = saved(|all| {
            all["board"]["design_settings"]["rules"]["min_clearance"] = 0.15.into();
            all["text_variables"]["REV"] = "B".into();
        });
        let expected = ["board.design_settings.rules.min_clearance", "text_variables.REV"];
        assert_eq!(names([new(), set.clone()]), expected);
        assert_eq!(names([saved(|_| ()), set]), expected);
    }

    #[tokio::test]
    async fn a_project_that_was_empty_gains_its_sheets() {
        let compared = Compared::new("mixer", [Files::new(), files("0.2", "")], None)
            .await
            .unwrap();
        assert_eq!(compared.lists().schematic.as_ref().unwrap().sheets_added.len(), 3);
        assert!(compared.lists().board.is_some());
    }

    #[tokio::test]
    async fn says_which_state_could_not_be_read() {
        let mut broken = files("0.2", "");
        broken.insert("mixer.kicad_sch".into(), b"(kicad_sch".to_vec());
        let compared = Compared::new("mixer", [files("0.2", ""), broken], None).await.unwrap();
        let [problem] = &compared.lists().problems[..] else {
            panic!()
        };
        assert!(problem.starts_with("The schematic from after the change"));
        assert!(!problem.contains("tamra-past-"), "{problem}");
    }

    #[test]
    fn writes_nothing_outside_its_folder() {
        assert!(write(&Files::from([("../out".into(), vec![])])).is_err());
    }
}
