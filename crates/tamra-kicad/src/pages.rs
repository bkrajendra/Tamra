// SPDX-License-Identifier: GPL-3.0-or-later
//! The page size, title block and drawing sheet of a project's schematic.
//!
//! KiCad keeps a page and a title block in each sheet file, and one drawing sheet for the whole
//! project. It knows no values that all sheets share, so Tamra keeps those in [`KEPT`], with the
//! fields that a sheet has for itself. What KiCad reads is always written into its own files.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use kicad_domain::sheet::{Page, SheetSettings, TitleBlock, MAX_USER_MM, MIN_USER_MM, SIZES};
use kicad_sexpr::{hierarchy, sheet};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::Project;

pub const KEPT: &str = ".tamra/pages.json";
const COMMENTS: usize = 9;
/// In characters.
const LONGEST: usize = 500;
const CUSTOM: &str = "User";
const PAPER: &str = "paper";
const FIELDS: [&str; 14] = [
    PAPER, "title", "date", "revision", "company", "comment1", "comment2", "comment3", "comment4", "comment5",
    "comment6", "comment7", "comment8", "comment9",
];

/// KiCad's own drawing sheet, which needs no file.
const STANDARD: &str = "standard";
/// A drawing sheet that is not one of Tamra's. It stays as it is.
const OTHER: &str = "other";

/// A drawing sheet that Tamra brings along: its id, the file in the project, and what is in it.
type Template = (&'static str, &'static str, &'static str);
const TEMPLATES: [Template; 4] = [
    (
        "compact",
        "page-compact.kicad_wks",
        include_str!("templates/page-compact.kicad_wks"),
    ),
    (
        "signOff",
        "page-sign-off.kicad_wks",
        include_str!("templates/page-sign-off.kicad_wks"),
    ),
    (
        "frame",
        "page-frame.kicad_wks",
        include_str!("templates/page-frame.kicad_wks"),
    ),
    (
        "blank",
        "page-blank.kicad_wks",
        include_str!("templates/page-blank.kicad_wks"),
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    /// As KiCad names it, or `User` for one with a width and height.
    pub size: String,
    #[serde(default)]
    pub portrait: bool,
    #[serde(default)]
    pub width_mm: Option<f64>,
    #[serde(default)]
    pub height_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSettings {
    pub paper: Paper,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub company: String,
    /// The first is comment 1.
    #[serde(default)]
    pub comments: [String; COMMENTS],
}

impl From<SheetSettings> for PageSettings {
    fn from(read: SheetSettings) -> Self {
        let (page, mut block) = (read.page, read.title_block);
        Self {
            paper: Paper {
                size: page.size,
                portrait: page.portrait,
                width_mm: page.width_mm,
                height_mm: page.height_mm,
            },
            title: block.title,
            date: block.date,
            revision: block.revision,
            company: block.company,
            comments: std::array::from_fn(|i| block.comments.remove(&(i as u8 + 1)).unwrap_or_default()),
        }
    }
}

impl PageSettings {
    fn for_kicad(&self) -> SheetSettings {
        let comments = self.comments.iter().zip(1..).filter(|(text, _)| !text.is_empty());
        SheetSettings {
            page: Page {
                size: self.paper.size.clone(),
                width_mm: self.paper.width_mm,
                height_mm: self.paper.height_mm,
                portrait: self.paper.portrait,
            },
            title_block: TitleBlock {
                title: self.title.clone(),
                date: self.date.clone(),
                revision: self.revision.clone(),
                company: self.company.clone(),
                comments: comments.map(|(text, number)| (number, text.clone())).collect(),
            },
        }
    }

    /// What is said that KiCad can hold, without what has no meaning for this size.
    fn checked(mut self) -> Result<Self, String> {
        let paper = &mut self.paper;
        if paper.size == CUSTOM {
            let good = |mm: Option<f64>| mm.is_some_and(|mm| (MIN_USER_MM..=MAX_USER_MM).contains(&mm));
            if !good(paper.width_mm) || !good(paper.height_mm) {
                return Err(format!(
                    "The width and height of a custom page must be from {MIN_USER_MM} to {MAX_USER_MM} mm."
                ));
            }
            paper.portrait = false;
        } else {
            if !SIZES.contains(&paper.size.as_str()) {
                return Err(format!("KiCad has no page size “{}”.", paper.size));
            }
            (paper.width_mm, paper.height_mm) = (None, None);
        }
        for (field, text) in FIELDS[1..].iter().zip(self.texts_mut()) {
            *text = text.trim().to_owned();
            if text.chars().count() > LONGEST {
                return Err(format!("The {field} can have at most {LONGEST} characters."));
            }
            if text.chars().any(char::is_control) {
                return Err(format!("The {field} must be a single line."));
            }
        }
        Ok(self)
    }

    /// In the order of [`FIELDS`], which has the paper before them.
    fn texts(&self) -> impl Iterator<Item = &String> {
        let first = [&self.title, &self.date, &self.revision, &self.company];
        first.into_iter().chain(&self.comments)
    }

    fn texts_mut(&mut self) -> impl Iterator<Item = &mut String> {
        let first = [&mut self.title, &mut self.date, &mut self.revision, &mut self.company];
        first.into_iter().chain(&mut self.comments)
    }

    /// The fields in which `other` says something else.
    fn differences(&self, other: &Self) -> impl Iterator<Item = &'static str> {
        let page = |of: &Self| SheetSettings {
            page: of.for_kicad().page,
            ..Default::default()
        };
        let paper = page(self).same_as(&page(other));
        let texts = self.texts().zip(other.texts()).map(|(a, b)| a == b);
        let same: Vec<bool> = std::iter::once(paper).chain(texts).collect();
        FIELDS.into_iter().zip(same).filter(|(_, same)| !same).map(|(f, _)| f)
    }

    /// The fields that are as in a sheet that KiCad just made.
    fn untouched(&self) -> BTreeSet<&'static str> {
        let paper = self.paper.size == "A4" && !self.paper.portrait;
        let empty = std::iter::once(paper).chain(self.texts().map(String::is_empty));
        FIELDS
            .into_iter()
            .zip(empty)
            .filter(|(_, e)| *e)
            .map(|(f, _)| f)
            .collect()
    }
}

/// What a new project starts with, or an open one is changed to.
#[derive(Debug, Clone, Deserialize)]
pub struct Wanted {
    pub settings: PageSettings,
    /// The id of the drawing sheet.
    pub template: String,
}

/// What one sheet is changed to.
#[derive(Debug, Clone, Deserialize)]
pub struct WantedSheet {
    pub file: String,
    pub settings: PageSettings,
    /// The fields that this sheet has for itself. The others become the project's.
    pub own: BTreeSet<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pages {
    /// What the sheets have that say nothing else.
    project: PageSettings,
    template: String,
    /// The file of a drawing sheet that is not one of Tamra's.
    other_template: Option<String>,
    /// By the name that [`SheetView::file`](tamra_core::model::SheetView::file) has.
    sheets: BTreeMap<String, SheetPage>,
}

#[derive(Debug, Serialize)]
pub struct SheetPage {
    settings: PageSettings,
    own: BTreeSet<String>,
    /// It should have the project's settings and does not, as a sheet that was added later.
    behind: bool,
}

/// What [`KEPT`] holds.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    project: PageSettings,
    /// By sheet file.
    #[serde(default)]
    own: BTreeMap<String, BTreeSet<String>>,
}

struct SheetFile {
    path: PathBuf,
    text: String,
    settings: PageSettings,
}

struct Read {
    kept: Kept,
    /// Whether the project had [`KEPT`].
    known: bool,
    sheets: BTreeMap<String, SheetFile>,
}

impl Read {
    /// The fields that a sheet has for itself: those the user chose, and those that say something
    /// else than the project, because they were set in KiCad.
    fn own(&self, name: &str) -> BTreeSet<String> {
        let sheet = &self.sheets[name].settings;
        let mut untouched = sheet.untouched();
        if !self.known {
            // Before the project had settings, every size was chosen in KiCad.
            untouched.remove(PAPER);
        }
        let set = sheet.differences(&self.kept.project).filter(|f| !untouched.contains(f));
        let chosen = self.kept.own.get(name).into_iter().flatten().cloned();
        chosen.chain(set.map(str::to_owned)).collect()
    }
}

/// `settings` with the project's in every field that is not `own`.
fn joined(settings: &PageSettings, own: &BTreeSet<String>, project: &PageSettings) -> PageSettings {
    let mut all = settings.clone();
    if !own.contains(PAPER) {
        all.paper = project.paper.clone();
    }
    for ((field, text), shared) in FIELDS[1..].iter().zip(all.texts_mut()).zip(project.texts()) {
        if !own.contains(*field) {
            text.clone_from(shared);
        }
    }
    all
}

/// A file to write, and what it held.
struct Change {
    path: PathBuf,
    before: Option<String>,
    after: String,
}

impl Project {
    /// The page settings of the project and of each sheet file. Blocks.
    pub fn pages(&self) -> Result<Pages, String> {
        let read = self.read_pages()?;
        let (template, other_template) = match self.drawing_sheet()? {
            name if name.is_empty() => (STANDARD, None),
            name => match TEMPLATES.iter().find(|(_, file, _)| in_project(&name) == Some(file)) {
                Some((id, ..)) => (*id, None),
                None => (OTHER, Some(name)),
            },
        };
        let mut sheets = BTreeMap::new();
        for (name, sheet) in &read.sheets {
            let own = read.own(name);
            let then = joined(&sheet.settings, &own, &read.kept.project);
            let page = SheetPage {
                behind: then.differences(&sheet.settings).next().is_some(),
                settings: sheet.settings.clone(),
                own,
            };
            sheets.insert(name.clone(), page);
        }
        Ok(Pages {
            project: read.kept.project,
            template: template.to_owned(),
            other_template,
            sheets,
        })
    }

    /// Changes the project's settings, and with them every sheet that has none of its own. Blocks.
    pub fn set_pages(&self, wanted: Wanted) -> Result<(), String> {
        let settings = wanted.settings.checked()?;
        let mut read = self.read_pages()?;
        let mut changes = self.template_changes(&wanted.template)?;
        for (name, sheet) in &read.sheets {
            changes.extend(sheet_change(
                sheet,
                &joined(&sheet.settings, &read.own(name), &settings),
            )?);
        }
        read.kept.project = settings;
        self.write_pages(changes, &read.kept)
    }

    /// Changes the settings of one sheet file. Blocks.
    pub fn set_sheet_page(&self, wanted: WantedSheet) -> Result<(), String> {
        if let Some(odd) = wanted.own.iter().find(|f| !FIELDS.contains(&f.as_str())) {
            return Err(format!("A page has no “{odd}”."));
        }
        let mut read = self.read_pages()?;
        let sheet = read
            .sheets
            .get(&wanted.file)
            .ok_or_else(|| format!("The project has no sheet file {}.", wanted.file))?;
        let settings = joined(&wanted.settings, &wanted.own, &read.kept.project).checked()?;
        let changes = Vec::from_iter(sheet_change(sheet, &settings)?);
        read.kept.own.insert(wanted.file, wanted.own);
        read.kept.own.retain(|_, own| !own.is_empty());
        self.write_pages(changes, &read.kept)
    }

    /// Whether a KiCad has the schematic or the project open.
    pub fn is_open_in_kicad(&self) -> bool {
        let known = ["kicad_sch", "kicad_pro"].map(|e| self.dir.join(format!("{}.{e}", self.name)));
        known.iter().any(|f| lock_of(f).exists())
    }

    /// The project's drawing sheet, if it is a file in the project's folder.
    pub(crate) fn drawing_sheet_file(&self) -> Option<PathBuf> {
        let name = self.drawing_sheet().ok()?;
        let relative = Path::new(in_project(&name)?);
        let inside = relative.components().all(|c| matches!(c, Component::Normal(_)));
        let path = self.dir.join(relative);
        let real = path.canonicalize().ok()?;
        (inside && real.is_file() && real.starts_with(&self.dir)).then_some(path)
    }

    fn read_pages(&self) -> Result<Read, String> {
        let root = self.dir.join(format!("{}.kicad_sch", self.name));
        if !root.is_file() {
            return Err("This project has no schematic.".to_owned());
        }
        let found = hierarchy::load(&root).map_err(|e| e.to_string())?;
        let mut sheets = BTreeMap::new();
        for (name, (path, document)) in found.files {
            let failed = |e: String| format!("{}: {e}", path.display());
            let real = path.canonicalize().map_err(|e| failed(e.to_string()))?;
            if !real.starts_with(&self.dir) {
                return Err(failed("this sheet file is outside the project's folder".to_owned()));
            }
            let text = document.text().to_owned();
            let settings = sheet::read(&text).map_err(failed)?.into();
            let path = real;
            sheets.insert(name, SheetFile { path, text, settings });
        }
        let file = self.dir.join(KEPT);
        let kept = match read_text(&file)? {
            Some(text) => Some(serde_json::from_str(&text).map_err(|e| format!("{KEPT} cannot be read: {e}"))?),
            None => None,
        };
        let root = format!("{}.kicad_sch", self.name);
        Ok(Read {
            known: kept.is_some(),
            kept: kept.unwrap_or_else(|| Kept {
                project: sheets[&root].settings.clone(),
                own: BTreeMap::new(),
            }),
            sheets,
        })
    }

    fn settings_file(&self) -> PathBuf {
        self.dir.join(format!("{}.kicad_pro", self.name))
    }

    /// What the project's file names as the schematic's drawing sheet. Empty for KiCad's own.
    fn drawing_sheet(&self) -> Result<String, String> {
        let Some(text) = read_text(&self.settings_file())?.filter(|t| !t.trim().is_empty()) else {
            return Ok(String::new());
        };
        let settings: Value = serde_json::from_str(&text).map_err(|e| self.unreadable(e))?;
        let name = settings["schematic"]["page_layout_descr_file"].as_str();
        Ok(name.unwrap_or_default().to_owned())
    }

    fn unreadable(&self, why: serde_json::Error) -> String {
        format!("The project settings in {}.kicad_pro cannot be read: {why}", self.name)
    }

    fn template_changes(&self, id: &str) -> Result<Vec<Change>, String> {
        let now = self.drawing_sheet()?;
        let (name, content) = match id {
            OTHER => return Ok(vec![]),
            STANDARD => ("", None),
            _ => template(id).map(|(_, file, text)| (*file, Some(*text)))?,
        };
        let mut changes = Vec::new();
        if let Some(text) = content {
            let path = self.dir.join(name);
            // One that is there may have been changed by the user.
            if !path.exists() {
                changes.push(Change {
                    path,
                    before: None,
                    after: text.to_owned(),
                });
            }
        }
        if in_project(&now).unwrap_or(&now) != name {
            let path = self.settings_file();
            let before = read_text(&path)?
                .ok_or_else(|| format!("{}.kicad_pro is missing, which keeps the template.", self.name))?;
            let mut settings: Value = match before.trim() {
                "" => json!({}),
                text => serde_json::from_str(text).map_err(|e| self.unreadable(e))?,
            };
            use_template(&mut settings, name)?;
            changes.push(Change {
                path,
                before: Some(before),
                after: format!("{settings:#}\n"),
            });
        }
        Ok(changes)
    }

    /// Writes all of it or nothing.
    fn write_pages(&self, mut changes: Vec<Change>, kept: &Kept) -> Result<(), String> {
        // A window that shows the schematic holds all its sheets.
        let root = self.dir.join(format!("{}.kicad_sch", self.name));
        let sheets = changes.iter().any(|c| is_sheet(&c.path)).then_some(&root);
        let mut touched = changes.iter().map(|c| &c.path).chain(sheets);
        if let Some(open) = touched.find(|p| lock_of(p).exists()) {
            let name = open.file_name().unwrap_or_default().to_string_lossy();
            return Err(format!(
                "{name} is open in KiCad, which would overwrite this change. Close it there and save again. \
                 If KiCad is not running, delete the file ~{name}.lck beside it."
            ));
        }
        let path = self.dir.join(KEPT);
        let before = read_text(&path)?;
        changes.push(Change {
            path,
            before,
            after: format!("{:#}\n", serde_json::to_value(kept).map_err(|e| e.to_string())?),
        });
        for (at, change) in changes.iter().enumerate() {
            let Err(why) = put(&change.path, &change.after) else {
                continue;
            };
            for done in &changes[..at] {
                let undone = match &done.before {
                    Some(text) => put(&done.path, text),
                    None => std::fs::remove_file(&done.path),
                };
                if let Err(error) = undone {
                    tracing::error!(path = %done.path.display(), %error, "could not be put back");
                }
            }
            return Err(format!("{} could not be written: {why}", change.path.display()));
        }
        Ok(())
    }
}

/// The files of a new project that hold its page settings, by their names. `schematic` and
/// `project` are what KiCad's files hold without them.
pub(crate) fn for_new(
    wanted: Wanted,
    schematic: &mut String,
    project: &mut Value,
) -> Result<Vec<(String, String)>, String> {
    let settings = wanted.settings.checked()?;
    *schematic = sheet::write(schematic, &settings.for_kicad())?;
    let kept = Kept {
        project: settings,
        own: BTreeMap::new(),
    };
    let kept = serde_json::to_value(kept).map_err(|e| e.to_string())?;
    let mut files = vec![(KEPT.to_owned(), format!("{kept:#}\n"))];
    if wanted.template != STANDARD {
        let (_, name, text) = template(&wanted.template)?;
        use_template(project, name)?;
        files.push(((*name).to_owned(), (*text).to_owned()));
    }
    Ok(files)
}

fn template(id: &str) -> Result<&'static Template, String> {
    let mut all = TEMPLATES.iter();
    all.find(|t| t.0 == id)
        .ok_or_else(|| format!("There is no template “{id}”."))
}

fn use_template(project: &mut Value, name: &str) -> Result<(), String> {
    let schematic = project
        .as_object_mut()
        .map(|p| p.entry("schematic").or_insert_with(|| json!({})));
    let schematic = schematic.and_then(Value::as_object_mut);
    let schematic = schematic.ok_or("The project settings are not as KiCad writes them.")?;
    schematic.insert("page_layout_descr_file".to_owned(), json!(name));
    Ok(())
}

/// The name of a drawing sheet relative to the project's folder, unless it is somewhere else.
fn in_project(name: &str) -> Option<&str> {
    let name = name.strip_prefix("${KIPRJMOD}/").unwrap_or(name);
    let elsewhere = name.is_empty() || name.contains("${") || name.contains("://") || Path::new(name).is_absolute();
    (!elsewhere).then_some(name)
}

fn is_sheet(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "kicad_sch")
}

/// KiCad has this file beside each one that a window of it shows.
pub(crate) fn lock_of(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("~{name}.lck"))
}

fn sheet_change(sheet: &SheetFile, settings: &PageSettings) -> Result<Option<Change>, String> {
    let (now, then) = (sheet.settings.for_kicad(), settings.for_kicad());
    if now.same_as(&then) {
        return Ok(None);
    }
    let failed = |e: String| format!("{}: {e}", sheet.path.display());
    let after = sheet::write(&sheet.text, &then).map_err(failed)?;
    if !sheet::read(&after).map_err(failed)?.same_as(&then) {
        return Err(failed("the page settings did not come out as asked".to_owned()));
    }
    Ok(Some(Change {
        path: sheet.path.clone(),
        before: Some(sheet.text.clone()),
        after,
    }))
}

/// `None` if there is no such file.
fn read_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Moves a file into place whole, because KiCad or Tamra may be reading the old one.
fn put(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut new = tempfile::Builder::new().prefix(".tamra-").tempfile_in(dir)?;
    new.write_all(text.as_bytes())?;
    new.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A temporary file is for the user alone, which a design need not be.
        let mode = std::fs::metadata(path).map_or(0o644, |m| m.permissions().mode());
        new.as_file().set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    new.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn mixer() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer");
        for file in fs::read_dir(from).unwrap().flatten() {
            fs::copy(file.path(), dir.path().join(file.file_name())).unwrap();
        }
        let project = Project::locate(dir.path()).unwrap();
        (dir, project)
    }

    fn page(size: &str, title: &str) -> PageSettings {
        PageSettings {
            title: title.to_owned(),
            company: "Copper".to_owned(),
            ..PageSettings::from(sheet::read(&format!("(kicad_sch (paper \"{size}\"))")).unwrap())
        }
    }

    fn wanted(settings: PageSettings, template: &str) -> Wanted {
        let template = template.to_owned();
        Wanted { settings, template }
    }

    const ROOT: &str = "mixer.kicad_sch";
    const SUB: &str = "channel.kicad_sch";

    fn own(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn the_projects_settings_reach_every_sheet_but_not_what_it_has_for_itself() {
        let (dir, project) = mixer();
        project.set_pages(wanted(page("A3", "Mixer"), "compact")).unwrap();
        let pages = project.pages().unwrap();
        assert_eq!(pages.template, "compact");
        for file in [ROOT, SUB] {
            assert_eq!(pages.sheets[file].settings, page("A3", "Mixer"));
            assert!(pages.sheets[file].own.is_empty() && !pages.sheets[file].behind);
        }
        assert!(project.drawing_sheet_file().unwrap().is_file());
        assert!(project.load(&Default::default()).unwrap().sheets.unwrap().is_ok());

        // A4 is chosen here, though it is also what a new sheet has.
        let sheet = WantedSheet {
            file: SUB.to_owned(),
            settings: page("A4", "ignored"),
            own: own(&["paper"]),
        };
        project.set_sheet_page(sheet).unwrap();
        project.set_pages(wanted(page("A2", "Mixer 2"), "standard")).unwrap();
        let pages = project.pages().unwrap();
        assert_eq!(
            (pages.template.as_str(), pages.sheets[ROOT].settings.paper.size.as_str()),
            ("standard", "A2")
        );
        assert_eq!(pages.sheets[SUB].settings, page("A4", "Mixer 2"));
        assert_eq!(pages.sheets[SUB].own, own(&["paper"]));
        assert!(dir.path().join("page-compact.kicad_wks").exists());
    }

    #[test]
    fn what_was_set_in_kicad_stays() {
        let (dir, project) = mixer();
        let set = |file: &str, settings: PageSettings| {
            let path = dir.path().join(file);
            let text = sheet::write(&fs::read_to_string(&path).unwrap(), &settings.for_kicad()).unwrap();
            fs::write(path, text).unwrap();
        };
        // Before the project has settings, those of the first sheet are taken for it.
        set(ROOT, page("A3", "Mixer"));
        set(SUB, page("A4", "Channel"));
        let pages = project.pages().unwrap();
        assert_eq!(pages.project, page("A3", "Mixer"));
        assert_eq!(pages.sheets[SUB].own, own(&["paper", "title"]));
        project
            .set_pages(wanted(
                PageSettings {
                    revision: "B".into(),
                    ..page("A3", "Mixer")
                },
                "other",
            ))
            .unwrap();
        let sub = &project.pages().unwrap().sheets[SUB];
        assert_eq!(
            (sub.settings.title.as_str(), sub.settings.revision.as_str()),
            ("Channel", "B")
        );

        // A sheet as KiCad makes it only waits for the project's.
        let empty = PageSettings {
            title: String::new(),
            company: String::new(),
            ..page("A4", "")
        };
        set(SUB, empty);
        let sub = &project.pages().unwrap().sheets[SUB];
        assert!(sub.behind && sub.own.is_empty(), "{sub:?}");
    }

    #[test]
    fn nothing_is_written_when_something_is_wrong() {
        let (dir, project) = mixer();
        let all = || {
            let files = fs::read_dir(dir.path()).unwrap().flatten().map(|f| f.path());
            files
                .map(|p| (fs::read(&p).unwrap_or_default(), p))
                .collect::<BTreeSet<_>>()
        };
        let custom = |mm| {
            let mut settings = page("A4", "");
            settings.paper = Paper {
                size: CUSTOM.into(),
                portrait: true,
                width_mm: Some(mm),
                height_mm: Some(100.0),
            };
            settings
        };
        let before = all();
        for bad in [
            page("A9", ""),
            page("A4", "two\nlines"),
            page("A4", &"x".repeat(501)),
            custom(10.0),
            custom(f64::NAN),
        ] {
            assert!(project.set_pages(wanted(bad, "standard")).is_err());
        }
        assert!(project.set_pages(wanted(page("A4", ""), "nice")).is_err());
        let sheet = |file: &str, own| WantedSheet {
            file: file.into(),
            settings: page("A4", ""),
            own,
        };
        assert!(project.set_sheet_page(sheet("../mixer.kicad_sch", own(&[]))).is_err());
        assert!(project.set_sheet_page(sheet(SUB, own(&["comment10"]))).is_err());
        assert_eq!(before, all());

        let lock = dir.path().join("~mixer.kicad_sch.lck");
        fs::write(&lock, "").unwrap();
        let before = all();
        let why = project.set_pages(wanted(page("A3", ""), "frame")).unwrap_err();
        assert!(why.contains("open in KiCad"), "{why}");
        assert_eq!(before, all());
        fs::remove_file(lock).unwrap();
        project.set_pages(wanted(custom(200.0), "frame")).unwrap();
        let paper = project.pages().unwrap().project.paper;
        assert_eq!((paper.portrait, paper.width_mm), (false, Some(200.0)));
    }

    #[test]
    fn another_template_stays_until_one_is_chosen() {
        let (dir, project) = mixer();
        let file = dir.path().join("mixer.kicad_pro");
        let text =
            r#"{"board": {"x": 0.1}, "schematic": {"page_layout_descr_file": "${KIPRJMOD}/our.kicad_wks", "y": 1}}"#;
        fs::write(&file, text).unwrap();
        assert_eq!(project.drawing_sheet_file(), None);
        fs::write(dir.path().join("our.kicad_wks"), "(kicad_wks)").unwrap();
        assert!(project.drawing_sheet_file().is_some());
        assert_eq!(
            project.pages().unwrap().other_template.as_deref(),
            Some("${KIPRJMOD}/our.kicad_wks")
        );
        project.set_pages(wanted(page("A4", ""), "other")).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        project.set_pages(wanted(page("A4", ""), "blank")).unwrap();
        let now: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let schematic = json!({ "page_layout_descr_file": "page-blank.kicad_wks", "y": 1 });
        assert_eq!(now, json!({ "board": { "x": 0.1 }, "schematic": schematic }));
        for outside in ["../a.kicad_wks", "/etc/passwd", "kicad-embed://a.kicad_wks"] {
            fs::write(
                &file,
                json!({ "schematic": { "page_layout_descr_file": outside } }).to_string(),
            )
            .unwrap();
            assert_eq!(project.drawing_sheet_file(), None);
        }
    }
}
