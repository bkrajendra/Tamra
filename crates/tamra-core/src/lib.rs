// SPDX-License-Identifier: GPL-3.0-or-later
//! What the viewer knows about a design, whatever tool it came from: immutable snapshots of the
//! source files, and the project as the browser sees it.

pub mod back;
pub mod bridge;
pub mod checks;
pub mod compare;
pub mod details;
pub mod fab;
pub mod history;
pub mod model;
pub mod scene;
pub mod snapshot;

pub use snapshot::{hex, Snapshot, SnapshotError, SourceFile};
