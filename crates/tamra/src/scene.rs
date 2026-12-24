// SPDX-License-Identifier: GPL-3.0-or-later
//! The board in three dimensions, made when the browser asks for it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tamra_core::scene::{SceneFailed, SceneShown, SceneView};
use tempfile::TempDir;
use tokio::sync::Notify;

#[derive(Default)]
pub struct Scenes {
    state: Mutex<State>,
    wanted: Notify,
}

#[derive(Default)]
struct State {
    making: bool,
    shown: Option<Made>,
    /// The one shown before, which a browser may still be reading.
    previous: Option<Made>,
    /// Why there is none for this snapshot of the board.
    failed: Option<(String, Option<String>)>,
}

pub struct Made {
    pub asset: String,
    /// The snapshot of the board it was made from.
    pub snapshot: String,
    pub export_ms: u64,
    pub missing_models: Vec<String>,
    pub file: PathBuf,
    pub dir: Arc<TempDir>,
}

impl Scenes {
    /// `board` is the snapshot that is shown now, and `newest` whether the board is still that.
    pub fn view(&self, board: Option<&String>, newest: bool) -> SceneView {
        let state = self.state.lock().unwrap();
        SceneView {
            making: state.making,
            shown: state.shown.as_ref().map(|made| SceneShown {
                asset: made.asset.clone(),
                current: newest && Some(&made.snapshot) == board,
                export_ms: made.export_ms,
                missing_models: made.missing_models.clone(),
            }),
            failed: state.failed.as_ref().map(|(message, snapshot)| SceneFailed {
                message: message.clone(),
                current: snapshot.as_ref() == board,
            }),
        }
    }

    /// Returns false if one is being made already.
    pub fn want(&self) -> bool {
        let new = !std::mem::replace(&mut self.state.lock().unwrap().making, true);
        if new {
            self.wanted.notify_one();
        }
        new
    }

    /// Waits until one is wanted.
    pub async fn next(&self) {
        self.wanted.notified().await;
    }

    /// `board` is the snapshot that is shown now.
    pub fn finish(&self, result: Result<Made, String>, board: Option<String>) {
        let mut state = self.state.lock().unwrap();
        state.making = false;
        match result {
            Err(message) => state.failed = Some((message, board)),
            Ok(made) => {
                state.failed = None;
                state.previous = state.shown.replace(made);
            }
        }
    }

    /// The file, and what keeps it there.
    pub fn file(&self, asset: &str) -> Option<(PathBuf, Arc<TempDir>)> {
        let state = self.state.lock().unwrap();
        let mut known = state.shown.iter().chain(&state.previous);
        known
            .find(|made| made.asset == asset)
            .map(|made| (made.file.clone(), made.dir.clone()))
    }
}
