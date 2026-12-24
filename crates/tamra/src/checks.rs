// SPDX-License-Identifier: GPL-3.0-or-later
//! Rule checks that the browser asks for, one after the other.

use std::sync::{Arc, Mutex};

use tamra_core::bridge::Document;
use tamra_core::checks::{Check, Findings, Severity};
use tokio::sync::Notify;

/// The snapshots of the schematic and the board. DRC looks at both.
pub type Design = [Option<String>; 2];

#[derive(Default)]
pub struct Checks {
    schematic: Mutex<Checked>,
    board: Mutex<Checked>,
    wanted: Notify,
}

#[derive(Default)]
struct Checked {
    check: Check,
    design: Design,
    /// The findings as JSON, by asset id.
    findings: Option<(String, Arc<str>)>,
    /// The ones before, which a browser may still be asking for.
    previous: Option<(String, Arc<str>)>,
}

impl Checks {
    fn of(&self, document: Document) -> &Mutex<Checked> {
        match document {
            Document::Schematic => &self.schematic,
            Document::Board => &self.board,
        }
    }

    /// `design` is what is shown of the project, or `None` where that is not its newest state.
    pub fn view(&self, document: Document, design: Option<&Design>) -> Check {
        let checked = self.of(document).lock().unwrap();
        let mut check = checked.check.clone();
        if let Check::Done { current, .. } = &mut check {
            *current = design.is_some_and(|design| match document {
                Document::Schematic => checked.design[0] == design[0],
                Document::Board => checked.design == *design,
            });
        }
        check
    }

    /// Returns false if the check is running already.
    pub fn want(&self, document: Document) -> bool {
        let mut checked = self.of(document).lock().unwrap();
        if checked.check.is_running() {
            return false;
        }
        checked.check = Check::Running;
        self.wanted.notify_one();
        true
    }

    /// Waits until a check is wanted.
    pub async fn next(&self) -> Document {
        loop {
            for document in [Document::Schematic, Document::Board] {
                if self.of(document).lock().unwrap().check.is_running() {
                    return document;
                }
            }
            self.wanted.notified().await;
        }
    }

    pub fn finish(&self, document: Document, result: Result<(Findings, Design), String>) {
        let mut checked = self.of(document).lock().unwrap();
        let named = result.and_then(|(findings, design)| {
            let json = serde_json::to_string(&findings).map_err(|e| e.to_string())?;
            Ok((crate::render::short_hash(&[json.as_bytes()]), json, findings, design))
        });
        match named {
            Err(message) => checked.check = Check::Failed { message },
            Ok((id, json, findings, design)) => {
                checked.check = Check::Done {
                    findings: id.clone(),
                    errors: findings.count(Severity::Error),
                    warnings: findings.count(Severity::Warning),
                    excluded: findings.count(Severity::Excluded),
                    current: true,
                };
                checked.design = design;
                checked.previous = checked.findings.replace((id, json.into()));
            }
        }
    }

    pub fn findings(&self, id: &str) -> Option<Arc<str>> {
        [&self.schematic, &self.board].into_iter().find_map(|checked| {
            let checked = checked.lock().unwrap();
            let mut known = checked.findings.iter().chain(&checked.previous);
            known.find(|(known, _)| known == id).map(|(_, json)| json.clone())
        })
    }
}
