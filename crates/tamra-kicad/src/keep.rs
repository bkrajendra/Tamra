// SPDX-License-Identifier: GPL-3.0-or-later
//! Which files make up a design, so that it can be brought back later.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tamra_core::SourceFile;

use crate::project::LIBRARY_TABLES;
use crate::{pages, Project, Unsaved};

/// How far below the project's folder sheets are looked for when the schematic does not name them.
const DEEPEST: u32 = 6;

/// The files of a design as they are, unlike the copy that [`Project::load`] makes for KiCad.
#[derive(Debug, Default)]
pub struct Kept {
    pub files: Vec<SourceFile>,
    /// What belongs to the design and is not among the files, in words for the user.
    pub gaps: Vec<String>,
    /// Other files of KiCad below the project's folder, relative to it.
    pub others: Vec<PathBuf>,
}

impl Project {
    /// The files of the design. `also` names more of them, relative to the project's folder. Blocks.
    pub fn kept_files(&self, unsaved: &Unsaved, also: &[&str]) -> Kept {
        let mut gaps = Vec::new();
        let schematic = self.path("kicad_sch");
        let board = self.path("kicad_pcb");
        let mut found = BTreeSet::new();
        found.extend(["kicad_pro", "kicad_dru"].iter().filter_map(|e| self.file(e)));
        found.extend(self.drawing_sheet_file());
        if unsaved.board.is_some() || board.is_file() {
            found.insert(board.clone());
        }
        if unsaved.schematic.is_some() || schematic.is_file() {
            found.insert(schematic.clone());
            match self.sheet_files(&schematic, unsaved.schematic.as_deref()) {
                Ok(sheets) => found.extend(sheets),
                // A broken schematic is just when a way back is needed.
                Err(why) => {
                    gaps.push(format!("Not all sheets could be found: {why}"));
                    let sheets = below(&self.dir, DEEPEST).into_iter().filter(|p| has(p, "kicad_sch"));
                    found.extend(sheets);
                }
            }
        }
        for name in LIBRARY_TABLES {
            let table = self.dir.join(name);
            if table.is_file() {
                match libraries(&table) {
                    Ok(names) => names.iter().for_each(|n| self.add_library(n, &mut found, &mut gaps)),
                    Err(why) => gaps.push(format!("{name} could not be read: {why}")),
                }
                found.insert(table);
            }
        }
        found.extend(
            also.iter()
                .chain(&[pages::KEPT])
                .map(|name| self.dir.join(name))
                .filter(|p| p.is_file()),
        );

        let content = |path: &Path| -> Option<Arc<str>> {
            let document = [(&schematic, &unsaved.schematic), (&board, &unsaved.board)];
            document
                .into_iter()
                .find(|(p, _)| *p == path)
                .and_then(|(_, text)| text.clone())
        };
        let mut files = std::collections::BTreeMap::new();
        for path in found {
            let content = content(&path);
            // Follows links, because the file itself is what gets replaced later.
            let real = if content.is_some() {
                Ok(path.clone())
            } else {
                path.canonicalize()
            };
            match real.as_deref().map(|real| real.strip_prefix(&self.dir)) {
                Ok(Ok(relative)) => {
                    let relative = relative.to_owned();
                    files.insert(
                        relative.clone(),
                        SourceFile {
                            path: self.dir.join(&relative),
                            relative,
                            content,
                        },
                    );
                }
                _ => gaps.push(format!("{} is not inside the project's folder", path.display())),
            }
        }
        let all = below(&self.dir, DEEPEST);
        let names = all.iter().filter_map(|path| path.strip_prefix(&self.dir).ok());
        Kept {
            others: names.filter(|n| !files.contains_key(*n)).map(Path::to_owned).collect(),
            files: files.into_values().collect(),
            gaps,
        }
    }

    /// The document that a KiCad has open, if there is one.
    pub fn held_by_kicad(&self) -> Option<String> {
        let names = ["kicad_sch", "kicad_pcb", "kicad_pro"].map(|e| self.path(e));
        let held = names.into_iter().find(|file| pages::lock_of(file).exists())?;
        Some(held.file_name()?.to_string_lossy().into_owned())
    }

    /// Adds a library of the project: a file with symbols, or a folder with footprints.
    fn add_library(&self, name: &str, found: &mut BTreeSet<PathBuf>, gaps: &mut Vec<String>) {
        let Some(relative) = name.strip_prefix("${KIPRJMOD}/") else {
            return;
        };
        let path = self.dir.join(relative);
        if path.is_file() {
            found.insert(path);
        } else if path.is_dir() {
            match std::fs::read_dir(&path) {
                Ok(entries) => found.extend(
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| has(p, "kicad_mod") || has(p, "kicad_sym")),
                ),
                Err(why) => gaps.push(format!("The library {relative} could not be read: {why}")),
            }
        }
    }
}

/// Where the libraries of a table are, as it says it.
fn libraries(table: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(table).map_err(|e| e.to_string())?;
    let table = kicad_sexpr::parse(&text).map_err(|e| e.to_string())?;
    Ok(table
        .children("lib")
        .filter_map(|lib| lib.child_text("uri"))
        .map(str::to_owned)
        .collect())
}

fn has(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e == extension)
}

/// Every file of KiCad in `dir`, except in hidden folders and behind links.
fn below(dir: &Path, deepest: u32) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        let is_kicads = |e: &std::ffi::OsStr| e.to_string_lossy().starts_with("kicad_");
        if kind.is_file() && path.extension().is_some_and(is_kicads) {
            found.push(path);
        } else if kind.is_dir() && deepest > 0 && !entry.file_name().to_string_lossy().starts_with('.') {
            found.extend(below(&path, deepest - 1));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SHEET: &str = r#"(kicad_sch (version 20260306) (generator "eeschema") (uuid "11111111-1111-1111-1111-111111111111") (paper "A4") (lib_symbols))"#;

    fn root(sheet: &str) -> String {
        format!(
            r#"(kicad_sch (version 20260306) (generator "eeschema") (uuid "22222222-2222-2222-2222-222222222222") (paper "A4") (lib_symbols)
  (sheet (at 10 10) (size 20 20) (uuid "33333333-3333-3333-3333-333333333333")
    (property "Sheetname" "Sub" (at 10 9 0)) (property "Sheetfile" "{sheet}" (at 10 31 0))))"#
        )
    }

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let project = Project::locate(&dir.path().join("a.kicad_pro")).unwrap();
        (dir, project)
    }

    fn names(kept: &Kept) -> Vec<String> {
        let name = |f: &SourceFile| f.relative.to_string_lossy().replace('\\', "/");
        kept.files.iter().map(name).collect()
    }

    #[test]
    fn keeps_sub_sheets_local_libraries_and_papers_as_they_are() {
        let table = r#"(sym_lib_table (version 7)
  (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/lib/own.kicad_sym")(options "")(descr ""))
  (lib (name "far")(type "KiCad")(uri "${KICAD10_SYMBOL_DIR}/Device.kicad_sym")(options "")(descr "")))"#;
        let feet = r#"(fp_lib_table (version 7) (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/own.pretty")(options "")(descr "")))"#;
        let (_dir, project) = project(&[
            ("a.kicad_pro", "{}"),
            ("a.kicad_sch", &root("sheets/b.kicad_sch")),
            ("sheets/b.kicad_sch", SHEET),
            ("sheets/unused.kicad_sch", SHEET),
            ("a.kicad_pcb", "(kicad_pcb)"),
            ("sym-lib-table", table),
            ("fp-lib-table", feet),
            ("lib/own.kicad_sym", "(kicad_symbol_lib)"),
            ("own.pretty/R.kicad_mod", "(footprint)"),
            ("own.pretty/notes.txt", ""),
            ("docs/brief.md", "x"),
            ("fab/a.zip", ""),
        ]);
        let kept = project.kept_files(&Unsaved::default(), &["docs/brief.md", "docs/parts.md"]);
        assert_eq!(kept.gaps, [""; 0]);
        let mut found = names(&kept);
        found.sort();
        assert_eq!(
            found,
            [
                "a.kicad_pcb",
                "a.kicad_pro",
                "a.kicad_sch",
                "docs/brief.md",
                "fp-lib-table",
                "lib/own.kicad_sym",
                "own.pretty/R.kicad_mod",
                "sheets/b.kicad_sch",
                "sym-lib-table",
            ]
        );
        assert_eq!(kept.others, [Path::new("sheets").join("unused.kicad_sch")]);
        // The table is the user's, without the paths that KiCad needs in a copy.
        assert!(kept.files.iter().all(|f| f.content.is_none()));
    }

    #[test]
    fn a_broken_schematic_still_has_its_sheets_kept() {
        let (_dir, project) = project(&[
            ("a.kicad_pro", "{}"),
            ("a.kicad_sch", "(kicad_sch (oops"),
            ("sheets/b.kicad_sch", SHEET),
            (".history/old.kicad_sch", SHEET),
        ]);
        let kept = project.kept_files(&Unsaved::default(), &[]);
        assert_eq!(names(&kept), ["a.kicad_pro", "a.kicad_sch", "sheets/b.kicad_sch"]);
        assert_eq!(kept.gaps.len(), 1);
    }

    #[test]
    fn unsaved_documents_are_kept_also_before_their_first_save() {
        let (_dir, project) = project(&[("a.kicad_pro", "{}"), ("a.kicad_pcb", "(kicad_pcb)")]);
        let unsaved = Unsaved {
            schematic: Some(SHEET.into()),
            board: Some("(kicad_pcb (version 1))".into()),
        };
        let kept = project.kept_files(&unsaved, &[]);
        assert_eq!(names(&kept), ["a.kicad_pcb", "a.kicad_pro", "a.kicad_sch"]);
        assert_eq!(kept.files.iter().filter(|f| f.content.is_some()).count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn says_what_a_link_leaves_out() {
        let far = tempfile::tempdir().unwrap();
        fs::write(far.path().join("brief.md"), "x").unwrap();
        let (dir, project) = project(&[("a.kicad_pro", "{}")]);
        std::os::unix::fs::symlink(far.path().join("brief.md"), dir.path().join("brief.md")).unwrap();
        let kept = project.kept_files(&Unsaved::default(), &["brief.md"]);
        assert_eq!((names(&kept).len(), kept.gaps.len()), (1, 1));
    }
}
