// SPDX-License-Identifier: GPL-3.0-or-later
//! The board in three dimensions. It takes long to make, so it is made only when asked for.

use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneView {
    pub making: bool,
    /// The newest one there is, which may be older than the design.
    pub shown: Option<SceneShown>,
    /// Why the last try gave none.
    pub failed: Option<SceneFailed>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneShown {
    /// The asset id of the GLB file.
    pub asset: String,
    /// The board is still what this was made from.
    pub current: bool,
    pub export_ms: u64,
    /// The files of the 3D models that were not found, as the board names them.
    pub missing_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SceneFailed {
    pub message: String,
    /// The board is still the one it failed for.
    pub current: bool,
}
