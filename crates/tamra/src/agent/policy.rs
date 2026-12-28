// SPDX-License-Identifier: GPL-3.0-or-later
//! Which tool runs, which one asks and which one is refused.

use std::path::{Component, Path, PathBuf};

use super::{Access, Kind, Tool};

pub const KICAD: &str = "kicad-ai-mcp";
pub const PARTS: &str = "pcbparts";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    Run,
    Ask,
    Refuse(&'static str),
}

const ONLY_LOOKS: &str = "This conversation may only look at the project.";
const AS_TEXT: &str = "KiCad files are not edited as text. Use the tools of kicad-ai-mcp.";

/// The tools of `kicad-ai-mcp` 0.25.0 that change neither the design nor a file of the project.
/// A plan only describes a change. A tool that is not here asks.
const READING: &[&str] = &[
    "bom_get",
    "bom_review",
    "checkpoint_diff",
    "checkpoint_list",
    "design_readiness",
    "fp_get",
    "fp_search",
    "job_status",
    "job_wait",
    "journal_list",
    "lib_check",
    "lib_import_plan",
    "parts_lookup",
    "pcb_autoroute_plan",
    "pcb_connectivity",
    "pcb_diff_pair_plan",
    "pcb_diff_pairs",
    "pcb_estimate",
    "pcb_footprint_attrs_plan",
    "pcb_footprint_edit_plan",
    "pcb_footprint_update_plan",
    "pcb_get_footprint",
    "pcb_impedance",
    "pcb_info",
    "pcb_intent",
    "pcb_intent_plan",
    "pcb_length_match_plan",
    "pcb_list_drawings",
    "pcb_list_footprints",
    "pcb_list_nets",
    "pcb_list_tracks",
    "pcb_mechanical_info",
    "pcb_move_plan",
    "pcb_outline_plan",
    "pcb_place_plan",
    "pcb_repair_plan",
    "pcb_review",
    "pcb_route_plan",
    "pcb_rules",
    "pcb_rules_plan",
    "pcb_run_drc",
    "pcb_silk_plan",
    "pcb_silk_tidy_plan",
    "pcb_stackup_plan",
    "pcb_stitch_plan",
    "pcb_track_edit_plan",
    "pcb_update_from_schematic_plan",
    "pcb_zone_edit_plan",
    "pcb_zone_plan",
    "sch_annotate_plan",
    "sch_arrange_plan",
    "sch_declutter_plan",
    "sch_describe_layout",
    "sch_draw_plan",
    "sch_edit_items_plan",
    "sch_footprint_plan",
    "sch_get_netlist",
    "sch_get_symbol_pins",
    "sch_hierarchy",
    "sch_label_plan",
    "sch_list_symbols",
    "sch_page_plan",
    "sch_pin_net_plan",
    "sch_plan_changes",
    "sch_reconnect_plan",
    "sch_repair_plan",
    "sch_review",
    "sch_run_erc",
    "sch_set_fields_plan",
    "sch_sheet_plan",
    "sch_shift_plan",
    "sch_tidy_plan",
    "sch_wire_plan",
    "session_list_documents",
    "session_status",
    "sym_get",
    "sym_search",
];

/// Decides for an agent that works in `dir`. It is no sandbox: a program that does not ask is not
/// stopped here.
pub fn decide(access: Access, dir: &Path, tool: &Tool) -> Verdict {
    if tool.kind == Kind::Write && tool.files.iter().any(|file| is_design(file)) {
        return Verdict::Refuse(AS_TEXT);
    }
    let harmless = match &tool.kind {
        Kind::Read => !tool.files.is_empty() && tool.files.iter().all(|file| is_inside(dir, file)),
        Kind::Mcp(server) if server == KICAD => READING.contains(&tool.name.as_str()),
        Kind::Mcp(server) => server == PARTS,
        Kind::Write | Kind::Shell | Kind::Other => false,
    };
    match access {
        _ if harmless => Verdict::Run,
        Access::Look => Verdict::Refuse(ONLY_LOOKS),
        Access::Ask => Verdict::Ask,
    }
}

/// Also with what Windows leaves out of a name, such as a dot at its end.
fn is_design(file: &Path) -> bool {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.to_ascii_lowercase().contains(".kicad_")
}

/// Follows links, so that one inside the project does not lead out of it unnoticed.
fn is_inside(dir: &Path, file: &Path) -> bool {
    if file.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    let real = |path: PathBuf| path.canonicalize().ok();
    match (real(dir.to_owned()), real(dir.join(file))) {
        (Some(dir), Some(file)) => file.starts_with(dir),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(kind: Kind, name: &str, file: Option<&Path>) -> Tool {
        Tool {
            kind,
            name: name.into(),
            files: file.map(Path::to_owned).into_iter().collect(),
            input: Default::default(),
        }
    }

    #[test]
    fn reading_runs_changing_asks_and_an_unknown_tool_is_no_reading() {
        let dir = tempfile::tempdir().unwrap();
        let of = |access, kind, name: &str| decide(access, dir.path(), &tool(kind, name, None));
        let kicad = || Kind::Mcp(KICAD.into());
        for access in [Access::Look, Access::Ask] {
            assert_eq!(of(access, kicad(), "sch_list_symbols"), Verdict::Run);
            assert_eq!(of(access, kicad(), "sch_wire_plan"), Verdict::Run);
        }
        let changing = [
            (kicad(), "sch_apply_plan"),
            (kicad(), "sch_set_field"),
            (kicad(), "checkpoint_restore"),
            (kicad(), "readiness_accept"),
            (kicad(), "something_new"),
            // Another server may name its tools like ours.
            (Kind::Mcp("other".into()), "sch_list_symbols"),
            (Kind::Shell, "Bash"),
            (Kind::Other, "Unheard"),
            (Kind::Read, "without a file"),
        ];
        for (kind, name) in changing {
            assert_eq!(of(Access::Ask, kind.clone(), name), Verdict::Ask, "{name}");
            assert_eq!(of(Access::Look, kind, name), Verdict::Refuse(ONLY_LOOKS), "{name}");
        }
    }

    #[test]
    fn files_are_read_in_the_project_and_the_design_is_not_written_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(project.join("notes.md"), "").unwrap();
        std::fs::write(dir.path().join("secret"), "").unwrap();
        let of = |kind, file: &Path| decide(Access::Ask, &project, &tool(kind, "t", Some(file)));
        assert_eq!(of(Kind::Read, Path::new("notes.md")), Verdict::Run);
        assert_eq!(of(Kind::Read, &project.join("notes.md")), Verdict::Run);
        assert_eq!(of(Kind::Read, Path::new("../secret")), Verdict::Ask);
        assert_eq!(of(Kind::Read, &dir.path().join("secret")), Verdict::Ask);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret"), project.join("link")).unwrap();
            assert_eq!(of(Kind::Read, Path::new("link")), Verdict::Ask);
        }
        assert_eq!(of(Kind::Write, Path::new("notes.md")), Verdict::Ask);
        for file in ["a.kicad_sch", "b/a.KICAD_PCB", "a.kicad_pro.", "a.kicad_sch::$DATA"] {
            assert_eq!(of(Kind::Write, Path::new(file)), Verdict::Refuse(AS_TEXT), "{file}");
        }
    }
}
