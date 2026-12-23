// SPDX-License-Identifier: GPL-3.0-or-later
//! The project as the browser API returns it. Nothing here depends on KiCad's own structures.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    pub name: String,
    /// Content hash of the snapshot everything below was made from.
    pub snapshot: String,
    pub exporter: Exporter,
    pub schematic: Section<SheetView>,
    pub board: Section<LayerView>,
}

/// The program that draws the design.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Exporter {
    /// Still being looked for.
    Searching,
    Available {
        name: String,
        version: String,
    },
    Missing {
        message: String,
    },
}

/// One kind of document and how far its export is.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section<T> {
    pub status: Status,
    pub items: Vec<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    /// The project has no such document.
    Absent,
    Rendering,
    #[serde(rename_all = "camelCase")]
    Ready {
        export_ms: u64,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub file: String,
    pub page: String,
    pub depth: usize,
    /// The drawing's asset id, once there is one.
    pub asset: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerView {
    /// The layer's fixed name, e.g. `F.SilkS`.
    pub id: String,
    /// The name people see, e.g. `F.Silkscreen`.
    pub name: String,
    pub copper: bool,
    pub asset: Option<String>,
}
