// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding a project's files and reading what they hold.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kicad_sexpr::{hierarchy, Document};
use tamra_core::details::{BoardDetails, Details, Part, SchematicDetails, SheetDetails};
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

/// Documents as a design tool has them open, used in place of the project's own files.
#[derive(Debug, Clone, Default)]
pub struct Unsaved {
    /// The root sheet.
    pub schematic: Option<Arc<str>>,
    pub board: Option<Arc<str>>,
}

/// What was read from one document.
#[derive(Debug, Clone)]
pub struct Contents<T> {
    /// Its sheets or layers.
    pub items: Vec<T>,
    /// `None` when only the drawings can be shown.
    pub details: Option<Details>,
}

/// A project read from one snapshot.
#[derive(Debug)]
pub struct Loaded {
    pub name: String,
    pub snapshot: Snapshot,
    /// `None` when the project has no schematic; an error when it could not be read.
    pub sheets: Option<Result<Contents<SheetView>, String>>,
    pub layers: Option<Result<Contents<LayerView>, String>>,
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

    fn path(&self, extension: &str) -> PathBuf {
        self.dir.join(format!("{}.{extension}", self.name))
    }

    fn file(&self, extension: &str) -> Option<PathBuf> {
        Some(self.path(extension)).filter(|p| p.is_file())
    }

    /// Copies the project and reads the copy. Blocks.
    pub fn load(&self, unsaved: &Unsaved) -> Result<Loaded, OpenError> {
        let document = |extension: &str, unsaved: &Option<Arc<str>>| match unsaved {
            Some(_) => Some(self.path(extension)),
            None => self.file(extension),
        };
        let schematic = document("kicad_sch", &unsaved.schematic);
        let board = document("kicad_pcb", &unsaved.board);
        if schematic.is_none() && board.is_none() {
            return Err(OpenError::Empty(self.dir.join(&self.name)));
        }
        let mut files: BTreeSet<PathBuf> = ["kicad_pro", "kicad_dru"].iter().filter_map(|e| self.file(e)).collect();
        files.extend(board.clone());
        // Only the list of sheet files comes from the source; what they hold is read from the copy.
        let mut sheet_error = None;
        if let Some(root) = &schematic {
            match self.sheet_files(root, unsaved.schematic.as_deref()) {
                Ok(sheets) => files.extend(sheets),
                Err(why) => sheet_error = Some(why),
            }
        }
        let sources: Vec<SourceFile> = files
            .into_iter()
            .map(|path| SourceFile {
                relative: path.strip_prefix(&self.dir).unwrap_or(&path).to_owned(),
                content: if Some(&path) == schematic.as_ref() {
                    unsaved.schematic.clone()
                } else if Some(&path) == board.as_ref() {
                    unsaved.board.clone()
                } else {
                    None
                },
                path,
            })
            .collect();
        let snapshot = Snapshot::capture(&sources)?;

        let copy = |path: &Path| snapshot.dir().join(path.file_name().unwrap_or_default());
        // The other files are only shown when they parse, which a half-written one does not.
        let settings = check_settings(&snapshot.dir().join(format!("{}.kicad_pro", self.name)));
        let sheets = schematic.map(|root| match sheet_error {
            Some(why) => Err(why),
            None => settings.clone().and_then(|()| read_sheets(&copy(&root))),
        });
        let layers = board.map(|path| settings.and_then(|()| read_board(&copy(&path))));
        Ok(Loaded {
            name: self.name.clone(),
            snapshot,
            sheets,
            layers,
        })
    }

    /// Every sheet file of the schematic. `unsaved` is the root sheet's content, if not the file's.
    fn sheet_files(&self, root: &Path, unsaved: Option<&str>) -> Result<BTreeSet<PathBuf>, String> {
        let below = |sheet: &Path| -> Result<Vec<PathBuf>, String> {
            let project = hierarchy::load(sheet).map_err(|e| e.to_string())?;
            Ok(project.files.into_values().map(|(path, _)| path).collect())
        };
        let mut found = BTreeSet::from([root.to_owned()]);
        let paths = match unsaved {
            None => below(root)?,
            Some(text) => {
                let document = Document::parse(text.to_owned()).map_err(|e| e.to_string())?;
                let mut paths = Vec::new();
                for sheet in document.sheet_symbols(None) {
                    paths.extend(below(&self.dir.join(&sheet.file))?);
                }
                paths
            }
        };
        for path in paths {
            // Follows links, so a sheet cannot pull in a file from outside the project.
            let real = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
            if !real.starts_with(&self.dir) {
                return Err(format!(
                    "the sheet file {} is outside the project's folder, which Tamra cannot show yet",
                    path.display()
                ));
            }
            found.insert(real);
        }
        Ok(found)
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

/// Refuses project settings that end too early. A project without the file, or with an empty one, is
/// drawn with KiCad's defaults.
fn check_settings(path: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read(path) else { return Ok(()) };
    if text.is_empty() {
        return Ok(());
    }
    serde_json::from_slice::<serde::de::IgnoredAny>(&text)
        .map(|_| ())
        .map_err(|e| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("the project settings in {name} cannot be read: {e}")
        })
}

fn read_sheets(root: &Path) -> Result<Contents<SheetView>, String> {
    let project = hierarchy::load(root).map_err(|e| e.to_string())?;
    let items = project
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
        .collect();
    Ok(Contents {
        items,
        details: Some(Details::Schematic(schematic_details(&project))),
    })
}

fn schematic_details(project: &hierarchy::ProjectSheets) -> SchematicDetails {
    let instances = project.tree.instances();
    let designs: Vec<_> = instances
        .iter()
        .filter_map(|i| Some((i.uuid_path(), &i.file, project.design(i)?)))
        .collect();
    // A unit number says something only for a part that is drawn in several.
    let in_units: BTreeSet<String> = designs
        .iter()
        .flat_map(|(_, _, d)| &d.symbols)
        .filter(|s| s.unit > 1)
        .map(|s| s.reference.clone())
        .collect();
    let sheets = designs.into_iter().map(|(id, file, design)| {
        let mut sheet = project.files.get(file).map(|(path, _)| page(path)).unwrap_or_default();
        sheet.parts = design
            .symbols
            .into_iter()
            // Power symbols and flags are not parts.
            .filter(|s| !s.reference.starts_with('#'))
            .map(|s| Part {
                unit: in_units.contains(&s.reference).then_some(s.unit),
                fields: other_fields(s.properties),
                id: s.id,
                reference: s.reference,
                value: s.value,
                library: s.library_id,
                layer: None,
                at_mm: [s.position.x.to_mm(), s.position.y.to_mm()],
                rotation_deg: s.orientation.rotation_deg.into(),
                not_fitted: s.dnp,
            })
            .collect();
        sort(&mut sheet.parts);
        (id, sheet)
    });
    SchematicDetails {
        sheets: sheets.collect(),
    }
}

/// The page and title block of a sheet file.
fn page(sheet: &Path) -> SheetDetails {
    let text = std::fs::read_to_string(sheet).unwrap_or_default();
    let Ok(settings) = kicad_sexpr::sheet::read(&text) else {
        return SheetDetails::default();
    };
    let (page, block) = (settings.page, settings.title_block);
    let paper = match (page.width_mm, page.height_mm) {
        (Some(width), Some(height)) => format!("{width} × {height} mm"),
        _ if page.portrait => format!("{} portrait", page.size),
        _ => format!("{} landscape", page.size),
    };
    SheetDetails {
        paper,
        title: block.title,
        date: block.date,
        revision: block.revision,
        company: block.company,
        comments: block.comments.into_values().filter(|c| !c.is_empty()).collect(),
        parts: vec![],
    }
}

/// The fields that have no place of their own in [`Part`].
fn other_fields(mut fields: BTreeMap<String, String>) -> BTreeMap<String, String> {
    fields.retain(|name, text| !text.trim().is_empty() && text != "~" && name != "Reference" && name != "Value");
    fields
}

/// By reference as people count: R2 before R10.
fn sort(parts: &mut [Part]) {
    parts.sort_by_cached_key(|p| {
        let name = p.reference.trim_end_matches(|c: char| c.is_ascii_digit());
        let number: u64 = p.reference[name.len()..].parse().unwrap_or(0);
        (name.to_owned(), number, p.unit)
    });
}

fn board_details(text: &str, root: &kicad_sexpr::Node) -> Option<Details> {
    let board = kicad_sexpr::pcb::read_board(text)
        .inspect_err(|error| tracing::warn!(%error, "could not read what the board holds"))
        .ok()?;
    let mut fields: BTreeMap<&str, BTreeMap<String, String>> = root
        .children("footprint")
        .filter_map(|f| {
            let of = |p: &kicad_sexpr::Node| Some((p.arg_text(0)?.to_owned(), p.arg_text(1)?.to_owned()));
            Some((f.child_text("uuid")?, f.children("property").filter_map(of).collect()))
        })
        .collect();
    let mut parts: Vec<Part> = board
        .footprints
        .into_iter()
        .map(|f| Part {
            fields: other_fields(fields.remove(f.id.as_str()).unwrap_or_default()),
            id: f.id,
            reference: f.reference,
            value: f.value,
            unit: None,
            library: f.lib_id,
            layer: Some(f.layer),
            at_mm: [f.position.x.to_mm(), f.position.y.to_mm()],
            rotation_deg: f.rotation_deg,
            not_fitted: f.dnp,
        })
        .collect();
    sort(&mut parts);
    Some(Details::Board(BoardDetails {
        size_mm: board
            .outline
            .map(|o| [(o.max.x - o.min.x).to_mm(), (o.max.y - o.min.y).to_mm()]),
        thickness_mm: root.child("general").and_then(|g| g.child_f64("thickness")),
        copper_layers: board.copper_layers.len(),
        nets: board.nets.len(),
        tracks: board.tracks.len(),
        vias: board.vias.len(),
        zones: board.zones.len(),
        parts,
    }))
}

fn read_board(board: &Path) -> Result<Contents<LayerView>, String> {
    let text = std::fs::read_to_string(board).map_err(|e| e.to_string())?;
    let root = kicad_sexpr::parse(&text).map_err(|e| format!("the board file is damaged or not whole: {e}"))?;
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
    Ok(Contents {
        items: layers,
        details: board_details(&text, &root),
    })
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
            Project::locate(&dir.path().join("a.kicad_pro"))
                .unwrap()
                .load(&Unsaved::default()),
            Err(OpenError::Empty(_))
        ));
    }

    #[test]
    fn reads_every_sheet_instance_and_layer() {
        let loaded = Project::locate(&fixture()).unwrap().load(&Unsaved::default()).unwrap();
        let sheets = loaded.sheets.unwrap().unwrap().items;
        let rows: Vec<_> = sheets
            .iter()
            .map(|s| (s.path.as_str(), s.page.as_str(), s.depth))
            .collect();
        assert_eq!(rows, [("/", "1", 0), ("/CH1/", "2", 1), ("/CH2/", "3", 1)]);
        assert_eq!(sheets[1].file, sheets[2].file);

        let layers = loaded.layers.unwrap().unwrap().items;
        assert!(layers[0].copper && layers[0].id == "F.Cu");
        let silk = layers.iter().find(|l| l.id == "F.SilkS").unwrap();
        assert_eq!((silk.name.as_str(), silk.copper), ("F.Silkscreen", false));
    }

    #[test]
    fn unsaved_documents_replace_the_files() {
        let root = std::fs::read_to_string(fixture().join("mixer.kicad_sch")).unwrap();
        let board = std::fs::read_to_string(fixture().join("mixer.kicad_pcb")).unwrap();
        let unsaved = Unsaved {
            schematic: Some(root.replace("CH2", "Return").into()),
            board: Some(board.replace("F.Silkscreen", "Legend").into()),
        };
        let loaded = Project::locate(&fixture()).unwrap().load(&unsaved).unwrap();
        let names: Vec<_> = loaded
            .sheets
            .unwrap()
            .unwrap()
            .items
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(names, ["mixer", "CH1", "Return"]);
        assert!(loaded.layers.unwrap().unwrap().items.iter().any(|l| l.name == "Legend"));
        assert!(loaded.snapshot.dir().join("channel.kicad_sch").is_file());
    }

    #[test]
    fn reads_what_sheets_and_the_board_hold() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "mixer.kicad_pro",
            "mixer.kicad_sch",
            "channel.kicad_sch",
            "mixer.kicad_pcb",
        ] {
            std::fs::copy(fixture().join(file), dir.path().join(file)).unwrap();
        }
        let edit = |file: &str, from: &str, to: &str| {
            let path = dir.path().join(file);
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains(from));
            std::fs::write(path, text.replacen(from, to, 1)).unwrap();
        };
        let root = "/0a8e4a52-6c1f-4f0e-9d55-0f3b8a0c1d01";
        let symbol = |n: u32, first: &str, second: &str| {
            format!(
                r#"(symbol (lib_id "Device:R") (at 50 60 90) (unit 1) (dnp yes) (uuid "s{n}")
                (property "Reference" "{first}" (at 0 0 0)) (property "Value" "10k" (at 0 0 0))
                (property "Datasheet" "~" (at 0 0 0)) (property "MPN" "RC0603" (at 0 0 0))
                (instances (project "mixer"
                (path "{root}/0a8e4a52-6c1f-4f0e-9d55-0f3b8a0c1d02" (reference "{first}") (unit 1))
                (path "{root}/0a8e4a52-6c1f-4f0e-9d55-0f3b8a0c1d03" (reference "{second}") (unit 1)))))"#
            )
        };
        let symbols = [
            symbol(1, "R10", "R20"),
            symbol(2, "R2", "R3"),
            symbol(3, "#PWR1", "#PWR2"),
        ]
        .concat();
        edit("channel.kicad_sch", "(wire", &format!("{symbols}\n(wire"));
        edit(
            "channel.kicad_sch",
            r#"(paper "A4")"#,
            r#"(paper "A4" portrait) (title_block (title "Channel") (rev "B") (comment 1 "Draft"))"#,
        );
        edit(
            "mixer.kicad_pcb",
            "(segment",
            r#"(footprint "Resistor_SMD:R_0603" (layer "B.Cu") (uuid "f1") (at 110 90 45)
            (property "Reference" "R2" (at 0 0 0)) (property "Value" "10k" (at 0 0 0)) (property "MPN" "RC0603" (at 0 0 0)))
            (segment"#,
        );
        let loaded = Project::locate(dir.path()).unwrap().load(&Unsaved::default()).unwrap();

        let sheets = loaded.sheets.unwrap().unwrap();
        let Some(Details::Schematic(schematic)) = sheets.details else {
            panic!()
        };
        let of = |i: usize| &schematic.sheets[&sheets.items[i].id];
        assert_eq!((of(0).paper.as_str(), of(0).parts.len()), ("A4 landscape", 0));
        let sheet = of(1);
        assert_eq!(
            (
                sheet.paper.as_str(),
                sheet.title.as_str(),
                sheet.revision.as_str(),
                &sheet.comments[..]
            ),
            ("A4 portrait", "Channel", "B", &["Draft".to_owned()][..])
        );
        let names = |i: usize| of(i).parts.iter().map(|p| p.reference.as_str()).collect::<Vec<_>>();
        assert_eq!((names(1), names(2)), (vec!["R2", "R10"], vec!["R3", "R20"]));
        let part = &sheet.parts[0];
        assert_eq!((part.at_mm, part.unit, part.not_fitted), ([50.0, 60.0], None, true));
        assert_eq!(part.fields, BTreeMap::from([("MPN".to_owned(), "RC0603".to_owned())]));

        let Some(Details::Board(board)) = loaded.layers.unwrap().unwrap().details else {
            panic!()
        };
        assert_eq!((board.size_mm, board.thickness_mm), (Some([40.0, 30.0]), Some(1.6)));
        assert_eq!((board.copper_layers, board.tracks, board.vias), (2, 2, 0));
        let part = &board.parts[0];
        assert_eq!((part.reference.as_str(), part.layer.as_deref()), ("R2", Some("B.Cu")));
        assert_eq!((part.at_mm, part.rotation_deg), ([110.0, 90.0], 45.0));
        assert_eq!(part.fields, sheet.parts[0].fields);
    }

    #[test]
    fn a_missing_sheet_does_not_hide_the_board() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["mixer.kicad_pro", "mixer.kicad_sch", "mixer.kicad_pcb"] {
            std::fs::copy(fixture().join(file), dir.path().join(file)).unwrap();
        }
        let loaded = Project::locate(dir.path()).unwrap().load(&Unsaved::default()).unwrap();
        assert!(loaded.sheets.unwrap().unwrap_err().contains("channel.kicad_sch"));
        assert!(loaded.layers.unwrap().is_ok());
    }
}
