// SPDX-License-Identifier: GPL-3.0-or-later
//! The open project: what the browser is told about it, and the drawings as they are made.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tamra_core::bridge::Document;
use tamra_core::checks::{Check, Findings};
use tamra_core::details::Details;
use tamra_core::model::{Exporter, LayerView, ProjectView, Section, SheetView, Status, Update};
use tamra_kicad::{checks, export, nets, scene, Contents, KicadInstall, Loaded, Netlist, Project, Search};
use tempfile::TempDir;
use tokio::sync::{watch, Notify};

use crate::checks::{Checks, Design};
use crate::live::Live;
use crate::scene::{Made, Scenes};

/// How often to look for design tools that went silent.
const CHECK: Duration = Duration::from_secs(5);

/// The files that a schematic's drawings and nets depend on.
pub const SCHEMATIC_FILES: [&str; 3] = ["kicad_sch", "kicad_pro", "kicad_wks"];
/// The same for a board.
pub const BOARD_FILES: [&str; 3] = ["kicad_pcb", "kicad_pro", "kicad_dru"];

pub struct State {
    project: Project,
    /// `None` until KiCad has been looked for.
    exporter: RwLock<Option<Exporter>>,
    install: OnceLock<KicadInstall>,
    schematic: Slot<SheetView>,
    board: Slot<LayerView>,
    netlist: Mutex<LastNetlist>,
    checks: Checks,
    scenes: Scenes,
    live: Mutex<Live>,
    redraw: Notify,
    /// Counts changes to what [`State::view`] returns.
    changed: watch::Sender<u64>,
}

/// What KiCad last said about the schematic's nets.
#[derive(Default)]
struct LastNetlist {
    /// The snapshot it was asked about.
    snapshot: Option<String>,
    /// `None` when it had no answer.
    netlist: Option<Netlist>,
}

/// One kind of document: what is shown of it.
struct Slot<T>(RwLock<Shown<T>>);

struct Shown<T> {
    section: Section<T>,
    /// Drawings by asset id. The browser can ask for these and no other file.
    assets: HashMap<String, Drawing>,
    /// The ones shown before, which a browser may still be asking for.
    previous: HashMap<String, Drawing>,
    /// What the document holds, as JSON, by asset id.
    details: Option<(String, Arc<str>)>,
    previous_details: Option<(String, Arc<str>)>,
}

#[derive(Clone)]
struct Drawing {
    path: PathBuf,
    view_box: Option<[f64; 4]>,
    color: Option<String>,
    /// The folder of the export, removed with its last drawing.
    _dir: Arc<TempDir>,
}

pub trait Item: Clone {
    fn set_drawing(&mut self, asset: String, view_box: Option<[f64; 4]>, color: Option<String>);

    /// The same thing drawn with its frame, where there is such a drawing.
    fn set_framed(&mut self, _asset: String) {}
}

impl Item for SheetView {
    fn set_drawing(&mut self, asset: String, view_box: Option<[f64; 4]>, _: Option<String>) {
        (self.asset, self.view_box) = (Some(asset), view_box);
    }

    fn set_framed(&mut self, asset: String) {
        self.framed = Some(asset);
    }
}

impl Item for LayerView {
    fn set_drawing(&mut self, asset: String, view_box: Option<[f64; 4]>, color: Option<String>) {
        (self.asset, self.view_box, self.color) = (Some(asset), view_box, color);
    }
}

/// What a snapshot holds of one kind of document.
struct Source<'a, T> {
    contents: &'a Option<Result<Contents<T>, String>>,
    snapshot: String,
    unsaved: bool,
}

impl<T: Item> Slot<T> {
    fn new(contents: &Option<Result<Contents<T>, String>>) -> Self {
        let (status, items) = match contents {
            None => (Status::Absent, vec![]),
            Some(Err(message)) => (
                Status::Failed {
                    message: message.clone(),
                },
                vec![],
            ),
            Some(Ok(contents)) => (Status::Rendering, contents.items.clone()),
        };
        Self(RwLock::new(Shown {
            section: Section {
                status,
                items,
                update: Update::Current,
                unsaved: false,
                snapshot: None,
                details: None,
                parts: 0,
                check: Check::NotRun,
            },
            assets: HashMap::new(),
            previous: HashMap::new(),
            details: None,
            previous_details: None,
        }))
    }

    fn view(&self, doubt: Option<String>) -> Section<T> {
        let mut section = self.0.read().unwrap().section.clone();
        if let (Some(message), Update::Current) = (doubt, &section.update) {
            section.update = Update::Stale { message };
        }
        section
    }

    fn asset(&self, id: &str) -> Option<Drawing> {
        let shown = self.0.read().unwrap();
        shown.assets.get(id).or_else(|| shown.previous.get(id)).cloned()
    }

    fn details(&self, id: &str) -> Option<Arc<str>> {
        let shown = self.0.read().unwrap();
        let mut known = shown.details.iter().chain(&shown.previous_details);
        known.find(|(known, _)| known == id).map(|(_, json)| json.clone())
    }

    /// Replaces what is known of the document, if `snapshot` is still what is shown.
    fn set_details(&self, snapshot: &str, details: &Details) {
        let Some(details) = as_json(details) else { return };
        let mut shown = self.0.write().unwrap();
        let known = shown.details.as_ref().is_some_and(|(id, _)| *id == details.0);
        if known || shown.section.snapshot.as_deref() != Some(snapshot) {
            return;
        }
        shown.section.details = Some(details.0.clone());
        shown.previous_details = shown.details.replace(details);
    }

    /// Records that there is no newer drawing. One that was made before stays, marked as old.
    fn fail(&self, message: String) {
        let section = &mut self.0.write().unwrap().section;
        if matches!(section.status, Status::Ready { .. }) {
            section.update = Update::Stale { message };
        } else {
            section.status = Status::Failed { message };
        }
    }

    /// Brings the drawings up to date with `source`, if they are not. `export` writes them into the
    /// folder it is given: one for each item, and then those with a frame, if any. It may complete the
    /// details. Until it is done, the old drawings stay.
    async fn update<F>(&self, what: &str, source: Source<'_, T>, changed: &watch::Sender<u64>, export: F)
    where
        F: AsyncFnOnce(&[T], &mut Option<Details>, &Path) -> Result<Vec<Option<PathBuf>>, String>,
    {
        let Contents { items, details } = match source.contents {
            Some(Ok(contents)) => contents,
            Some(Err(message)) => return self.fail(message.clone()),
            None => {
                let mut shown = self.0.write().unwrap();
                shown.section.status = Status::Absent;
                shown.section.items.clear();
                shown.section.update = Update::Current;
                shown.section.snapshot = None;
                shown.section.details = None;
                shown.section.parts = 0;
                shown.section.unsaved = false;
                return;
            }
        };
        {
            let section = &mut self.0.write().unwrap().section;
            if section.snapshot.as_ref() == Some(&source.snapshot) {
                section.update = Update::Current;
                section.unsaved = source.unsaved;
                return;
            }
            if matches!(section.status, Status::Ready { .. }) {
                section.update = Update::Updating;
            } else {
                section.status = Status::Rendering;
                section.items = items.clone();
            }
        }
        notify(changed);

        let started = Instant::now();
        let mut details = details.clone();
        let drawn = async {
            let dir = work_folder()?;
            let files = export(items, &mut details, dir.path()).await?;
            identified(files, Arc::new(dir)).await
        }
        .await;
        let export_ms = started.elapsed().as_millis() as u64;
        let drawn = match drawn {
            Ok(drawn) => drawn,
            Err(message) => {
                tracing::warn!(what, export_ms, message, "export failed");
                return self.fail(message);
            }
        };
        tracing::info!(
            what,
            export_ms,
            drawn = drawn.iter().flatten().count(),
            of = drawn.len(),
            "exported"
        );
        let parts = details.as_ref().map_or(0, Details::parts);
        let details = details.as_ref().and_then(as_json);
        let (mut items, count) = (items.clone(), items.len());
        for (item, drawing) in items.iter_mut().zip(&drawn) {
            if let Some((id, drawing)) = drawing {
                item.set_drawing(id.clone(), drawing.view_box, drawing.color.clone());
            }
        }
        for (item, drawing) in items.iter_mut().zip(drawn.iter().skip(count)) {
            if let Some((id, _)) = drawing {
                item.set_framed(id.clone());
            }
        }
        let mut shown = self.0.write().unwrap();
        shown.previous = std::mem::replace(&mut shown.assets, drawn.into_iter().flatten().collect());
        shown.previous_details = std::mem::replace(&mut shown.details, details);
        shown.section = Section {
            status: Status::Ready { export_ms },
            items,
            update: Update::Current,
            unsaved: source.unsaved,
            snapshot: Some(source.snapshot),
            details: shown.details.as_ref().map(|(id, _)| id.clone()),
            parts,
            check: Check::NotRun,
        };
    }
}

fn as_json(details: &Details) -> Option<(String, Arc<str>)> {
    let json = serde_json::to_string(details)
        .inspect_err(|error| tracing::warn!(%error, "no details"))
        .ok()?;
    Some((short_hash(&[json.as_bytes()]), Arc::from(json)))
}

/// Names each drawing by what it shows, so that the browser keeps the ones that did not change.
async fn identified(files: Vec<Option<PathBuf>>, dir: Arc<TempDir>) -> Result<Vec<Option<(String, Drawing)>>, String> {
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        out.push(match file {
            None => None,
            Some(path) => {
                let content = tokio::fs::read(&path)
                    .await
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                Some((
                    short_hash(&export::what_it_shows(&content)),
                    Drawing {
                        view_box: export::view_box(&content),
                        color: export::color(&content),
                        path,
                        _dir: dir.clone(),
                    },
                ))
            }
        });
    }
    Ok(out)
}

/// A name for content, made from all of its parts.
pub fn short_hash(parts: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    tamra_core::hex(&hash.finalize()[..16])
}

/// A folder for KiCad to write into, removed when dropped.
fn work_folder() -> Result<TempDir, String> {
    tempfile::Builder::new()
        .prefix("tamra-out-")
        .tempdir()
        .map_err(|e| format!("could not make a temporary folder: {e}"))
}

fn notify(changed: &watch::Sender<u64>) {
    changed.send_modify(|n| *n = n.wrapping_add(1));
}

impl State {
    /// `loaded` is the project as first read. Nothing is drawn yet.
    pub fn new(project: Project, loaded: &Loaded) -> Self {
        Self {
            project,
            exporter: RwLock::new(None),
            install: OnceLock::new(),
            schematic: Slot::new(&loaded.sheets),
            board: Slot::new(&loaded.layers),
            netlist: Mutex::default(),
            checks: Checks::default(),
            scenes: Scenes::default(),
            live: Mutex::default(),
            redraw: Notify::new(),
            changed: watch::Sender::new(0),
        }
    }

    /// A project that does not change any more. Without KiCad, its nets are not known.
    pub async fn of_the_past(project: Project, install: Option<&KicadInstall>) -> Result<(Self, Loaded), String> {
        let read = project.clone();
        let mut loaded = tokio::task::spawn_blocking(move || read.load(&tamra_kicad::Unsaved::default()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let state = Self::new(project, &loaded);
        let root = loaded.schematic_path();
        if let (
            Some(install),
            Some(Ok(Contents {
                details: Some(Details::Schematic(details)),
                ..
            })),
        ) = (install, &mut loaded.sheets)
        {
            let dir = work_folder()?;
            let netlist = export::schematic_netlist(install, &root, dir.path())
                .await
                .inspect_err(|error| tracing::warn!(error, "no netlist, so connections cannot be compared"))
                .ok();
            nets::name(details, netlist.as_ref());
            *state.netlist.lock().unwrap() = LastNetlist {
                snapshot: Some(loaded.snapshot.hash(&SCHEMATIC_FILES)),
                netlist,
            };
        }
        Ok((state, loaded))
    }

    pub fn view(&self) -> ProjectView {
        let (schematic, board, live) = {
            let live = self.live.lock().unwrap();
            (
                live.doubt(Document::Schematic),
                live.doubt(Document::Board),
                live.view(),
            )
        };
        let (mut schematic, mut board) = (self.schematic.view(schematic), self.board.view(board));
        let design: Design = [schematic.snapshot.clone(), board.snapshot.clone()];
        let newest = [&schematic.update, &board.update].map(|u| *u == Update::Current);
        schematic.check = self.checks.view(Document::Schematic, newest[0].then_some(&design));
        board.check = self
            .checks
            .view(Document::Board, (newest == [true; 2]).then_some(&design));
        ProjectView {
            scene: self.scenes.view(board.snapshot.as_ref(), newest[1]),
            name: self.project.name.clone(),
            exporter: self.exporter.read().unwrap().clone().unwrap_or(Exporter::Searching),
            schematic,
            board,
            live,
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The project's folder.
    pub fn dir(&self) -> &Path {
        &self.project.dir
    }

    /// The KiCad that is used, once it was found.
    pub fn kicad(&self) -> Option<&KicadInstall> {
        self.install.get()
    }

    /// Has pages told again, because something else than the design changed.
    pub fn touch(&self) {
        notify(&self.changed);
    }

    /// Told of every change to [`State::view`].
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub async fn asset(&self, id: &str) -> Option<std::io::Result<Vec<u8>>> {
        // Held while reading, so that the file is not removed meanwhile.
        let drawing = self.schematic.asset(id).or_else(|| self.board.asset(id))?;
        Some(tokio::fs::read(&drawing.path).await)
    }

    /// What a document holds, or what a check of it found, as JSON.
    pub fn details(&self, id: &str) -> Option<Arc<str>> {
        let details = self.schematic.details(id).or_else(|| self.board.details(id));
        details.or_else(|| self.checks.findings(id))
    }

    /// Has KiCad check a document. Returns false if it does so already.
    pub fn want_check(&self, document: Document) -> bool {
        let new = self.checks.want(document);
        notify(&self.changed);
        new
    }

    /// Has the board made in 3D. Returns false if that is being done already.
    pub fn want_scene(&self) -> bool {
        let new = self.scenes.want();
        notify(&self.changed);
        new
    }

    /// A GLB file by its asset id.
    pub async fn scene_file(&self, id: &str) -> Option<std::io::Result<Vec<u8>>> {
        // Held while reading, so that the file is not removed meanwhile.
        let (file, _dir) = self.scenes.file(id)?;
        Some(tokio::fs::read(file).await)
    }

    /// `of` becomes the snapshot that this is about, as soon as that is known.
    async fn make_scene(&self, of: &mut Option<String>) -> Result<Made, String> {
        let started = Instant::now();
        let (install, loaded) = self.for_kicad().await?;
        let snapshot = loaded.snapshot.hash(&BOARD_FILES);
        *of = Some(snapshot.clone());
        match &loaded.layers {
            None => return Err("This project has no board.".into()),
            Some(Err(message)) => return Err(message.clone()),
            Some(Ok(_)) => {}
        }
        let dir = work_folder()?;
        let made = scene::glb(install, &loaded.board_path(), &self.project.dir, dir.path()).await?;
        let content = tokio::fs::read(&made.file).await.map_err(|e| e.to_string())?;
        Ok(Made {
            asset: short_hash(&[&content]),
            snapshot,
            export_ms: started.elapsed().as_millis() as u64,
            missing_models: made.missing_models,
            file: made.file,
            dir: Arc::new(dir),
        })
    }

    /// The project as it is now, with the changes that are not saved, for KiCad to work on.
    async fn for_kicad(&self) -> Result<(&KicadInstall, Loaded), String> {
        let install = self
            .install
            .get()
            .ok_or("KiCad is needed for this, and was not found.")?;
        let unsaved = self.live.lock().unwrap().unsaved();
        let project = self.project.clone();
        let loaded = tokio::task::spawn_blocking(move || project.load(&unsaved))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        Ok((install, loaded))
    }

    async fn check(&self, document: Document) -> Result<(Findings, Design), String> {
        let (install, loaded) = self.for_kicad().await?;
        if let Some(message) = loaded.libraries_unread {
            return Err(message);
        }
        let usable = |contents: Option<Option<&String>>, what: &str| match contents {
            Some(None) => Ok(()),
            Some(Some(message)) => Err(message.clone()),
            None => Err(format!("This project has no {what}.")),
        };
        let out = work_folder()?;
        let sheets = loaded.sheets.as_ref().map(|s| s.as_ref().err());
        let findings = match document {
            Document::Schematic => {
                usable(sheets, "schematic")?;
                checks::erc(install, &loaded.schematic_path(), out.path()).await?
            }
            Document::Board => {
                usable(loaded.layers.as_ref().map(|l| l.as_ref().err()), "board")?;
                if let Some(Some(message)) = sheets {
                    return Err(format!("The board cannot be compared with the schematic: {message}"));
                }
                checks::drc(install, &loaded.board_path(), sheets.is_some(), out.path()).await?
            }
        };
        let hash = |there: bool, files: &[&str]| there.then(|| loaded.snapshot.hash(files));
        let design = [
            hash(loaded.sheets.is_some(), &SCHEMATIC_FILES),
            hash(loaded.layers.is_some(), &BOARD_FILES),
        ];
        Ok((findings, design))
    }

    /// The changes that are not saved, and why some of them are not known.
    pub fn unsaved(&self) -> (tamra_kicad::Unsaved, Vec<String>) {
        let live = self.live.lock().unwrap();
        (live.unsaved(), live.unknown())
    }

    /// Has the project read again, and drawn where it changed.
    pub fn files_changed(&self) {
        self.redraw.notify_one();
    }

    /// Changes what is known from the design tools. `change` returns its answer, and whether the
    /// drawings may have to follow.
    pub fn with_live<R>(&self, change: impl FnOnce(&mut Live) -> (R, bool)) -> R {
        let (answer, redraw) = change(&mut self.live.lock().unwrap());
        if redraw {
            self.redraw.notify_one();
            notify(&self.changed);
        }
        answer
    }

    /// Has KiCad name the nets of the schematic that is shown, if it has not. Newer changes to the
    /// project end this early, and it is done after they are drawn.
    async fn name_nets(&self, install: &KicadInstall, loaded: &Loaded) {
        let Some(Ok(Contents {
            details: Some(Details::Schematic(details)),
            ..
        })) = &loaded.sheets
        else {
            return;
        };
        let snapshot = loaded.snapshot.hash(&SCHEMATIC_FILES);
        let shown = self.schematic.0.read().unwrap().section.snapshot.as_ref() == Some(&snapshot);
        if !shown || self.netlist.lock().unwrap().snapshot.as_ref() == Some(&snapshot) {
            return;
        }
        let root = loaded.schematic_path();
        let ask = async {
            let dir = work_folder()?;
            export::schematic_netlist(install, &root, dir.path()).await
        };
        let answer = tokio::select! {
            answer = ask => answer,
            () = self.redraw.notified() => return self.redraw.notify_one(),
        };
        let netlist = answer
            .inspect_err(|error| tracing::warn!(error, "no netlist, so the schematic's nets cannot be shown"))
            .ok();
        let mut details = details.clone();
        nets::name(&mut details, netlist.as_ref());
        self.schematic.set_details(&snapshot, &Details::Schematic(details));
        *self.netlist.lock().unwrap() = LastNetlist {
            // Asked again at the next occasion where there was no answer.
            snapshot: netlist.is_some().then_some(snapshot),
            netlist,
        };
    }

    /// Draws whatever changed since the last time.
    pub async fn draw(&self, install: &KicadInstall) {
        let unsaved = self.live.lock().unwrap().unsaved();
        let (project, documents) = (self.project.clone(), unsaved.clone());
        let loaded = match tokio::task::spawn_blocking(move || project.load(&documents)).await {
            Ok(Ok(loaded)) => loaded,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not read the project");
                self.schematic.fail(error.to_string());
                self.board.fail(error.to_string());
                return notify(&self.changed);
            }
            // Only when the program is ending.
            Err(_) => return,
        };
        let schematic = self.schematic.update(
            "schematic",
            Source {
                contents: &loaded.sheets,
                snapshot: loaded.snapshot.hash(&SCHEMATIC_FILES),
                unsaved: unsaved.schematic.is_some(),
            },
            &self.changed,
            async |sheets, details, out| {
                // The names from before do until KiCad has given new ones. Where they no longer
                // agree with the wires, there is no net.
                if let Some(Details::Schematic(details)) = details {
                    nets::name(details, self.netlist.lock().unwrap().netlist.as_ref());
                }
                let (root, frames) = (loaded.schematic_path(), out.join("frames"));
                std::fs::create_dir(&frames).map_err(|e| format!("{}: {e}", frames.display()))?;
                let (plain, framed) = tokio::join!(
                    export::schematic_svg(install, &root, sheets, false, out),
                    export::schematic_svg(install, &root, sheets, true, &frames),
                );
                let framed = framed
                    .inspect_err(|error| tracing::warn!(error, "the sheets were not drawn with their frames"))
                    .unwrap_or_default();
                Ok([plain?, framed].concat())
            },
        );
        let board = self.board.update(
            "board",
            Source {
                contents: &loaded.layers,
                snapshot: loaded.snapshot.hash(&BOARD_FILES),
                unsaved: unsaved.board.is_some(),
            },
            &self.changed,
            async |layers, _, out| export::board_svg(install, &loaded.board_path(), layers, out).await,
        );
        // Each is shown as soon as it is done.
        tokio::join!(
            async {
                schematic.await;
                notify(&self.changed);
                self.name_nets(install, &loaded).await;
                notify(&self.changed);
            },
            async {
                board.await;
                notify(&self.changed);
            }
        );
    }
}

/// Has KiCad draw the project, and draws again after every change. Where KiCad is missing, this waits
/// until a later search finds it. Runs until dropped.
pub async fn keep_drawn(state: Arc<State>, mut kicad: watch::Receiver<Option<Arc<Search>>>) {
    let install = loop {
        let search = kicad.borrow_and_update().clone();
        if let Some(search) = search {
            if let Some(install) = &search.install {
                break install.clone();
            }
            let message = search.explanation();
            tracing::warn!("{message}");
            fail_pending(&state.schematic, &message);
            fail_pending(&state.board, &message);
            *state.exporter.write().unwrap() = Some(Exporter::Missing { message });
            notify(&state.changed);
        }
        if kicad.changed().await.is_err() {
            return;
        }
    };
    tracing::info!(version = %install.version.full, cli = %install.cli.display(), "using KiCad");
    *state.exporter.write().unwrap() = Some(Exporter::Available {
        name: "KiCad".into(),
        version: install.version.full.clone(),
    });
    let install = state.install.get_or_init(|| install);
    notify(&state.changed);

    loop {
        state.draw(install).await;
        // Changes that came while drawing are waiting here as one.
        state.redraw.notified().await;
    }
}

/// Runs the checks that are asked for. Runs until dropped.
pub async fn keep_checked(state: Arc<State>) {
    loop {
        let document = state.checks.next().await;
        let started = Instant::now();
        let result = state.check(document).await;
        match &result {
            Ok((found, _)) => {
                let ms = started.elapsed().as_millis() as u64;
                tracing::info!(?document, ms, found = found.findings.len(), "checked");
            }
            Err(message) => tracing::warn!(?document, message, "the check did not run"),
        }
        state.checks.finish(document, result);
        notify(&state.changed);
    }
}

/// Makes the board in 3D whenever that is asked for. Runs until dropped.
pub async fn keep_scene(state: Arc<State>) {
    loop {
        state.scenes.next().await;
        // The board can change meanwhile. A failure is only about the one that was tried.
        let mut of = state.board.0.read().unwrap().section.snapshot.clone();
        let result = state.make_scene(&mut of).await;
        match &result {
            Ok(made) => tracing::info!(ms = made.export_ms, missing = made.missing_models.len(), "made in 3D"),
            Err(message) => tracing::warn!(message, "could not make the board in 3D"),
        }
        state.scenes.finish(result, of);
        notify(&state.changed);
    }
}

/// Notices design tools that went silent. Runs until dropped.
pub async fn watch_publishers(state: Arc<State>) {
    loop {
        tokio::time::sleep(CHECK).await;
        if state.live.lock().unwrap().check(Instant::now()) {
            notify(&state.changed);
        }
    }
}

fn fail_pending<T: Item>(slot: &Slot<T>, message: &str) {
    if slot.0.read().unwrap().section.status == Status::Rendering {
        slot.fail(message.to_owned());
    }
}
