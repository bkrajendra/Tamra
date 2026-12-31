// SPDX-License-Identifier: GPL-3.0-or-later
//! What a document holds, in words, numbers and places. Read from the same snapshot as its drawings.
//! Places are millimetres as KiCad counts them, y down, which are also the units of its drawings.

use std::collections::BTreeMap;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Details {
    Schematic(SchematicDetails),
    Board(BoardDetails),
}

impl Details {
    /// How many parts are drawn.
    pub fn parts(&self) -> usize {
        match self {
            Self::Schematic(schematic) => schematic.sheets.values().map(|sheet| sheet.parts.len()).sum(),
            Self::Board(board) => board.parts.len(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SchematicDetails {
    /// The names that [`Pin::net`] and the like point into.
    pub nets: Vec<String>,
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
    pub wires: Vec<Wire>,
    /// Labels and power symbols.
    pub labels: Vec<Label>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Wire {
    pub net: Option<usize>,
    pub ends: [[f64; 2]; 2],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub net: Option<usize>,
    pub text: String,
    pub at_mm: [f64; 2],
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDetails {
    /// Width and height of the outline.
    pub size_mm: Option<[f64; 2]>,
    pub thickness_mm: Option<f64>,
    pub copper_layers: usize,
    /// From the front to the back. Empty where the board file names no layers.
    pub stackup: Vec<StackLayer>,
    /// What covers the bare copper, e.g. `ENIG`.
    pub finish: Option<String>,
    /// The names that [`Pin::net`] and the like point into.
    pub nets: Vec<String>,
    pub tracks: Vec<Track>,
    pub vias: Vec<Via>,
    pub zones: usize,
    /// The copper that KiCad filled the zones with.
    pub fills: Vec<Fill>,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackLayer {
    pub name: String,
    pub copper: bool,
    pub thickness_mm: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub net: Option<usize>,
    pub layer: String,
    pub width_mm: f64,
    /// Start and end, with a point between them for an arc.
    pub points: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Via {
    pub net: Option<usize>,
    /// The copper layers it is on.
    pub layers: Vec<String>,
    pub at_mm: [f64; 2],
    pub diameter_mm: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fill {
    pub net: Option<usize>,
    pub layer: String,
    pub points: Vec<[f64; 2]>,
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
    /// The symbols it stands for, by the path KiCad records with a footprint: a symbol's own first,
    /// then those of the part's other units. Empty for a footprint that is not from the schematic.
    pub links: Vec<String>,
    /// The corners of the area it takes up.
    pub outline: Vec<[f64; 2]>,
    pub pins: Vec<Pin>,
}

/// A symbol's pin, or a footprint's pad.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub number: String,
    pub name: String,
    pub net: Option<usize>,
    /// A pin's connection point, or a pad's centre.
    pub at_mm: [f64; 2],
    /// `None` for a pin on a sheet.
    pub pad: Option<Pad>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pad {
    /// Width and height before it is turned.
    pub size_mm: [f64; 2],
    /// Counter-clockwise.
    pub rotation_deg: f64,
    /// The radius of its corners.
    pub corner_mm: f64,
    /// The copper layers it is on.
    pub layers: Vec<String>,
}
