// SPDX-License-Identifier: GPL-3.0-or-later
//! What a running program has done to the design, as its calls of `kicad-ai-mcp` and their results
//! tell: which documents it opened, what it planned, and what is not saved.
//!
//! All of it lives in the program's own `kicad-ai-mcp`, so it is over when the program ends.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::{Kind, Plan, Tool};

pub const KICAD: &str = "kicad-ai-mcp";
/// The most entries of one list in a plan that are kept to be shown.
const LONGEST_LIST: usize = 200;
const LONGEST_TEXT: usize = 4 * 1024;

pub struct Design {
    /// The project's folder.
    dir: PathBuf,
    /// Copies of skills, which the agent may read too.
    skills: Vec<PathBuf>,
    /// The calls that go on, each with the number of changes when it began.
    calls: HashMap<String, (Tool, u64)>,
    /// How many changes were left unsaved so far.
    changes: u64,
    /// By the id that `kicad-ai-mcp` gave them.
    documents: HashMap<String, Document>,
    /// By their id.
    plans: HashMap<String, Known>,
}

struct Document {
    file: PathBuf,
    /// KiCad holds it in memory, and that KiCad ends with the program.
    in_memory: bool,
    unsaved: bool,
    /// Also in sheets below the first, which KiCad does not give out before they are saved.
    unsaved_below: bool,
    /// The number of the last change that was left unsaved.
    changed: u64,
}

impl Document {
    /// A save that began after `began` changes. It may not hold one that came while it went on.
    fn saved(&mut self, began: u64) {
        if self.changed <= began {
            self.unsaved = false;
            self.unsaved_below = false;
        }
    }
}

struct Known {
    plan: Plan,
    /// It changes sheets below the first.
    below: bool,
}

impl Design {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            skills: vec![],
            calls: HashMap::new(),
            changes: 0,
            documents: HashMap::new(),
            plans: HashMap::new(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn offer_skills(&mut self, copies: impl IntoIterator<Item = PathBuf>) {
        self.skills = copies.into_iter().collect();
    }

    /// Whether a file is part of the project, or of a skill that was offered.
    pub fn may_read(&self, file: &Path) -> bool {
        let is_skill = || file.is_absolute() && self.skills.iter().any(|skill| is_inside(skill, file));
        is_inside(&self.dir, file) || is_skill()
    }

    pub fn begin_turn(&mut self) {
        self.calls.clear();
    }

    pub fn started(&mut self, call: &str, tool: &Tool) {
        if tool.kind == Kind::Mcp(KICAD.to_owned()) {
            self.calls.insert(call.to_owned(), (tool.clone(), self.changes));
        }
    }

    pub fn finished(&mut self, call: &str, ok: bool, output: &str) {
        let Some((tool, began)) = self.calls.remove(call) else {
            return;
        };
        // Not every result is an object: a client may shorten one that is long.
        let output: Value = serde_json::from_str(output).unwrap_or_default();
        let session = session_of(&tool.input);
        let below = self.known(&tool).is_some_and(|k| k.below);
        let document = session.and_then(|s| self.documents.get_mut(s));
        match tool.name.as_str() {
            "session_open" | "pcb_open" if ok => self.opened(&tool.input, &output["result"]),
            "sch_apply_plan" | "pcb_apply_plan" | "sch_set_field" | "sch_create_demo_circuit" => {
                let planned = tool.input["apply"] == false;
                if let Some(document) = document.filter(|_| !planned && (ok || may_have_changed(&output))) {
                    // With `save`, it tells what came of that, also where a later step failed.
                    if output["result"]["save"]["state"] == "saved" {
                        document.saved(began);
                    } else if document.in_memory {
                        self.changes += 1;
                        document.changed = self.changes;
                        document.unsaved = true;
                        document.unsaved_below |= below;
                    }
                }
            }
            "sch_save" | "pcb_save" | "session_reload" | "pcb_reload" if ok => {
                if let Some(document) = document {
                    document.saved(began);
                }
            }
            "session_close" | "pcb_close" if ok => {
                self.documents.remove(session.unwrap_or_default());
            }
            _ => {}
        }
        if ok {
            self.note_plans(&tool.name, &output);
        }
    }

    fn opened(&mut self, input: &Value, status: &Value) {
        let Some(session) = status["session_id"].as_str() else {
            return;
        };
        let asked = ["schematic_path", "pcb_path"].iter().find_map(|k| input[k].as_str());
        if let Some(file) = status["document"].as_str().or(asked) {
            let document = Document {
                file: file.into(),
                in_memory: !matches!(status["provider"].as_str(), Some("file" | "gui")),
                unsaved: false,
                unsaved_below: false,
                changed: 0,
            };
            self.documents.insert(session.to_owned(), document);
        }
    }

    /// A plan can be the result itself, or that of a job which made it in the background.
    fn note_plans(&mut self, tool: &str, value: &Value) {
        match value {
            Value::Object(all) if all.contains_key("can_apply") => {
                let Some(id) = all.get("plan_id").and_then(Value::as_str) else {
                    return;
                };
                let filled = |key: &str| all.get(key).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
                let sheet = all.get("target_sheet").and_then(Value::as_str).unwrap_or("/");
                let below = sheet != "/" || filled("sheet_fields") || filled("sheet_edits");
                let (mut result, mut cut) = (value.clone(), false);
                shorten(&mut result, &mut cut);
                let tool = tool.to_owned();
                let plan = Plan { tool, result, cut };
                self.plans.insert(id.to_owned(), Known { plan, below });
            }
            Value::Object(all) => all.values().for_each(|v| self.note_plans(tool, v)),
            _ => {}
        }
    }

    /// The plan that a call carries out, if its making was seen.
    pub fn plan(&self, tool: &Tool) -> Option<&Plan> {
        self.known(tool).map(|k| &k.plan)
    }

    fn known(&self, tool: &Tool) -> Option<&Known> {
        self.plans.get(tool.input["plan_id"].as_str()?)
    }

    /// The document that a call works on.
    pub fn file(&self, tool: &Tool) -> Option<&Path> {
        Some(&self.documents.get(session_of(&tool.input)?)?.file)
    }

    /// What is changed and not known outside of the program, in words for the user.
    pub fn unseen(&self) -> Vec<String> {
        let below = self.documents.values().any(|d| d.unsaved_below);
        let why =
            "Sheets below the first one have changes that were not saved. Tamra has them as they were last saved.";
        below.then(|| why.to_owned()).into_iter().collect()
    }

    /// The names of the files whose changes are lost when the program ends.
    pub fn unsaved(&self) -> Vec<String> {
        let unsaved = self.documents.values().filter(|d| d.unsaved);
        let names = unsaved.filter_map(|d| Some(d.file.file_name()?.to_string_lossy().into_owned()));
        let mut names: Vec<_> = names.collect();
        names.sort();
        names.dedup();
        names
    }
}

fn session_of(input: &Value) -> Option<&str> {
    ["session", "session_id"].iter().find_map(|k| input[k].as_str())
}

/// Unless the tool says that a call which failed left the design alone.
fn may_have_changed(output: &Value) -> bool {
    matches!(output["error"]["mutation_state"].as_str(), Some("applied" | "unknown"))
}

fn shorten(value: &mut Value, cut: &mut bool) {
    match value {
        Value::Array(all) => {
            *cut |= all.len() > LONGEST_LIST;
            all.truncate(LONGEST_LIST);
            all.iter_mut().for_each(|v| shorten(v, cut));
        }
        Value::Object(all) => all.values_mut().for_each(|v| shorten(v, cut)),
        Value::String(text) if text.len() > LONGEST_TEXT => {
            *cut = true;
            *text = text.chars().take(LONGEST_TEXT / 4).collect::<String>() + "…";
        }
        _ => {}
    }
}

/// Follows links, so that one inside the project does not lead out of it unnoticed.
pub fn is_inside(dir: &Path, file: &Path) -> bool {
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
pub mod tests {
    use serde_json::json;

    use super::*;

    pub fn call(name: &str, input: Value) -> Tool {
        Tool {
            kind: Kind::Mcp(KICAD.into()),
            name: name.into(),
            files: vec![],
            input,
        }
    }

    impl Design {
        pub fn did(&mut self, name: &str, input: Value, result: Value) {
            self.started("c", &call(name, input));
            self.finished("c", true, &json!({ "ok": true, "result": result }).to_string());
        }

        /// Opens a file in the KiCad that `kicad-ai-mcp` runs.
        pub fn open(&mut self, session: &str, file: &Path) {
            let status = json!({ "session_id": session, "document": file, "provider": "headless" });
            self.did("session_open", json!({ "schematic_path": file }), status);
        }
    }

    #[test]
    fn knows_what_is_not_saved() {
        let mut design = Design::new("/p".into());
        design.open("s", Path::new("/p/a.kicad_sch"));
        assert!(design.unsaved().is_empty());
        let on = |session: &str| json!({ "session": session });
        design.did("sch_apply_plan", on("s"), json!({}));
        assert_eq!(design.unsaved(), ["a.kicad_sch"]);
        design.did("sch_save", json!({ "session_id": "s" }), json!({}));
        assert!(design.unsaved().is_empty());

        // Failed, and only one of them left the design as it was.
        for (state, left) in [("not_applied", 0), ("unknown", 1)] {
            design.started("c", &call("sch_apply_plan", on("s")));
            let output = json!({ "ok": false, "error": { "mutation_state": state } });
            design.finished("c", false, &output.to_string());
            assert_eq!(design.unsaved().len(), left, "{state}");
        }
        // In one step, where only a save that worked counts.
        for (state, left) in [("failed", 1), ("not_run", 1), ("saved", 0)] {
            let input = json!({ "session": "s", "save": true });
            design.did("sch_apply_plan", input, json!({ "save": { "state": state } }));
            assert_eq!(design.unsaved().len(), left, "{state}");
        }
        // Two at once: the save is from before the other change, and tells of it only later.
        let saved = json!({ "ok": true, "result": { "save": { "state": "saved" } } }).to_string();
        design.started("save", &call("sch_apply_plan", json!({ "session": "s", "save": true })));
        design.did("sch_apply_plan", on("s"), json!({}));
        design.finished("save", true, &saved);
        assert_eq!(design.unsaved().len(), 1);
        design.did("session_close", on("s"), json!({}));
        assert!(design.unsaved().is_empty());

        // Written at once, or held by the user's own editor.
        for provider in ["file", "gui"] {
            let status = json!({ "session_id": "b", "document": "/p/a.kicad_pcb", "provider": provider });
            design.did("pcb_open", json!({}), status);
            design.did("pcb_apply_plan", on("b"), json!({}));
            assert!(design.unsaved().is_empty(), "{provider}");
        }
    }

    #[test]
    fn knows_when_lower_sheets_have_changes_that_nobody_else_sees() {
        let mut design = Design::new("/p".into());
        design.open("s", Path::new("/p/a.kicad_sch"));
        let plan = |id: &str, sheet: &str| json!({ "plan_id": id, "can_apply": true, "target_sheet": sheet });
        design.did("sch_wire_plan", json!({}), plan("root", "/"));
        design.did("sch_wire_plan", json!({}), plan("sub", "/sub/"));
        for (id, unseen) in [("root", 0), ("sub", 1), ("root", 1)] {
            design.did("sch_apply_plan", json!({ "session": "s", "plan_id": id }), json!({}));
            assert_eq!(design.unseen().len(), unseen, "{id}");
        }
        let saved = json!({ "save": { "state": "saved" } });
        design.did(
            "sch_apply_plan",
            json!({ "session": "s", "plan_id": "sub", "save": true }),
            saved,
        );
        assert!(design.unseen().is_empty());
    }

    #[test]
    fn remembers_plans_also_those_of_a_job() {
        let mut design = Design::new("/p".into());
        let apply = |id: &str| call("pcb_apply_plan", json!({ "plan_id": id }));
        let plan = json!({ "plan_id": "p-1", "can_apply": true, "operations": vec![1; 500] });
        design.did("pcb_move_plan", json!({}), plan);
        let known = design.plan(&apply("p-1")).unwrap();
        assert_eq!((known.tool.as_str(), known.cut), ("pcb_move_plan", true));
        assert_eq!(known.result["operations"].as_array().unwrap().len(), LONGEST_LIST);

        let routed = json!({ "plan_id": "p-2", "can_apply": true, "target_sheet": null });
        design.did(
            "job_wait",
            json!({}),
            json!({ "outcome": { "ok": true, "result": routed } }),
        );
        assert!(design.plan(&apply("p-2")).is_some());
        // What was applied is no plan.
        design.did("pcb_apply_plan", json!({}), json!({ "plan_id": "p-3" }));
        assert!(design.plan(&apply("p-3")).is_none());
        assert!(!design.known(&apply("p-2")).unwrap().below);
        for beyond in [json!({ "target_sheet": "/sub/" }), json!({ "sheet_edits": [{}] })] {
            let mut plan = json!({ "plan_id": "p-4", "can_apply": true });
            plan.as_object_mut()
                .unwrap()
                .extend(beyond.as_object().unwrap().clone());
            design.did("sch_wire_plan", json!({}), plan);
            assert!(design.known(&apply("p-4")).unwrap().below);
        }
    }
}
