// SPDX-License-Identifier: GPL-3.0-or-later
//! What a review found. The reviewer writes it as JSON into its answer, and Tamra checks that the
//! parts, pins and nets it names are in the design.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tamra_core::details::{Details, Part};
use tamra_kicad::Loaded;

/// The language of the block in the answer.
const BLOCK: &str = "```findings";
const MOST: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    pub findings: Vec<Finding>,
    /// What the reviewer did not look at.
    #[serde(default)]
    pub not_checked: Vec<String>,
    /// Findings about something that is not in the design, with the reason. Tamra adds it.
    #[serde(default)]
    pub dropped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    /// Empty if it is about the whole design.
    #[serde(default)]
    pub places: Vec<Place>,
    /// A document with its page, or an address. Without it the finding is only suspected.
    #[serde(default)]
    pub evidence: Option<String>,
    /// How somebody else can check it.
    #[serde(default)]
    pub check: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// The board will not work, or not safely.
    Must,
    Should,
    Could,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Pin { part: String, pin: String },
    Part { part: String },
    Net { net: String },
}

/// Reads the last block with findings of an answer.
pub fn read(answer: &str) -> Result<Findings, String> {
    let (_, rest) = answer.rsplit_once(BLOCK).ok_or("there is none")?;
    // A JSON text has no line that begins with this.
    let block = rest.split_once("\n```").map_or(rest, |(block, _)| block);
    let mut found: Findings = serde_json::from_str(block).map_err(|e| e.to_string())?;
    found.findings.truncate(MOST);
    found.dropped.clear();
    for finding in &mut found.findings {
        for text in [&mut finding.evidence, &mut finding.check] {
            *text = text.take().filter(|t| !t.trim().is_empty());
        }
    }
    Ok(found)
}

/// The names in a design.
#[derive(Debug, Default)]
pub struct Names {
    /// The numbers and names of the pins, by the part's reference. Empty if they are not known.
    parts: BTreeMap<String, BTreeSet<String>>,
    /// Empty if they are not known.
    nets: BTreeSet<String>,
}

impl Names {
    pub fn of(loaded: &Loaded) -> Self {
        let mut names = Self::default();
        let sheets = loaded.sheets.as_ref().and_then(|s| s.as_ref().ok());
        let layers = loaded.layers.as_ref().and_then(|l| l.as_ref().ok());
        let documents = [
            sheets.and_then(|s| s.details.as_ref()),
            layers.and_then(|l| l.details.as_ref()),
        ];
        for details in documents.into_iter().flatten() {
            match details {
                Details::Schematic(schematic) => {
                    schematic.sheets.values().for_each(|sheet| names.add(&sheet.parts));
                    names.nets.extend(schematic.nets.iter().cloned());
                }
                Details::Board(board) => {
                    names.add(&board.parts);
                    names.nets.extend(board.nets.iter().cloned());
                }
            }
        }
        names.nets.remove("");
        names
    }

    fn add(&mut self, parts: &[Part]) {
        for part in parts {
            let pins = self.parts.entry(part.reference.clone()).or_default();
            pins.extend(part.pins.iter().flat_map(|p| [p.number.clone(), p.name.clone()]));
        }
    }

    /// Why a place is not in the design.
    fn missing(&self, place: &Place) -> Option<String> {
        match place {
            Place::Part { .. } | Place::Pin { .. } if self.parts.is_empty() => None,
            Place::Net { net } => {
                // `EN` is also the net `/Power/EN`, as people call it.
                let is_it = |known: &String| known == net || known.rsplit('/').next() == Some(net);
                let known = self.nets.is_empty() || self.nets.iter().any(is_it);
                (!known).then(|| format!("there is no net {net}"))
            }
            Place::Part { part } | Place::Pin { part, .. } if !self.parts.contains_key(part) => {
                Some(format!("there is no part {part}"))
            }
            Place::Pin { part, pin } if !self.parts[part].contains(pin) => Some(format!("{part} has no pin {pin}")),
            _ => None,
        }
    }

    /// Takes out what is not in the design. A finding stays if one of its places is.
    pub fn check(&self, found: &mut Findings) {
        let mut dropped = vec![];
        found.findings.retain_mut(|finding| {
            let named = !finding.places.is_empty();
            let mut why = vec![];
            finding.places.retain(|place| {
                let missing = self.missing(place);
                why.extend(missing.clone());
                missing.is_none()
            });
            let stays = !named || !finding.places.is_empty();
            if !stays {
                dropped.push(format!("{}: {}", finding.title, why.join(", ")));
            }
            stays
        });
        found.dropped = dropped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"I looked at it.

```findings
{ "findings": [
  { "severity": "must", "title": "Enable floats", "detail": "It has no pull-up.",
    "places": [{ "part": "U1", "pin": "7" }, { "net": "EN" }], "evidence": "DS123, page 4", "check": "Measure it." },
  { "severity": "should", "title": "Wrong part", "places": [{ "part": "U9" }], "evidence": " " },
  { "severity": "could", "title": "No such pin", "places": [{ "part": "U1", "pin": "99" }, { "part": "U1" }] },
  { "severity": "could", "title": "The brief wants a switch" }
], "notChecked": ["The antenna"] }
```
Done."#;

    #[test]
    fn what_is_not_in_the_design_is_dropped_and_told() {
        let names = Names {
            parts: [("U1".into(), ["7".into(), "EN".into()].into())].into(),
            nets: ["/Power/EN".into()].into(),
        };
        let mut found = read(ANSWER).unwrap();
        names.check(&mut found);
        let left: Vec<_> = found
            .findings
            .iter()
            .map(|f| (f.title.as_str(), f.places.len()))
            .collect();
        assert_eq!(
            left,
            [
                ("Enable floats", 2),
                ("No such pin", 1),
                ("The brief wants a switch", 0)
            ]
        );
        assert_eq!(found.dropped, ["Wrong part: there is no part U9"]);
        assert_eq!(found.not_checked, ["The antenna"]);

        let of = |place: Place| names.missing(&place).is_none();
        let net = |net: &str| Place::Net { net: net.into() };
        assert!(of(net("/Power/EN")) && of(net("EN")) && !of(net("N")) && !of(net("Power")));
        for place in [net("EN"), Place::Part { part: "U9".into() }] {
            assert!(Names::default().missing(&place).is_none(), "nobody knows the names");
        }
    }

    #[test]
    fn evidence_of_blanks_is_none_and_a_broken_block_is_told() {
        assert_eq!(read(ANSWER).unwrap().findings[1].evidence, None);
        assert!(read("Nothing to say.").is_err());
        assert!(read("```findings\n{ \"findings\": [\n```").is_err());
        // The last one counts, also if the answer was cut off after it.
        let again = format!("{ANSWER}\n```findings\n{{ \"findings\": [] }}");
        assert_eq!(read(&again).unwrap().findings, []);
    }
}
