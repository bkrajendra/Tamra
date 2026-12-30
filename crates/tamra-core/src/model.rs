// SPDX-License-Identifier: GPL-3.0-or-later
//! The project as the browser API returns it. Nothing here depends on KiCad's own structures.

use serde::Serialize;

use crate::bridge::{Document, Outcome};
use crate::checks::Check;
use crate::scene::SceneView;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    pub name: String,
    pub exporter: Exporter,
    pub schematic: Section<SheetView>,
    pub board: Section<LayerView>,
    pub scene: SceneView,
    pub live: LiveView,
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
    /// Whether the drawings show the newest state known.
    pub update: Update,
    /// The drawings show changes that are not in the project's files.
    pub unsaved: bool,
    /// Content hash of the files the drawings were made from.
    pub snapshot: Option<String>,
    /// The asset id of what the document holds, as JSON (see [`crate::details`]).
    pub details: Option<String>,
    /// How many parts it has.
    pub parts: usize,
    /// KiCad's ERC of the schematic, or its DRC of the board.
    pub check: Check,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Update {
    Current,
    /// Newer drawings are being made.
    Updating,
    /// The drawings are older than the design, and will stay so until something changes.
    Stale {
        message: String,
    },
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
    /// The same drawing with the page's frame and title block.
    pub framed: Option<String>,
    /// Its left, top, width and height, in the millimetres that places are given in.
    pub view_box: Option<[f64; 4]>,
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
    /// The colour KiCad draws it in, as `#RRGGBB`.
    pub color: Option<String>,
    /// Its left, top, width and height, in the millimetres that places are given in.
    pub view_box: Option<[f64; 4]>,
}

/// The design tools connected over the bridge, and what they did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    pub connection: Connection,
    /// Newest first.
    pub activity: Vec<Activity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    None,
    Connected,
    /// A tool that was connected stopped answering.
    Lost,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: u64,
    pub document: Document,
    pub tool: String,
    pub summary: String,
    pub status: Outcome,
    pub objects: Vec<String>,
    /// When the tool finished, in UTC (RFC 3339).
    pub at: String,
    pub kept: Kept,
}

/// What became of an operation's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kept {
    Unsaved,
    Saved,
    /// The document was closed or read again without saving.
    Discarded,
}
