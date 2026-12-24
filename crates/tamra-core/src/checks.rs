// SPDX-License-Identifier: GPL-3.0-or-later
//! What a design tool's own rule checks found.

use serde::Serialize;

/// How far the check of a document is.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Check {
    /// It was not asked for, so nothing is known.
    #[default]
    NotRun,
    Running,
    #[serde(rename_all = "camelCase")]
    Done {
        /// The asset id of the [`Findings`].
        findings: String,
        errors: usize,
        warnings: usize,
        excluded: usize,
        /// The design is still what was checked.
        current: bool,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Findings {
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub severity: Severity,
    /// The rule's fixed name, e.g. `clearance`.
    pub rule: String,
    pub message: String,
    /// The id of the sheet it is on, for a schematic.
    pub sheet: Option<String>,
    pub items: Vec<FoundItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Error,
    Warning,
    /// Someone decided that it does not count.
    Excluded,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundItem {
    pub text: String,
    pub at_mm: Option<[f64; 2]>,
}

impl Check {
    pub fn is_running(&self) -> bool {
        matches!(self, Check::Running)
    }
}

impl Findings {
    pub fn count(&self, severity: Severity) -> usize {
        self.findings.iter().filter(|f| f.severity == severity).count()
    }
}
