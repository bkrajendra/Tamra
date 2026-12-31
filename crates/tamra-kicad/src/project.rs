// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding a project's files and reading what they hold.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kicad_domain::board::{place_point, BoardFootprint};
use kicad_domain::ids::LibraryId;
use kicad_domain::schematic::DesignSymbol;
use kicad_domain::{LibrarySymbol, Point, Rect};
use kicad_sexpr::{hierarchy, Document, Node};
use tamra_core::details::{
    BoardDetails, Details, Fill, Label, Pad, Part, Pin, SchematicDetails, SheetDetails, StackLayer, Track, Via, Wire,
};
use tamra_core::model::{LayerView, SheetView};
use tamra_core::{Snapshot, SnapshotError, SourceFile};

use crate::nets::{unescaped, Joints, Power};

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

pub(crate) const LIBRARY_TABLES: [&str; 2] = ["sym-lib-table", "fp-lib-table"];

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
    /// A schematic's have the number of a group in place of each net, until [`nets::name`] ran.
    ///
    /// [`nets::name`]: crate::nets::name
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
    /// Why a table of the project's libraries is not in the snapshot. Only rule checks need them.
    pub libraries_unread: Option<String>,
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

    pub(crate) fn path(&self, extension: &str) -> PathBuf {
        self.dir.join(format!("{}.{extension}", self.name))
    }

    /// The project's file, or its schematic or board where it has none. It opens the project again.
    pub fn main_file(&self) -> PathBuf {
        let known = ["kicad_pro", "kicad_sch", "kicad_pcb"];
        known
            .iter()
            .find_map(|e| self.file(e))
            .unwrap_or_else(|| self.path("kicad_pro"))
    }

    pub(crate) fn file(&self, extension: &str) -> Option<PathBuf> {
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
        files.extend(self.drawing_sheet_file());
        // Only the list of sheet files comes from the source; what they hold is read from the copy.
        let mut sheet_error = None;
        if let Some(root) = &schematic {
            match self.sheet_files(root, unsaved.schematic.as_deref()) {
                Ok(sheets) => files.extend(sheets),
                Err(why) => sheet_error = Some(why),
            }
        }
        let mut sources: Vec<SourceFile> = files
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
        let mut libraries_unread = None;
        for name in LIBRARY_TABLES {
            match self.library_table(name) {
                Ok(table) => sources.extend(table),
                Err(why) => libraries_unread = Some(format!("{name} could not be read: {why}")),
            }
        }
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
            libraries_unread,
        })
    }

    /// A table of the project's own libraries, which rule checks look things up in. The libraries
    /// stay where they are, so the copy points at the project's folder and not at its own.
    fn library_table(&self, name: &str) -> std::io::Result<Option<SourceFile>> {
        let path = self.dir.join(name);
        let text = match std::fs::read_to_string(&path) {
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            text => text?,
        };
        Ok(Some(SourceFile {
            path,
            relative: name.into(),
            content: Some(text.replace("${KIPRJMOD}", &for_kicad(&self.dir)).into()),
        }))
    }

    /// Every sheet file of the schematic. `unsaved` is the root sheet's content, if not the file's.
    pub(crate) fn sheet_files(&self, root: &Path, unsaved: Option<&str>) -> Result<BTreeSet<PathBuf>, String> {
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
            framed: None,
            view_box: None,
        })
        .collect();
    Ok(Contents {
        items,
        details: Some(Details::Schematic(schematic_details(&project))),
    })
}

/// `net` holds the numbers of [`Joints::group`] until [`crate::nets::name`] replaces them.
fn schematic_details(project: &hierarchy::ProjectSheets) -> SchematicDetails {
    let instances = project.tree.instances();
    let mut joints = Joints::default();
    let mut read = Vec::new();
    for (index, instance) in instances.iter().enumerate() {
        let (Some(design), Some((path, document))) = (project.design(instance), project.files.get(&instance.file))
        else {
            continue;
        };
        let id = instance.uuid_path();
        let symbols = Symbols::of(document);
        let power: Vec<Power> = design.symbols.iter().flat_map(|s| symbols.power(s)).collect();
        joints.add_sheet(index, &design, &power, |symbol| {
            let below = format!("{id}/{symbol}");
            instances.iter().position(|i| i.uuid_path() == below)
        });
        read.push((index, id, page(path), design, symbols, power));
    }
    let sheets = read.into_iter().map(|(index, id, mut sheet, design, symbols, power)| {
        let mut group = |at: Point| Some(joints.group(index, at));
        sheet.wires = design
            .wires
            .iter()
            .map(|w| Wire {
                net: group(w.start),
                ends: [mm(w.start), mm(w.end)],
            })
            .collect();
        let ports = design.global_labels.iter().chain(&design.hier_labels);
        let labels = design.labels.iter().map(|l| (&l.text, l.position));
        sheet.labels = labels
            .chain(ports.map(|l| (&l.text, l.position)))
            .chain(power.iter().map(|p| (&p.name, p.at)))
            .map(|(text, at)| Label {
                net: group(at),
                text: text.clone(),
                at_mm: mm(at),
            })
            .collect();
        // KiCad leaves the first sheet out of the path it records with a footprint.
        let above = id[1..].find('/').map(|i| &id[i + 1..]).unwrap_or_default();
        sheet.parts = design
            .symbols
            .into_iter()
            // Power symbols and flags are not parts.
            .filter(|s| !s.reference.starts_with('#'))
            .map(|s| {
                let mut pins = symbols.pins(&s);
                for (pin, at) in &mut pins {
                    pin.net = group(*at);
                }
                Part {
                    links: vec![format!("{above}/{}", s.id)],
                    outline: symbols.area(&s).map(corners).unwrap_or_default(),
                    pins: pins.into_iter().map(|(pin, _)| pin).collect(),
                    unit: Some(s.unit),
                    fields: other_fields(s.properties),
                    id: s.id,
                    reference: s.reference,
                    value: s.value,
                    library: s.library_id,
                    layer: None,
                    at_mm: mm(s.position),
                    rotation_deg: s.orientation.rotation_deg.into(),
                    not_fitted: s.dnp,
                }
            })
            .collect();
        sort(&mut sheet.parts);
        (id, sheet)
    });
    let mut details = SchematicDetails {
        nets: vec![],
        sheets: sheets.collect(),
    };
    join_units(&mut details);
    details
}

/// Links the units of each part, which may be on different sheets, to each other.
fn join_units(details: &mut SchematicDetails) {
    type Unit = (Option<u32>, String);
    let mut units: BTreeMap<(String, String), Vec<Unit>> = BTreeMap::new();
    let key = |p: &Part| (p.reference.clone(), p.library.clone());
    for part in details.sheets.values().flat_map(|s| &s.parts) {
        units
            .entry(key(part))
            .or_default()
            .push((part.unit, part.links[0].clone()));
    }
    for part in details.sheets.values_mut().flat_map(|s| &mut s.parts) {
        let all = &units[&key(part)];
        // A unit number says something only for a part that is drawn in several.
        let in_units = all.iter().any(|(unit, _)| *unit > Some(1));
        let numbers: BTreeSet<_> = all.iter().map(|(unit, _)| unit).collect();
        // Two symbols for the same unit, or without a number yet, are not one part.
        if in_units && numbers.len() == all.len() && !part.reference.ends_with('?') {
            let others = all.iter().map(|(_, link)| link.clone()).filter(|l| *l != part.links[0]);
            part.links.extend(others.collect::<Vec<_>>());
        }
        part.unit = part.unit.filter(|_| in_units);
    }
}

/// The definitions of the symbols placed on a sheet.
struct Symbols {
    /// By the id of the placed symbol.
    placed: HashMap<String, Arc<Definition>>,
}

struct Definition {
    symbol: LibrarySymbol,
    /// A power symbol that names a net on its own sheet only.
    local: bool,
}

impl Symbols {
    fn of(document: &Document) -> Self {
        let mut known: HashMap<String, Option<Arc<Definition>>> = HashMap::new();
        let placed = document.symbols().into_iter().filter_map(|s| {
            let definition = known.entry(s.definition.clone()).or_insert_with(|| {
                let node = document.embedded(&s.definition)?;
                let id = LibraryId::parse(&s.library_id).ok()?;
                Some(Arc::new(Definition {
                    symbol: kicad_sexpr::describe(&id, node),
                    local: node.child_text("power") == Some("local"),
                }))
            });
            Some((s.uuid, definition.clone()?))
        });
        Self {
            placed: placed.collect(),
        }
    }

    fn pins(&self, symbol: &DesignSymbol) -> Vec<(Pin, Point)> {
        let Some(definition) = self.placed.get(&symbol.id) else {
            return vec![];
        };
        let pins = definition.symbol.pins.iter();
        pins.filter(|p| p.unit == 0 || p.unit == symbol.unit)
            .filter_map(|p| {
                let at = symbol.position + symbol.orientation.apply(p.local)?;
                let pin = Pin {
                    number: p.number.clone(),
                    name: if p.name == "~" { String::new() } else { p.name.clone() },
                    net: None,
                    at_mm: mm(at),
                    pad: None,
                };
                Some((pin, at))
            })
            .collect()
    }

    fn power(&self, symbol: &DesignSymbol) -> Vec<Power> {
        let Some(definition) = self.placed.get(&symbol.id).filter(|d| d.symbol.is_power) else {
            return vec![];
        };
        // The pins of a flag, which only marks its net as powered, are outputs.
        let names = |p: &Pin| {
            let mut of = definition.symbol.pins.iter().filter(|d| d.number == p.number);
            of.any(|d| d.electrical_type == "power_in")
        };
        let pins = self.pins(symbol).into_iter().filter(|(p, _)| names(p));
        pins.map(|(_, at)| Power {
            at,
            name: symbol.value.clone(),
            local: definition.local,
        })
        .collect()
    }

    /// The symbol's body and pins. For a part in several units, the body is that of the largest.
    fn area(&self, symbol: &DesignSymbol) -> Option<Rect> {
        let definition = self.placed.get(&symbol.id)?;
        let body = definition
            .symbol
            .body
            .map(|b| b.transformed(symbol.orientation).translate(symbol.position));
        let pins = Rect::from_points(self.pins(symbol).into_iter().map(|(_, at)| at));
        body.into_iter().chain(pins).reduce(Rect::union)
    }
}

fn mm(p: Point) -> [f64; 2] {
    [p.x.to_mm(), p.y.to_mm()]
}

fn corners(r: Rect) -> Vec<[f64; 2]> {
    let ([left, top], [right, bottom]) = (mm(r.min), mm(r.max));
    vec![[left, top], [right, top], [right, bottom], [left, bottom]]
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
        ..SheetDetails::default()
    }
}

/// The fields that have no place of their own in [`Part`].
fn other_fields(mut fields: BTreeMap<String, String>) -> BTreeMap<String, String> {
    fields.retain(|name, text| !text.trim().is_empty() && text != "~" && name != "Reference" && name != "Value");
    fields
}

/// A folder's path as it can stand in KiCad's files. KiCad does not understand Windows' verbatim
/// paths, and takes forward slashes everywhere.
pub(crate) fn for_kicad(dir: &Path) -> String {
    let dir = dir.to_string_lossy();
    dir.strip_prefix(r"\\?\").unwrap_or(&dir).replace('\\', "/")
}

/// By reference as people count: R2 before R10.
fn sort(parts: &mut [Part]) {
    parts.sort_by_cached_key(|p| {
        let name = p.reference.trim_end_matches(|c: char| c.is_ascii_digit());
        let number: u64 = p.reference[name.len()..].parse().unwrap_or(0);
        (name.to_owned(), number, p.unit)
    });
}

fn board_details(text: &str, root: &Node) -> Option<Details> {
    let board = kicad_sexpr::pcb::read_board(text)
        .inspect_err(|error| tracing::warn!(%error, "could not read what the board holds"))
        .ok()?;
    let nets: Vec<String> = board.nets.iter().map(|n| unescaped(n)).collect();
    let index: HashMap<&str, usize> = board.nets.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let net = |name: &str| index.get(name).copied();

    let of_footprint: HashMap<&str, &Node> = root
        .children("footprint")
        .filter_map(|f| Some((f.child_text("uuid")?, f)))
        .collect();
    let mut parts: Vec<Part> = board
        .footprints
        .into_iter()
        .map(|f| {
            let node = of_footprint.get(f.id.as_str());
            let property = |p: &Node| Some((p.arg_text(0)?.to_owned(), p.arg_text(1)?.to_owned()));
            let fields = node.map(|n| n.children("property").filter_map(property).collect());
            Part {
                links: node
                    .and_then(|n| n.child_text("path"))
                    .map(str::to_owned)
                    .into_iter()
                    .collect(),
                outline: footprint_area(&f, node.copied()),
                pins: pads(&f, node.copied(), &net),
                fields: other_fields(fields.unwrap_or_default()),
                id: f.id,
                reference: f.reference,
                value: f.value,
                unit: None,
                library: f.lib_id,
                layer: Some(f.layer),
                at_mm: mm(f.position),
                rotation_deg: f.rotation_deg,
                not_fitted: f.dnp,
            }
        })
        .collect();
    sort(&mut parts);

    let middle: HashMap<&str, [f64; 2]> = root
        .children("arc")
        .filter_map(|a| Some((a.child_text("uuid")?, place(a.child("mid")?)?)))
        .collect();
    let tracks = board.tracks.iter().map(|t| Track {
        net: net(&t.net),
        width_mm: t.width.to_mm(),
        points: [Some(mm(t.start)), middle.get(t.id.as_str()).copied(), Some(mm(t.end))]
            .into_iter()
            .flatten()
            .collect(),
        layer: t.layer.clone(),
    });
    let spans: HashMap<&str, Vec<String>> = root
        .children("via")
        .filter_map(|v| Some((v.child_text("uuid")?, between(&board.copper_layers, v.child("layers")?))))
        .collect();
    let vias = board.vias.iter().map(|v| Via {
        net: net(&v.net),
        layers: spans.get(v.id.as_str()).unwrap_or(&board.copper_layers).clone(),
        at_mm: mm(v.at),
        diameter_mm: v.diameter.to_mm(),
    });
    let fills = root.children("zone").zip(&board.zones).flat_map(|(node, zone)| {
        let net = net(&zone.net);
        node.children("filled_polygon").filter_map(move |f| {
            Some(Fill {
                net,
                layer: f.child_text("layer")?.to_owned(),
                points: polygon(f.child("pts")?),
            })
        })
    });
    Some(Details::Board(BoardDetails {
        size_mm: board
            .outline
            .map(|o| [(o.max.x - o.min.x).to_mm(), (o.max.y - o.min.y).to_mm()]),
        thickness_mm: root.child("general").and_then(|g| g.child_f64("thickness")),
        copper_layers: board.copper_layers.len(),
        stackup: stackup(root),
        finish: root
            .child("setup")
            .and_then(|s| s.child("stackup")?.child_text("copper_finish"))
            .map(str::to_owned),
        nets,
        tracks: tracks.collect(),
        vias: vias.collect(),
        zones: board.zones.len(),
        fills: fills.collect(),
        parts,
    }))
}

/// The layers that make up the board's thickness, from the front. Empty where the file names none.
fn stackup(root: &Node) -> Vec<StackLayer> {
    let Some(stackup) = root.child("setup").and_then(|s| s.child("stackup")) else {
        return vec![];
    };
    let read = |layer: &Node| {
        let kind = layer.child_text("type")?;
        // The parts of a dielectric made of several follow one another in the same list.
        let thickness_mm: f64 = layer.children("thickness").filter_map(|t| t.arg_f64(0)).sum();
        Some(StackLayer {
            copper: kind == "copper",
            name: match kind {
                "core" | "prepreg" => kind.to_owned(),
                _ => layer.arg_text(0)?.to_owned(),
            },
            thickness_mm,
        })
        .filter(|l| l.thickness_mm > 0.0)
    };
    stackup.children("layer").filter_map(read).collect()
}

/// The copper layers from one end of a via to the other.
fn between(copper: &[String], ends: &Node) -> Vec<String> {
    let place = |i| copper.iter().position(|l| Some(l.as_str()) == ends.arg_text(i));
    match (place(0), place(1)) {
        (Some(a), Some(b)) => copper[a.min(b)..=a.max(b)].to_vec(),
        _ => copper.to_vec(),
    }
}

/// The courtyard turned with the footprint, else a box around its pads, else one around its graphics.
fn footprint_area(f: &BoardFootprint, node: Option<&Node>) -> Vec<[f64; 2]> {
    let turned = |r: Rect| {
        let local = [r.min, Point::new(r.max.x, r.min.y), r.max, Point::new(r.min.x, r.max.y)];
        local.map(|p| mm(place_point(f.position, f.rotation_deg, p))).to_vec()
    };
    if let Some(courtyard) = f.courtyard_local {
        return turned(courtyard);
    }
    let copper = f.pads.iter().filter_map(|p| p.copper()).reduce(Rect::union);
    copper
        .map(corners)
        .or_else(|| graphics(node?).map(turned))
        .unwrap_or_default()
}

/// A box around a footprint's lines and shapes, before it is turned. Curves count by their points.
fn graphics(footprint: &Node) -> Option<Rect> {
    let points = |shape: &Node| -> Vec<[f64; 2]> {
        let of = |key| shape.child(key).and_then(place);
        if let (Some([x, y]), Some([ex, ey])) = (of("center"), of("end")) {
            let r = (ex - x).hypot(ey - y);
            return vec![[x - r, y - r], [x + r, y + r]];
        }
        let corners = shape.child("pts").map(polygon).unwrap_or_default();
        ["start", "mid", "end"]
            .into_iter()
            .filter_map(of)
            .chain(corners)
            .collect()
    };
    let shapes = footprint.items().iter().filter(|n| {
        let head = n.head().unwrap_or_default();
        head.starts_with("fp_") && !head.starts_with("fp_text")
    });
    shapes
        .flat_map(points)
        .filter_map(|[x, y]| Point::from_mm(x, y).ok())
        .map(|p| Rect { min: p, max: p })
        .reduce(Rect::union)
}

fn pads(f: &BoardFootprint, node: Option<&Node>, net: &impl Fn(&str) -> Option<usize>) -> Vec<Pin> {
    // The same pads as in `f.pads`, which leaves out those without a place.
    let nodes = node.map(|n| n.children("pad").filter(|p| p.child("at").and_then(place).is_some()));
    let mut nodes = nodes.into_iter().flatten();
    let pads = f.pads.iter().map(|p| (p, nodes.next()));
    pads.filter(|(p, _)| !p.layers.is_empty())
        .map(|(p, node)| Pin {
            number: p.number.clone(),
            name: node
                .and_then(|n| n.child_text("pinfunction"))
                .unwrap_or_default()
                .to_owned(),
            net: net(&p.net),
            at_mm: mm(p.at),
            pad: p.size.map(|(width, height)| Pad {
                size_mm: [width.to_mm(), height.to_mm()],
                rotation_deg: p.angle_deg,
                corner_mm: width.to_mm().min(height.to_mm())
                    * node.map_or(0.0, |n| match n.arg_text(2) {
                        Some("circle" | "oval") => 0.5,
                        Some("roundrect") => n.child_f64("roundrect_rratio").unwrap_or(0.25),
                        _ => 0.0,
                    }),
                layers: p.layers.clone(),
            }),
        })
        .collect()
}

fn place(node: &Node) -> Option<[f64; 2]> {
    Some([node.arg_f64(0)?, node.arg_f64(1)?])
}

/// The corners of `(pts (xy …) (arc (start …) (mid …) (end …)) …)`.
fn polygon(points: &Node) -> Vec<[f64; 2]> {
    let of = |item: &Node| match item.head() {
        Some("arc") => ["start", "mid", "end"]
            .iter()
            .filter_map(|key| place(item.child(key)?))
            .collect(),
        Some("xy") => place(item).into_iter().collect(),
        _ => vec![],
    };
    points.items().iter().flat_map(of).collect()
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
                color: None,
                view_box: None,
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

    #[test]
    fn the_stackup_is_read_from_the_front_with_sublayers_as_one() {
        let board = r#"(kicad_pcb (setup (stackup
            (layer "F.SilkS" (type "Top Silk Screen"))
            (layer "F.Cu" (type "copper") (thickness 0.035))
            (layer "dielectric 1" (type "prepreg") (thickness 0.1) addsublayer (thickness 0.11))
            (layer "B.Cu" (type "copper") (thickness 0.035)))))"#;
        let layers = stackup(&kicad_sexpr::parse(board).unwrap());
        let names: Vec<_> = layers.iter().map(|l| (l.name.as_str(), l.copper)).collect();
        assert_eq!(names, [("F.Cu", true), ("prepreg", false), ("B.Cu", true)]);
        assert!((layers[1].thickness_mm - 0.21).abs() < 1e-9);
        assert!(stackup(&kicad_sexpr::parse("(kicad_pcb)").unwrap()).is_empty());
    }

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
        assert_eq!((board.copper_layers, board.tracks.len(), board.vias.len()), (2, 2, 0));
        let part = &board.parts[0];
        assert_eq!((part.reference.as_str(), part.layer.as_deref()), ("R2", Some("B.Cu")));
        assert_eq!((part.at_mm, part.rotation_deg), ([110.0, 90.0], 45.0));
        assert_eq!(part.fields, sheet.parts[0].fields);
    }

    #[test]
    fn the_projects_own_libraries_are_found_from_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap();
        for file in ["mixer.kicad_pro", "mixer.kicad_pcb"] {
            std::fs::copy(fixture().join(file), project.join(file)).unwrap();
        }
        let table = r#"(sym_lib_table (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/libs/own.kicad_sym")))"#;
        std::fs::write(project.join("sym-lib-table"), table).unwrap();
        let loaded = Project::locate(&project).unwrap().load(&Unsaved::default()).unwrap();
        let copy = std::fs::read_to_string(loaded.snapshot.dir().join("sym-lib-table")).unwrap();
        let uri = copy.split("(uri \"").nth(1).unwrap().split('"').next().unwrap();
        assert!(
            uri.ends_with("/libs/own.kicad_sym") && !uri.contains(['$', '\\', '?']),
            "{uri}"
        );
        assert_eq!(
            Path::new(uri)
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .canonicalize()
                .unwrap(),
            project
        );
        assert_eq!(loaded.libraries_unread, None);

        std::fs::write(project.join("sym-lib-table"), b"\xff").unwrap();
        let loaded = Project::locate(&project).unwrap().load(&Unsaved::default()).unwrap();
        assert!(loaded.libraries_unread.unwrap().starts_with("sym-lib-table"));
        assert!(loaded.layers.unwrap().is_ok(), "the drawings do not need it");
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
