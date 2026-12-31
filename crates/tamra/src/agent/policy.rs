// SPDX-License-Identifier: GPL-3.0-or-later
//! Which tool runs, which one asks and which one is refused.

use std::path::Path;

use super::design::{is_inside, Design, KICAD};
use super::{Access, Kind, Tool};

pub const PARTS: &str = "pcbparts";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    Run,
    Ask,
    Refuse(&'static str),
}

const ONLY_LOOKS: &str = "This conversation may only look at the project.";
const AS_TEXT: &str = "KiCad files are not edited as text. Use the tools of kicad-ai-mcp.";
const SAVE_FIRST: &str =
    "Save the schematic and the board first (sch_save, pcb_save), because this is about the saved files.";
const CHECKPOINT_FIRST: &str =
    "Make a checkpoint of the project first (checkpoint_create) and wait for it. Then try this again.";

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
    "job_cancel",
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
    "pcb_render",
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
    "sch_render",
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

/// Decides for an agent that works on `design`. It is no sandbox: a program that does not ask is
/// not stopped here.
pub fn decide(access: Access, design: &Design, tool: &Tool) -> Verdict {
    if tool.kind == Kind::Write && tool.files.iter().any(|file| is_design(file)) {
        return Verdict::Refuse(AS_TEXT);
    }
    // Its result is kept with the files, and would be taken for theirs.
    let about_files =
        tool.name == "pcb_fab_package" || (tool.name == "design_readiness" && tool.input["record"] == true);
    if tool.kind == Kind::Mcp(KICAD.to_owned()) && about_files && !design.unsaved().is_empty() {
        return Verdict::Refuse(SAVE_FIRST);
    }
    let harmless = match &tool.kind {
        Kind::Read => !tool.files.is_empty() && tool.files.iter().all(|file| is_inside(design.dir(), file)),
        Kind::Mcp(server) if server == KICAD => only_reads(design, tool),
        Kind::Mcp(server) => server == PARTS,
        // Claude Code looks up what its tools are for. Each of them is still decided about by itself.
        Kind::Other => tool.name == "ToolSearch",
        Kind::Write | Kind::Shell => false,
    };
    match access {
        _ if harmless => Verdict::Run,
        Access::Look => Verdict::Refuse(ONLY_LOOKS),
        Access::Edit if tool.kind == Kind::Mcp(KICAD.to_owned()) => edit(design, tool),
        Access::Ask | Access::Edit => Verdict::Ask,
    }
}

fn only_reads(design: &Design, tool: &Tool) -> bool {
    let is_set = |key: &str| tool.input.get(key).is_some_and(|v| *v != false && !v.is_null());
    let is_ours = |key: &str| {
        let file = tool.input.get(key).and_then(|v| v.as_str());
        file.is_some_and(|file| is_inside(design.dir(), Path::new(file)))
    };
    match tool.name.as_str() {
        "session_open" => is_ours("schematic_path") && !is_set("create"),
        "pcb_open" => is_ours("pcb_path") && !is_set("create"),
        // They refuse when something is not saved, unless told to discard it.
        "session_close" | "session_reload" | "pcb_close" | "pcb_reload" => !is_set("discard_unsaved"),
        name => READING.contains(&name),
    }
}

/// What the agent may change by itself is what a checkpoint of this project can take back.
fn edit(design: &Design, tool: &Tool) -> Verdict {
    let on_ours = design.file(tool).is_some_and(|file| is_inside(design.dir(), file));
    match tool.name.as_str() {
        "checkpoint_create" if on_ours => Verdict::Run,
        "checkpoint_create" => {
            let file = tool.input["project_path"].as_str();
            let ours = file.is_some_and(|file| is_inside(design.dir(), Path::new(file)));
            if ours {
                Verdict::Run
            } else {
                Verdict::Ask
            }
        }
        "sch_apply_plan" | "pcb_apply_plan" if !design.fits_checkpoint(tool) => Verdict::Ask,
        "sch_apply_plan" | "pcb_apply_plan" | "sch_set_field" | "sch_save" | "pcb_save" if on_ours => {
            if design.is_kept(tool) {
                Verdict::Run
            } else {
                Verdict::Refuse(CHECKPOINT_FIRST)
            }
        }
        _ => Verdict::Ask,
    }
}

/// Also with what Windows leaves out of a name, such as a dot at its end.
fn is_design(file: &Path) -> bool {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.to_ascii_lowercase().contains(".kicad_")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::super::design::tests::call;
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
        let design = Design::new(dir.path().to_owned());
        let of = |access, kind, name: &str| decide(access, &design, &tool(kind, name, None));
        let kicad = || Kind::Mcp(KICAD.into());
        for access in [Access::Look, Access::Ask, Access::Edit] {
            assert_eq!(of(access, kicad(), "sch_list_symbols"), Verdict::Run);
            assert_eq!(of(access, kicad(), "sch_wire_plan"), Verdict::Run);
            assert_eq!(of(access, Kind::Other, "ToolSearch"), Verdict::Run);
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
            (Kind::Mcp("other".into()), "ToolSearch"),
            (Kind::Read, "without a file"),
        ];
        for (kind, name) in changing {
            assert_eq!(of(Access::Ask, kind.clone(), name), Verdict::Ask, "{name}");
            assert_eq!(of(Access::Edit, kind.clone(), name), Verdict::Ask, "{name}");
            assert_eq!(of(Access::Look, kind, name), Verdict::Refuse(ONLY_LOOKS), "{name}");
        }
    }

    #[test]
    fn what_is_recorded_is_about_saved_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut design = Design::new(dir.path().to_owned());
        let review = |record: bool| call("design_readiness", json!({ "session_id": "s", "record": record }));
        let package = call("pcb_fab_package", json!({ "session": "b" }));
        design.open("s", &dir.path().join("a.kicad_sch"));
        assert_eq!(decide(Access::Ask, &design, &review(true)), Verdict::Run);
        assert_eq!(decide(Access::Ask, &design, &package), Verdict::Ask);
        design.did("sch_apply_plan", json!({ "session": "s" }), json!({}));
        assert_eq!(decide(Access::Ask, &design, &review(false)), Verdict::Run);
        assert_eq!(decide(Access::Ask, &design, &review(true)), Verdict::Refuse(SAVE_FIRST));
        assert_eq!(decide(Access::Edit, &design, &package), Verdict::Refuse(SAVE_FIRST));
    }

    #[test]
    fn files_are_read_in_the_project_and_the_design_is_not_written_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(project.join("notes.md"), "").unwrap();
        std::fs::write(dir.path().join("secret"), "").unwrap();
        let design = Design::new(project.clone());
        let of = |kind, file: &Path| decide(Access::Edit, &design, &tool(kind, "t", Some(file)));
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

    /// A project in a folder, and another one beside it.
    fn projects() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let [ours, theirs] = ["ours", "theirs"].map(|name| {
            let project = dir.path().join(name);
            std::fs::create_dir(&project).unwrap();
            std::fs::write(project.join("a.kicad_sch"), "").unwrap();
            std::fs::write(project.join("b.kicad_sch"), "").unwrap();
            project
        });
        (dir, ours, theirs)
    }

    #[test]
    fn opens_what_is_in_the_project_and_discards_nothing() {
        let (_dir, ours, theirs) = projects();
        let design = Design::new(ours.clone());
        let of = |name: &str, input| decide(Access::Look, &design, &call(name, input));
        let no = Verdict::Refuse(ONLY_LOOKS);
        let (own, other) = (ours.join("a.kicad_sch"), theirs.join("a.kicad_sch"));
        assert_eq!(of("session_open", json!({ "schematic_path": own })), Verdict::Run);
        assert_eq!(of("session_open", json!({ "schematic_path": own, "create": true })), no);
        assert_eq!(of("session_open", json!({ "schematic_path": other })), no);
        assert_eq!(of("session_open", json!({ "provider": "gui" })), no);
        assert_eq!(of("session_close", json!({ "session": "s" })), Verdict::Run);
        assert_eq!(of("pcb_close", json!({ "session": "s", "discard_unsaved": true })), no);
    }

    #[test]
    fn edits_alone_only_what_a_checkpoint_of_this_turn_holds() {
        let (_dir, ours, theirs) = projects();
        let mut design = Design::new(ours.clone());
        design.open("s", &ours.join("a.kicad_sch"));
        design.open("second", &ours.join("b.kicad_sch"));
        design.open("other", &theirs.join("a.kicad_sch"));
        let plan = |id: &str, sheet: &str| json!({ "plan_id": id, "can_apply": true, "target_sheet": sheet });
        design.did("sch_wire_plan", json!({}), plan("root", "/"));
        design.did("sch_wire_plan", json!({}), plan("sub", "/sub/"));
        let first = Verdict::Refuse(CHECKPOINT_FIRST);
        let of = |design: &Design, name: &str, input| decide(Access::Edit, design, &call(name, input));
        let apply = |session: &str, plan: &str| json!({ "session": session, "plan_id": plan });

        assert_eq!(of(&design, "sch_apply_plan", apply("s", "root")), first);
        assert_eq!(of(&design, "sch_save", json!({ "session": "s" })), first);
        let with_label = json!({ "session": "s", "plan_id": "root", "checkpoint": "before" });
        assert_eq!(of(&design, "pcb_apply_plan", with_label.clone()), Verdict::Run);
        // This tool makes none.
        assert_eq!(of(&design, "sch_apply_plan", with_label), first);

        assert_eq!(
            of(&design, "checkpoint_create", json!({ "session": "s" })),
            Verdict::Run
        );
        assert_eq!(
            of(&design, "checkpoint_create", json!({ "session": "other" })),
            Verdict::Ask
        );
        design.did("checkpoint_create", json!({ "session": "s" }), json!({}));
        for (name, input, expected) in [
            ("sch_apply_plan", apply("s", "root"), Verdict::Run),
            ("sch_set_field", json!({ "session": "s" }), Verdict::Run),
            ("sch_save", json!({ "session": "s" }), Verdict::Run),
            ("sch_apply_plan", apply("s", "sub"), Verdict::Ask),
            ("sch_apply_plan", apply("s", "never seen"), Verdict::Ask),
            ("sch_apply_plan", apply("other", "root"), Verdict::Ask),
            ("sch_apply_plan", apply("second", "root"), first),
            ("checkpoint_restore", json!({ "session": "s" }), Verdict::Ask),
            (
                "session_close",
                json!({ "session": "s", "discard_unsaved": true }),
                Verdict::Ask,
            ),
        ] {
            let said = format!("{name} {input}");
            assert_eq!(of(&design, name, input), expected, "{said}");
        }
        design.begin_turn();
        assert_eq!(of(&design, "sch_save", json!({ "session": "s" })), first);
    }
}
