// SPDX-License-Identifier: GPL-3.0-or-later
//! KiCad's electrical and design rule checks (ERC and DRC), run on a snapshot.

use std::path::Path;
use std::time::Duration;

use kicad_cli_runner::erc::run_erc;
use kicad_cli_runner::pcb::run_drc;
use kicad_cli_runner::KicadInstall;
use serde::Deserialize;
use tamra_core::checks::{Finding, Findings, FoundItem, Severity};

/// DRC of a large board takes minutes.
const LIMIT: Duration = Duration::from_secs(900);

#[derive(Deserialize)]
struct Report {
    coordinate_units: String,
    /// In an ERC report.
    #[serde(default)]
    sheets: Vec<Sheet>,
    /// In a DRC report, as the two after it.
    #[serde(default)]
    violations: Vec<Violation>,
    #[serde(default)]
    unconnected_items: Vec<Violation>,
    #[serde(default)]
    schematic_parity: Vec<Violation>,
}

#[derive(Deserialize)]
struct Sheet {
    uuid_path: String,
    violations: Vec<Violation>,
}

#[derive(Deserialize)]
struct Violation {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    excluded: bool,
    description: String,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    description: String,
    pos: Option<Position>,
}

#[derive(Deserialize)]
struct Position {
    x: f64,
    y: f64,
}

/// Checks the schematic with `root` as its first sheet. `out` is a folder to work in.
pub async fn erc(install: &KicadInstall, root: &Path, out: &Path) -> Result<Findings, String> {
    let report = out.join("erc.json");
    run_erc(install, root, &report, LIMIT)
        .await
        .map_err(|e| e.to_string())?;
    read(&report).await
}

/// Checks the board, and that it agrees with the schematic beside it if `parity` is set. The zones
/// are checked as they are filled in the file.
pub async fn drc(install: &KicadInstall, board: &Path, parity: bool, out: &Path) -> Result<Findings, String> {
    let report = out.join("drc.json");
    run_drc(install, board, &report, parity, false, LIMIT)
        .await
        .map_err(|e| e.to_string())?;
    read(&report).await
}

async fn read(report: &Path) -> Result<Findings, String> {
    let json = tokio::fs::read(report).await.map_err(|e| e.to_string())?;
    parse(&json)
}

fn parse(json: &[u8]) -> Result<Findings, String> {
    let report: Report =
        serde_json::from_slice(json).map_err(|e| format!("KiCad's report could not be understood: {e}"))?;
    if report.coordinate_units != "mm" {
        return Err(format!("KiCad's report is in {}, not mm", report.coordinate_units));
    }
    let on_sheets = report.sheets.into_iter().flat_map(|s| {
        let sheet = s.uuid_path.trim_end_matches('/').to_owned();
        s.violations.into_iter().map(move |v| finding(v, Some(sheet.clone())))
    });
    let on_board = report
        .violations
        .into_iter()
        .chain(report.unconnected_items)
        .chain(report.schematic_parity)
        .map(|v| finding(v, None));
    let mut findings: Vec<Finding> = on_sheets.chain(on_board).collect();
    findings.sort_by_key(|f| f.severity as u8);
    Ok(Findings { findings })
}

fn finding(violation: Violation, sheet: Option<String>) -> Finding {
    Finding {
        severity: match violation.severity.as_str() {
            _ if violation.excluded => Severity::Excluded,
            "exclusion" => Severity::Excluded,
            "warning" => Severity::Warning,
            // A missing connection has no severity in some versions.
            _ => Severity::Error,
        },
        rule: violation.kind,
        message: violation.description,
        sheet,
        items: violation
            .items
            .into_iter()
            .map(|i| FoundItem {
                text: i.description,
                at_mm: i.pos.map(|p| [p.x, p.y]),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_was_found_on_sheets_worst_first() {
        let json = br#"{"coordinate_units": "mm", "kicad_version": "11.0.0", "sheets": [
            {"path": "/", "uuid_path": "/a", "violations": [
              {"type": "label_dangling", "severity": "warning", "description": "Label not connected",
               "items": [{"description": "Label 'X'", "pos": {"x": 50.8, "y": 46.99}, "uuid": "u"}]}]},
            {"path": "/B/", "uuid_path": "/a/b/", "violations": [
              {"type": "pin_not_connected", "severity": "error", "excluded": true, "description": "Pin", "items": []},
              {"type": "power_pin_not_driven", "severity": "error", "description": "Not driven", "items": []}]}]}"#;
        let found = parse(json).unwrap();
        let rows: Vec<_> = found
            .findings
            .iter()
            .map(|f| (f.severity, f.rule.as_str(), f.sheet.as_deref().unwrap()))
            .collect();
        assert_eq!(
            rows,
            [
                (Severity::Error, "power_pin_not_driven", "/a/b"),
                (Severity::Warning, "label_dangling", "/a"),
                (Severity::Excluded, "pin_not_connected", "/a/b"),
            ]
        );
        assert_eq!(found.findings[1].items[0].at_mm, Some([50.8, 46.99]));
        assert_eq!((found.count(Severity::Error), found.count(Severity::Excluded)), (1, 1));
    }

    #[test]
    fn missing_connections_and_differences_from_the_schematic_count() {
        let json = br#"{"coordinate_units": "mm", "violations": [],
            "unconnected_items": [{"type": "unconnected_items", "severity": "error", "description": "Missing", "items": []}],
            "schematic_parity": [{"type": "missing_footprint", "severity": "warning", "description": "R1", "items": []}]}"#;
        let found = parse(json).unwrap();
        assert_eq!((found.count(Severity::Error), found.count(Severity::Warning)), (1, 1));
        assert!(parse(br#"{"coordinate_units": "mils"}"#).unwrap_err().contains("mils"));
        assert!(parse(b"{").is_err());
    }
}
