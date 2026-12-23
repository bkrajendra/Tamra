// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding a project's files and reading what they hold.

use std::path::{Path, PathBuf};

use kicad_sexpr::hierarchy;
use tamra_core::model::{LayerView, SheetView};
use tamra_core::{Snapshot, SnapshotError, SourceFile};

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{0} is not a KiCad project folder, .kicad_pro, .kicad_sch, or .kicad_pcb file")]
    NotAProject(PathBuf),
    #[error("{dir} holds several projects; open one of them: {names}")]
    Several { dir: PathBuf, names: String },
    #[error("{0} has neither a schematic nor a board")]
    Empty(PathBuf),
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
}

/// Where a project's files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub dir: PathBuf,
    /// The file name shared by the project's own files, without an extension.
    pub name: String,
}

/// A project read from one snapshot.
#[derive(Debug)]
pub struct Loaded {
    pub name: String,
    pub snapshot: Snapshot,
    /// `None` when the project has no schematic; an error when it could not be read.
    pub sheets: Option<Result<Vec<SheetView>, String>>,
    pub layers: Option<Result<Vec<LayerView>, String>>,
}

impl Loaded {
    pub fn schematic_path(&self) -> PathBuf {
        self.snapshot.dir().join(format!("{}.kicad_sch", self.name))
    }

    pub fn board_path(&self) -> PathBuf {
        self.snapshot.dir().join(format!("{}.kicad_pcb", self.name))
    }
}

impl Project {
    /// Finds the project that `input` (a folder or one of the project's files) belongs to.
    pub fn locate(input: &Path) -> Result<Self, OpenError> {
        let path = input.canonicalize().map_err(|source| OpenError::Io {
            path: input.to_owned(),
            source,
        })?;
        let file = if path.is_dir() { project_file(&path)? } else { path };
        let known = ["kicad_pro", "kicad_sch", "kicad_pcb"];
        let extension = file.extension().and_then(|e| e.to_str()).unwrap_or_default();
        match (file.parent(), file.file_stem().and_then(|s| s.to_str())) {
            (Some(dir), Some(name)) if known.contains(&extension) => Ok(Self {
                dir: dir.to_owned(),
                name: name.to_owned(),
            }),
            _ => Err(OpenError::NotAProject(file)),
        }
    }

    fn file(&self, extension: &str) -> Option<PathBuf> {
        let path = self.dir.join(format!("{}.{extension}", self.name));
        path.is_file().then_some(path)
    }

    /// Copies the project and reads the copy. Blocks.
    pub fn load(&self) -> Result<Loaded, OpenError> {
        let schematic = self.file("kicad_sch");
        let board = self.file("kicad_pcb");
        if schematic.is_none() && board.is_none() {
            return Err(OpenError::Empty(self.dir.join(&self.name)));
        }
        let mut files: Vec<PathBuf> = ["kicad_pro", "kicad_dru", "kicad_pcb"]
            .iter()
            .filter_map(|e| self.file(e))
            .collect();
        // Only the list of sheet files comes from the source; what they hold is read from the copy.
        let mut sheet_error = None;
        if let Some(root) = &schematic {
            match self.sheet_files(root) {
                Ok(sheets) => files.extend(sheets),
                Err(why) => sheet_error = Some(why),
            }
        }
        let sources: Vec<SourceFile> = files
            .into_iter()
            .map(|path| SourceFile {
                relative: path.strip_prefix(&self.dir).unwrap_or(&path).to_owned(),
                path,
            })
            .collect();
        let snapshot = Snapshot::capture(&sources)?;

        let copy = |path: &Path| snapshot.dir().join(path.file_name().unwrap_or_default());
        let sheets = schematic.map(|root| match sheet_error {
            Some(why) => Err(why),
            None => read_sheets(&copy(&root)),
        });
        let layers = board.map(|path| read_layers(&copy(&path)));
        Ok(Loaded {
            name: self.name.clone(),
            snapshot,
            sheets,
            layers,
        })
    }

    fn sheet_files(&self, root: &Path) -> Result<Vec<PathBuf>, String> {
        let project = hierarchy::load(root).map_err(|e| e.to_string())?;
        project
            .files
            .values()
            .map(|(path, _)| {
                // Follows links, so a sheet cannot pull in a file from outside the project.
                let real = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
                if real.starts_with(&self.dir) {
                    Ok(real)
                } else {
                    Err(format!(
                        "the sheet file {} is outside the project's folder, which Tamra cannot show yet",
                        path.display()
                    ))
                }
            })
            .collect()
    }
}

fn project_file(dir: &Path) -> Result<PathBuf, OpenError> {
    let io = |source| OpenError::Io {
        path: dir.to_owned(),
        source,
    };
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|e| e == "kicad_pro") {
            found.push(path);
        }
    }
    found.sort();
    match found.len() {
        0 => Err(OpenError::NotAProject(dir.to_owned())),
        1 => Ok(found.remove(0)),
        _ => Err(OpenError::Several {
            dir: dir.to_owned(),
            names: found
                .iter()
                .filter_map(|p| p.file_name()?.to_str())
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

fn read_sheets(root: &Path) -> Result<Vec<SheetView>, String> {
    let project = hierarchy::load(root).map_err(|e| e.to_string())?;
    Ok(project
        .tree
        .instances()
        .into_iter()
        .map(|s| SheetView {
            id: s.uuid_path(),
            name: s.name.clone(),
            path: s.path.clone(),
            file: s.file.clone(),
            page: s.page.clone(),
            depth: s.ids.len().saturating_sub(1),
            asset: None,
        })
        .collect())
}

fn read_layers(board: &Path) -> Result<Vec<LayerView>, String> {
    let text = std::fs::read_to_string(board).map_err(|e| e.to_string())?;
    let root = kicad_sexpr::parse(&text).map_err(|e| e.to_string())?;
    if root.head() != Some("kicad_pcb") {
        return Err("this is not a KiCad board file".into());
    }
    // (layers (0 "F.Cu" signal) (5 "F.SilkS" user "F.Silkscreen") …)
    let layers: Vec<LayerView> = root
        .child("layers")
        .map(|l| l.items())
        .unwrap_or_default()
        .iter()
        .filter(|l| l.is_list())
        .filter_map(|l| {
            let id = l.items().get(1)?.text()?.to_owned();
            Some(LayerView {
                name: l.items().get(3).and_then(|n| n.text()).unwrap_or(&id).to_owned(),
                copper: id.ends_with(".Cu"),
                id,
                asset: None,
            })
        })
        .collect();
    if layers.is_empty() {
        return Err("the board file lists no layers".into());
    }
    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer")
    }

    #[test]
    fn opens_a_project_by_folder_or_any_of_its_files() {
        let by_folder = Project::locate(&fixture()).unwrap();
        assert_eq!(by_folder.name, "mixer");
        for file in ["mixer.kicad_pro", "mixer.kicad_sch", "mixer.kicad_pcb"] {
            assert_eq!(Project::locate(&fixture().join(file)).unwrap(), by_folder);
        }
    }

    #[test]
    fn refuses_what_is_not_a_project() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(Project::locate(dir.path()), Err(OpenError::NotAProject(_))));
        for name in ["a.kicad_pro", "b.kicad_pro"] {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        let error = Project::locate(dir.path()).unwrap_err().to_string();
        assert!(error.contains("a.kicad_pro, b.kicad_pro"), "{error}");
        assert!(matches!(
            Project::locate(&dir.path().join("a.kicad_pro")).unwrap().load(),
            Err(OpenError::Empty(_))
        ));
    }

    #[test]
    fn reads_every_sheet_instance_and_layer() {
        let loaded = Project::locate(&fixture()).unwrap().load().unwrap();
        let sheets = loaded.sheets.unwrap().unwrap();
        let rows: Vec<_> = sheets
            .iter()
            .map(|s| (s.path.as_str(), s.page.as_str(), s.depth))
            .collect();
        assert_eq!(rows, [("/", "1", 0), ("/CH1/", "2", 1), ("/CH2/", "3", 1)]);
        assert_eq!(sheets[1].file, sheets[2].file);

        let layers = loaded.layers.unwrap().unwrap();
        assert!(layers[0].copper && layers[0].id == "F.Cu");
        let silk = layers.iter().find(|l| l.id == "F.SilkS").unwrap();
        assert_eq!((silk.name.as_str(), silk.copper), ("F.Silkscreen", false));
    }

    #[test]
    fn a_missing_sheet_does_not_hide_the_board() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["mixer.kicad_pro", "mixer.kicad_sch", "mixer.kicad_pcb"] {
            std::fs::copy(fixture().join(file), dir.path().join(file)).unwrap();
        }
        let loaded = Project::locate(dir.path()).unwrap().load().unwrap();
        assert!(loaded.sheets.unwrap().unwrap_err().contains("channel.kicad_sch"));
        assert!(loaded.layers.unwrap().is_ok());
    }
}
