// SPDX-License-Identifier: GPL-3.0-or-later
//! The open project: what the browser is told about it, and the drawings as they are made.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use tamra_core::model::{Exporter, LayerView, ProjectView, Section, SheetView, Status};
use tamra_kicad::{export, Loaded};
use tempfile::TempDir;

pub struct State {
    loaded: Loaded,
    schematic_dir: TempDir,
    board_dir: TempDir,
    /// `None` until KiCad has been looked for.
    exporter: RwLock<Option<Exporter>>,
    schematic: RwLock<Section<SheetView>>,
    board: RwLock<Section<LayerView>>,
    /// Drawings by asset id. The browser can ask for these and no other file.
    assets: RwLock<HashMap<String, PathBuf>>,
}

fn section<T>(items: &Option<Result<Vec<T>, String>>) -> Section<T>
where
    T: Clone,
{
    let (status, items) = match items {
        None => (Status::Absent, vec![]),
        Some(Err(message)) => (
            Status::Failed {
                message: message.clone(),
            },
            vec![],
        ),
        Some(Ok(items)) => (Status::Rendering, items.clone()),
    };
    Section { status, items }
}

fn output_dir() -> std::io::Result<TempDir> {
    tempfile::Builder::new().prefix("tamra-out-").tempdir()
}

impl State {
    pub fn new(loaded: Loaded) -> std::io::Result<Self> {
        Ok(Self {
            schematic_dir: output_dir()?,
            board_dir: output_dir()?,
            exporter: RwLock::new(None),
            schematic: RwLock::new(section(&loaded.sheets)),
            board: RwLock::new(section(&loaded.layers)),
            assets: RwLock::default(),
            loaded,
        })
    }

    pub fn view(&self) -> ProjectView {
        ProjectView {
            name: self.loaded.name.clone(),
            snapshot: self.loaded.snapshot.hash().to_owned(),
            exporter: self.exporter.read().unwrap().clone().unwrap_or(Exporter::Searching),
            schematic: self.schematic.read().unwrap().clone(),
            board: self.board.read().unwrap().clone(),
        }
    }

    pub fn asset(&self, id: &str) -> Option<PathBuf> {
        self.assets.read().unwrap().get(id).cloned()
    }

    fn add_asset(&self, id: String, path: PathBuf) -> String {
        self.assets.write().unwrap().insert(id.clone(), path);
        id
    }
}

/// Records the outcome of one export on its section.
fn finish<T>(
    section: &RwLock<Section<T>>,
    started: Instant,
    result: Result<Vec<Option<PathBuf>>, String>,
    mut place: impl FnMut(usize, &mut T, PathBuf),
) {
    let mut section = section.write().unwrap();
    section.status = match result {
        Ok(files) => {
            for (i, (item, file)) in section.items.iter_mut().zip(files).enumerate() {
                if let Some(file) = file {
                    place(i, item, file);
                }
            }
            Status::Ready {
                export_ms: started.elapsed().as_millis() as u64,
            }
        }
        Err(message) => Status::Failed { message },
    };
}

/// Finds KiCad and has it draw the project, schematic and board at the same time.
pub async fn draw(state: Arc<State>, configured: Vec<PathBuf>) {
    let search = tamra_kicad::find(&configured).await;
    let Some(install) = search.install else {
        let message = search.explanation();
        tracing::warn!("{message}");
        *state.exporter.write().unwrap() = Some(Exporter::Missing {
            message: message.clone(),
        });
        fail_pending(&state.schematic, &message);
        fail_pending(&state.board, &message);
        return;
    };
    tracing::info!(version = %install.version.full, cli = %install.cli.display(), "using KiCad");
    *state.exporter.write().unwrap() = Some(Exporter::Available {
        name: "KiCad".into(),
        version: install.version.full.clone(),
    });

    let schematic = async {
        if let Some(Ok(sheets)) = &state.loaded.sheets {
            let started = Instant::now();
            let root = state.loaded.schematic_path();
            let result = export::schematic_svg(&install, &root, sheets, state.schematic_dir.path()).await;
            log("schematic", started, &result);
            finish(&state.schematic, started, result, |i, sheet, file| {
                sheet.asset = Some(state.add_asset(format!("sheet-{i}"), file));
            });
        }
    };
    let board = async {
        if let Some(Ok(layers)) = &state.loaded.layers {
            let started = Instant::now();
            let path = state.loaded.board_path();
            let result = export::board_svg(&install, &path, layers, state.board_dir.path()).await;
            log("board", started, &result);
            finish(&state.board, started, result, |i, layer, file| {
                layer.asset = Some(state.add_asset(format!("layer-{i}"), file));
            });
        }
    };
    tokio::join!(schematic, board);
}

fn fail_pending<T>(section: &RwLock<Section<T>>, message: &str) {
    let mut section = section.write().unwrap();
    if section.status == Status::Rendering {
        section.status = Status::Failed {
            message: message.to_owned(),
        };
    }
}

fn log(what: &str, started: Instant, result: &Result<Vec<Option<PathBuf>>, String>) {
    let ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(files) => {
            let drawn = files.iter().flatten().filter(|f| Path::is_file(f)).count();
            tracing::info!(what, ms, drawn, of = files.len(), "exported");
        }
        Err(error) => tracing::warn!(what, ms, error, "export failed"),
    }
}
