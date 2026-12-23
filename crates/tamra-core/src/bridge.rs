// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of the viewer bridge, described in docs/bridge.md.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub const PROTOCOL: &str = "tamra.viewer.bridge/v1";

/// The file by which a publisher finds a running Tamra.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub protocol: String,
    pub instance_id: String,
    pub port: u16,
    pub credential: String,
    pub project: ProjectRef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRef {
    pub dir: PathBuf,
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attach {
    pub protocol: String,
    pub publisher_id: String,
    pub client: Client,
}

#[derive(Debug, Deserialize)]
pub struct Client {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Document {
    /// The project's root sheet.
    Schematic,
    Board,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub protocol: String,
    pub publisher_id: String,
    pub sequence: u64,
    pub document: Document,
    pub state: DocumentState,
    #[serde(default)]
    pub operations: Vec<Operation>,
    /// Operations left out because too many came at once.
    #[serde(default)]
    pub missed: u64,
}

/// How the open document compares with its file.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase")]
pub enum DocumentState {
    Unsaved {
        content: Arc<str>,
    },
    Saved,
    /// Closed or read again, so unsaved changes are gone.
    Reverted,
    /// There are unsaved changes that the publisher cannot supply.
    Unavailable {
        message: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Operation {
    pub tool: String,
    #[serde(default)]
    pub summary: String,
    pub status: Outcome,
    #[serde(default)]
    pub objects: Vec<String>,
    pub at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Applied, and read back as planned.
    Verified,
    Applied,
    Failed,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detach {
    pub publisher_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_shared_example() {
        let text = include_str!("../../../tests/fixtures/bridge/event.json");
        let event: Event = serde_json::from_str(text).unwrap();
        assert_eq!((event.protocol.as_str(), event.sequence), (PROTOCOL, 7));
        assert_eq!(event.document, Document::Board);
        assert!(matches!(event.state, DocumentState::Unsaved { content } if content.starts_with("(kicad_pcb")));
        assert_eq!(event.operations[0].status, Outcome::Verified);
    }
}
