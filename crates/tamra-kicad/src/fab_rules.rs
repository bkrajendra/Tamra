// SPDX-License-Identifier: GPL-3.0-or-later
//! The limits of a fab beside the rules that KiCad's DRC goes by: which rules allow more than the fab
//! does, how to change them with `pcb_rules_plan`, and what DRC does not check.
//!
//! Tried with KiCad 11.0.0: a custom rule also wins over a minimum of the board where it allows more,
//! and holes that are too close are only a warning until the project says otherwise.

use std::path::Path;

use kicad_domain::rules::{ConstraintKind, CustomRule};
use kicad_sexpr::dru::parse_dru;
use serde_json::{json, Map, Value};
use tamra_core::fab::{Kind, Profile};

/// What DRC would do for the fab, with the project's rules as they are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compared {
    /// Where the rules allow what the fab does not, in words for the user. They may name a rule.
    pub looser: Vec<String>,
    /// The arguments of `pcb_rules_plan` that repair this, without the session. It holds only numbers
    /// and Tamra's own words. `None` where nothing is to be changed, or only by hand.
    pub plan: Option<Value>,
    /// Limits of the fab that DRC does not check.
    pub unchecked: Vec<&'static str>,
}

/// A minimum of the board.
struct Minimum {
    key: &'static str,
    /// What `pcb_rules_plan` calls it.
    argument: &'static str,
    label: &'static str,
    /// What KiCad takes where the project says nothing.
    default: f64,
    /// DRC's name for the check.
    check: &'static str,
    /// The custom rules that can replace it.
    constraint: Option<ConstraintKind>,
    /// The limits it stands for. The smallest one counts, because it is for all of them.
    limits: &'static [Kind],
}

const MINIMUMS: [Minimum; 8] = [
    Minimum {
        key: "min_track_width",
        argument: "track_width_mm",
        label: "Track width",
        default: 0.2,
        check: "track_width",
        constraint: Some(ConstraintKind::TrackWidth),
        limits: &[Kind::TrackWidth],
    },
    Minimum {
        key: "min_clearance",
        argument: "clearance_mm",
        label: "Clearance",
        default: 0.0,
        check: "clearance",
        constraint: Some(ConstraintKind::Clearance),
        limits: &[Kind::TrackGap],
    },
    Minimum {
        key: "min_via_diameter",
        argument: "via_diameter_mm",
        label: "Via diameter",
        default: 0.5,
        check: "via_diameter",
        constraint: Some(ConstraintKind::ViaDiameter),
        limits: &[Kind::ViaDiameter],
    },
    Minimum {
        key: "min_via_annular_width",
        argument: "via_annular_mm",
        label: "Copper around a via hole",
        default: 0.1,
        check: "annular_width",
        constraint: Some(ConstraintKind::AnnularWidth),
        limits: &[Kind::ViaRing],
    },
    Minimum {
        key: "min_through_hole_diameter",
        argument: "through_hole_mm",
        label: "Hole",
        default: 0.3,
        check: "drill_out_of_range",
        constraint: Some(ConstraintKind::HoleSize),
        limits: &[Kind::Hole, Kind::ViaHole],
    },
    Minimum {
        key: "min_hole_to_hole",
        argument: "hole_to_hole_mm",
        label: "Hole to hole",
        default: 0.25,
        check: "hole_to_hole",
        constraint: None,
        limits: &[Kind::ViaHoleToHole, Kind::PadHoleToHole],
    },
    Minimum {
        key: "min_copper_edge_clearance",
        argument: "copper_edge_mm",
        label: "Copper to the board edge",
        default: 0.5,
        check: "copper_edge_clearance",
        constraint: Some(ConstraintKind::EdgeClearance),
        limits: &[Kind::CopperToEdge],
    },
    Minimum {
        key: "min_hole_clearance",
        argument: "hole_clearance_mm",
        label: "Hole to copper",
        default: 0.25,
        check: "hole_clearance",
        constraint: Some(ConstraintKind::HoleClearance),
        limits: &[Kind::ViaHoleToCopper, Kind::NpthToCopper, Kind::InnerViaHoleToCopper],
    },
];

/// A limit that only some objects have, which takes a rule of its own.
struct Special {
    name: &'static str,
    label: &'static str,
    condition: &'static str,
    constraint: ConstraintKind,
    /// The largest one counts, so that the rule is enough for all layers.
    limits: &'static [Kind],
}

const SPECIAL: [Special; 3] = [
    Special {
        name: "fab: copper around pad holes",
        label: "Copper around a plated pad hole",
        condition: "A.Pad_Type == 'Through-hole'",
        constraint: ConstraintKind::AnnularWidth,
        limits: &[Kind::PadRing],
    },
    Special {
        name: "fab: pad holes to copper",
        label: "Plated pad hole to copper",
        condition: "A.Pad_Type == 'Through-hole'",
        constraint: ConstraintKind::HoleClearance,
        limits: &[Kind::PadHoleToCopper, Kind::InnerPadHoleToCopper],
    },
    Special {
        name: "fab: between SMD pads",
        label: "SMD pad to pad",
        condition: "A.Pad_Type == 'SMD' && B.Pad_Type == 'SMD'",
        constraint: ConstraintKind::Clearance,
        limits: &[Kind::SmdPadGap],
    },
];

const UNCHECKED: [(Kind, &str); 9] = [
    (Kind::NpthPadRing, "copper around unplated pad holes"),
    (Kind::PlatedSlotWidth, "width of plated slots"),
    (Kind::NpthSlotWidth, "width of unplated slots"),
    (Kind::CopperToVCut, "copper to a V-cut"),
    (Kind::MaskWeb, "solder mask between openings"),
    (Kind::MaskToCopper, "mask opening to copper"),
    (Kind::SilkLine, "silkscreen lines"),
    (Kind::SilkHeight, "height of silkscreen texts"),
    (Kind::SilkToPad, "silkscreen to pads"),
];

/// What to call the limits that share a minimum of the board with others, where they need more than it.
const MORE: [(Kind, &str); 7] = [
    (Kind::Hole, "size of holes for parts"),
    (Kind::ViaHole, "size of via holes"),
    (Kind::ViaHoleToHole, "via hole to via hole"),
    (Kind::PadHoleToHole, "pad hole to pad hole"),
    (Kind::ViaHoleToCopper, "via holes to copper"),
    (Kind::NpthToCopper, "unplated holes to copper"),
    (Kind::InnerViaHoleToCopper, "via holes to copper on inner layers"),
];

/// Reads the rules of the project `name` in `dir`. Blocks.
pub fn of_project(profile: &Profile, dir: &Path, name: &str) -> Result<Compared, String> {
    let read = |extension: &str| {
        let file = dir.join(format!("{name}.{extension}"));
        match std::fs::read_to_string(&file) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{name}.{extension} could not be read: {e}")),
        }
    };
    compare(profile, read("kicad_pro")?.as_deref(), read("kicad_dru")?.as_deref())
}

fn compare(profile: &Profile, project: Option<&str>, custom: Option<&str>) -> Result<Compared, String> {
    let project: Value = match project {
        Some(text) => serde_json::from_str(text).map_err(|e| format!("The project file could not be read: {e}"))?,
        None => Value::Null,
    };
    let custom = parse_dru(custom.unwrap_or_default())
        .map_err(|e| format!("The project's custom rules could not be read: {e}"))?;
    let settings = &project["board"]["design_settings"];
    let limit = |kinds: &[Kind], pick: fn(f64, f64) -> f64| {
        let limits = kinds.iter().filter_map(|k| profile.limit(*k)).map(|l| l.min);
        limits.reduce(pick)
    };

    let mut looser = vec![];
    let (mut minimums, mut severities, mut rules) = (Map::new(), Map::new(), vec![]);
    for minimum in &MINIMUMS {
        let Some(needed) = limit(minimum.limits, f64::min) else {
            continue;
        };
        let now = settings["rules"][minimum.key].as_f64().unwrap_or(minimum.default);
        if less(now, needed) {
            looser.push(format!(
                "{}: the project allows {now} mm, the fab needs {needed} mm.",
                minimum.label
            ));
            minimums.insert(minimum.argument.to_owned(), json!(needed));
        }
        let usual = if minimum.check == "hole_to_hole" {
            "warning"
        } else {
            "error"
        };
        let severity = settings["rule_severities"][minimum.check].as_str().unwrap_or(usual);
        if severity != "error" {
            looser.push(format!("{}: DRC does not count this as an error.", minimum.label));
            severities.insert(minimum.check.to_owned(), json!("error"));
        }
        let others = custom.iter().filter(|r| !SPECIAL.iter().any(|s| is_set(r, s)));
        looser.extend(
            others
                .filter(|r| allows_less(r, minimum.constraint, needed))
                .map(|r| format!("The project's own rule “{}” allows less than {needed} mm.", r.name)),
        );
    }
    for special in &SPECIAL {
        let Some(needed) = limit(special.limits, f64::max) else {
            continue;
        };
        let set = custom.iter().rfind(|r| is_set(r, special));
        if set.is_none_or(|r| r.layer.is_some() || allows_less(r, Some(special.constraint), needed)) {
            looser.push(format!(
                "{}: there is no rule for the fab's {needed} mm.",
                special.label
            ));
            rules.push(json!({
                "name": special.name,
                "condition": special.condition,
                "constraints": [{ "kind": special.constraint.keyword(), "min": needed }],
                "severity": "error",
            }));
        }
    }
    let mut unchecked: Vec<_> = UNCHECKED
        .iter()
        .filter(|(kind, _)| profile.limit(*kind).is_some())
        .map(|(_, label)| *label)
        .collect();
    // A minimum is for all its objects, so those that need more than the smallest limit are left.
    for (kind, label) in MORE {
        let Some(own) = profile.limit(kind) else { continue };
        let shared = MINIMUMS.iter().find(|m| m.limits.contains(&kind));
        let set = shared.and_then(|m| limit(m.limits, f64::min));
        if set.is_some_and(|set| less(set, own.min)) {
            unchecked.push(label);
        }
    }
    if profile.board_size.is_some() {
        unchecked.push("board size");
    }
    if profile.board_thickness.is_some() {
        unchecked.push("board thickness");
    }

    let mut plan = Map::new();
    for (argument, value, empty) in [
        ("severities", json!(severities), severities.is_empty()),
        ("custom_rules", json!(rules), rules.is_empty()),
        ("minimums", json!(minimums), minimums.is_empty()),
    ] {
        if !empty {
            plan.insert(argument.to_owned(), value);
        }
    }
    Ok(Compared {
        looser,
        plan: (!plan.is_empty()).then_some(Value::Object(plan)),
        unchecked,
    })
}

/// KiCad counts in nanometres.
fn less(a: f64, b: f64) -> bool {
    a < b - 0.000_000_5
}

fn is_set(rule: &CustomRule, special: &Special) -> bool {
    rule.name == special.name && rule.condition == special.condition
}

fn allows_less(rule: &CustomRule, kind: Option<ConstraintKind>, needed: f64) -> bool {
    let mut of_kind = rule.constraints.iter().filter(|c| Some(c.kind) == kind);
    let quiet = rule.severity.as_deref().is_some_and(|s| s != "error");
    of_kind.any(|c| c.min.is_some_and(|min| quiet || less(min as f64 / 1e6, needed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamra_core::fab::shipped;

    fn profile(id: &str) -> Profile {
        shipped().into_iter().find(|p| p.id == id).unwrap()
    }

    /// The project with the plan carried out, as `kicad-ai-mcp` does.
    fn carried_out(plan: &Value) -> (String, String) {
        let mut rules = Map::new();
        for minimum in &MINIMUMS {
            if let Some(value) = plan["minimums"].get(minimum.argument) {
                rules.insert(minimum.key.to_owned(), value.clone());
            }
        }
        let settings = json!({ "rules": rules, "rule_severities": plan["severities"] });
        let project = json!({ "board": { "design_settings": settings } }).to_string();
        let custom = plan["custom_rules"].as_array().into_iter().flatten().map(|r| {
            let limit = &r["constraints"][0];
            let (kind, min) = (limit["kind"].as_str().unwrap(), &limit["min"]);
            format!(
                "(rule {} (condition \"{}\") (constraint {kind} (min {min}mm)) (severity error))\n",
                r["name"],
                r["condition"].as_str().unwrap()
            )
        });
        (project, format!("(version 1)\n{}", custom.collect::<String>()))
    }

    #[test]
    fn the_plan_leaves_nothing_looser_than_the_fab() {
        for profile in shipped() {
            let before = compare(&profile, None, None).unwrap();
            assert!(!before.looser.is_empty());
            let (project, custom) = carried_out(&before.plan.unwrap());
            let after = compare(&profile, Some(&project), Some(&custom)).unwrap();
            assert_eq!((after.looser, after.plan), (vec![], None), "{}", profile.id);
            assert_eq!(after.unchecked, before.unchecked);
        }
    }

    #[test]
    fn keeps_rules_that_are_stricter() {
        let plan = compare(&profile("jlcpcb-2-layer"), None, None).unwrap().plan.unwrap();
        // KiCad's own minimums are enough for all others.
        assert_eq!(plan["minimums"], json!({ "clearance_mm": 0.1 }));
        assert_eq!(plan["severities"], json!({ "hole_to_hole": "error" }));
        assert_eq!(plan["custom_rules"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn names_what_lets_a_bad_board_pass() {
        let fab = profile("pcb-power-2-layer");
        let settings = |settings: Value| json!({ "board": { "design_settings": settings } }).to_string();
        let project = settings(json!({
            "rules": { "min_track_width": 0.1, "min_clearance": 0.15, "min_via_annular_width": 0.15 },
            "rule_severities": { "clearance": "ignore" },
        }));
        let custom =
            "(version 1)\n(rule \"tight\" (condition \"A.NetClass == 'BGA'\") (constraint clearance (min 0.08mm)))\n\
                      (rule wide (constraint track_width (min 1mm) (opt 2mm)))";
        let found = compare(&fab, Some(&project), Some(custom)).unwrap();
        assert_eq!(
            found.looser,
            [
                "Track width: the project allows 0.1 mm, the fab needs 0.15 mm.",
                "Clearance: DRC does not count this as an error.",
                "The project's own rule “tight” allows less than 0.15 mm.",
            ]
        );
        let plan = json!({ "minimums": { "track_width_mm": 0.15 }, "severities": { "clearance": "error" } });
        assert_eq!(found.plan, Some(plan));
        assert!(compare(&fab, Some("{"), None).is_err());
        assert!(compare(&fab, None, Some("(rule")).is_err());
    }

    #[test]
    fn a_rule_of_the_fab_has_to_say_what_it_should() {
        let fab = profile("jlcpcb-2-layer");
        let count = |rule: &str| {
            let found = compare(&fab, None, Some(&format!("(version 1)\n{rule}"))).unwrap();
            found.plan.unwrap()["custom_rules"].as_array().map_or(0, Vec::len)
        };
        let rule = |condition: &str, rest: &str| {
            format!(
                "(rule \"fab: copper around pad holes\" (condition \"{condition}\") (constraint annular_width {rest})"
            )
        };
        assert_eq!(count(&rule(SPECIAL[0].condition, "(min 0.18mm))")), 2);
        assert_eq!(count(&rule(SPECIAL[0].condition, "(min 0.1mm))")), 3);
        assert_eq!(count(&rule(SPECIAL[0].condition, "(min 0.18mm)) (severity ignore)")), 3);
        assert_eq!(count(&rule("A.Pad_Type == 'SMD'", "(min 0.18mm))")), 3);
    }

    #[test]
    fn says_which_limits_are_stricter_than_the_shared_minimum() {
        let unchecked = |id: &str| compare(&profile(id), None, None).unwrap().unchecked;
        assert!(unchecked("pcbway-4-layer").contains(&"unplated holes to copper"));
        assert!(!unchecked("pcbway-2-layer").contains(&"unplated holes to copper"));
        for fab in ["pcbway-2-layer", "jlcpcb-4-layer"] {
            assert!(unchecked(fab).contains(&"pad hole to pad hole"), "{fab}");
        }
    }
}
