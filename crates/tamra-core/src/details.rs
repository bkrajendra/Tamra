// SPDX-License-Identifier: GPL-3.0-or-later
//! What a document holds, in words and numbers. Read from the same snapshot as its drawings.

use std::collections::BTreeMap;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Details {
    Schematic(SchematicDetails),
    Board(BoardDetails),
}

#[derive(Debug, Clone, Serialize)]
pub struct SchematicDetails {
    /// By [`SheetView::id`](crate::model::SheetView::id).
    pub sheets: BTreeMap<String, SheetDetails>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetDetails {
    /// The page's size and direction, e.g. `A4 landscape`.
    pub paper: String,
    pub title: String,
    pub date: String,
    pub revision: String,
    pub company: String,
    pub comments: Vec<String>,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDetails {
    /// Width and height of the outline.
    pub size_mm: Option<[f64; 2]>,
    pub thickness_mm: Option<f64>,
    pub copper_layers: usize,
    pub nets: usize,
    pub tracks: usize,
    pub vias: usize,
    pub zones: usize,
    pub parts: Vec<Part>,
}

/// A symbol on a sheet, or a footprint on the board.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: String,
    pub reference: String,
    pub value: String,
    /// The unit shown, for a part drawn in several.
    pub unit: Option<u32>,
    /// `Library:Name` of the symbol or footprint it was made from.
    pub library: String,
    /// The side of the board it is on.
    pub layer: Option<String>,
    pub at_mm: [f64; 2],
    pub rotation_deg: f64,
    pub not_fitted: bool,
    /// Its other fields that hold something, such as the datasheet.
    pub fields: BTreeMap<String, String>,
}
