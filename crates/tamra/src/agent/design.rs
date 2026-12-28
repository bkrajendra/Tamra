// SPDX-License-Identifier: GPL-3.0-or-later
//! What a running program has done to the design, as its calls of `kicad-ai-mcp` and their results
//! tell: which documents it opened, what it planned, and what is not saved.
//!
//! All of it lives in the program's own `kicad-ai-mcp`, so it is over when the program ends.

use std::collections::{HashMap, HashSet};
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
    /// The calls that go on.
    calls: HashMap<String, Tool>,
    /// By the id that `kicad-ai-mcp` gave them.
    documents: HashMap<String, Document>,
    /// By their id.
    plans: HashMap<String, Known>,
    /// The projects of which a checkpoint was made in this turn, as `project_of` names them.
    kept: HashSet<PathBuf>,
}

struct Document {
    file: PathBuf,
    /// KiCad holds it in memory, and that KiCad ends with the program.
    in_memory: bool,
    unsaved: bool,
}

struct Known {
    plan: Plan,
    /// It changes files that a checkpoint does not promise to hold.
    beyond_checkpoint: bool,
}

impl Design {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            calls: HashMap::new(),
            documents: HashMap::new(),
            plans: HashMap::new(),
            kept: HashSet::new(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn begin_turn(&mut self) {
        self.calls.clear();
        self.kept.clear();
    }

    pub fn started(&mut self, call: &str, tool: &Tool) {
        if tool.kind == Kind::Mcp(KICAD.to_owned()) {
            self.calls.insert(call.to_owned(), tool.clone());
        }
    }

    pub fn finished(&mut self, call: &str, ok: bool, output: &str) {
        let Some(tool) = self.calls.remove(call) else { return };
        // Not every result is an object: a client may shorten one that is long.
        let output: Value = serde_json::from_str(output).unwrap_or_default();
        let session = session_of(&tool.input);
        let document = session.and_then(|s| self.documents.get_mut(s));
        match tool.name.as_str() {
            "session_open" | "pcb_open" if ok => self.opened(&tool.input, &output["result"]),
            "sch_apply_plan" | "pcb_apply_plan" | "sch_set_field" | "sch_create_demo_circuit" => {
                let planned = tool.input["apply"] == false;
                if let Some(document) = document.filter(|_| !planned && (ok || may_have_changed(&output))) {
                    document.unsaved = document.in_memory;
                }
                if ok && has_checkpoint(&tool.input) {
                    self.kept.extend(session.and_then(|s| self.project(s)));
                }
            }
            "sch_save" | "pcb_save" | "session_reload" | "pcb_reload" if ok => {
                if let Some(document) = document {
                    document.unsaved = false;
                }
            }
            "session_close" | "pcb_close" if ok => {
                self.documents.remove(session.unwrap_or_default());
            }
            "checkpoint_create" if ok => self.kept.extend(self.checkpointed(&tool.input)),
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
                let beyond_checkpoint = sheet != "/" || filled("sheet_fields") || filled("sheet_edits");
                let (mut result, mut cut) = (value.clone(), false);
                shorten(&mut result, &mut cut);
                let tool = tool.to_owned();
                let plan = Plan { tool, result, cut };
                self.plans.insert(
                    id.to_owned(),
                    Known {
                        plan,
                        beyond_checkpoint,
                    },
                );
            }
            Value::Object(all) => all.values().for_each(|v| self.note_plans(tool, v)),
            _ => {}
        }
    }

    /// The plan that a call carries out, if its making was seen.
    pub fn plan(&self, tool: &Tool) -> Option<&Plan> {
        self.known(tool).map(|k| &k.plan)
    }

    /// Whether a checkpoint can take back what a call carries out.
    pub fn fits_checkpoint(&self, tool: &Tool) -> bool {
        self.known(tool).is_some_and(|k| !k.beyond_checkpoint)
    }

    fn known(&self, tool: &Tool) -> Option<&Known> {
        self.plans.get(tool.input["plan_id"].as_str()?)
    }

    /// The document that a call works on.
    pub fn file(&self, tool: &Tool) -> Option<&Path> {
        Some(&self.documents.get(session_of(&tool.input)?)?.file)
    }

    /// Whether a checkpoint was made in this turn of what a call works on, or is made by the call.
    pub fn is_kept(&self, tool: &Tool) -> bool {
        let project = session_of(&tool.input).and_then(|s| self.project(s));
        project.is_some_and(|p| self.kept.contains(&p))
            || (tool.name == "pcb_apply_plan" && has_checkpoint(&tool.input))
    }

    fn project(&self, session: &str) -> Option<PathBuf> {
        Some(project_of(&self.documents.get(session)?.file))
    }

    fn checkpointed(&self, input: &Value) -> Option<PathBuf> {
        match session_of(input) {
            Some(session) => self.project(session),
            None => input["project_path"].as_str().map(|p| project_of(Path::new(p))),
        }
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

fn has_checkpoint(input: &Value) -> bool {
    input["checkpoint"]
        .as_str()
        .is_some_and(|label| !label.trim().is_empty())
}

/// A project's files have the same name but for its end.
fn project_of(file: &Path) -> PathBuf {
    file.canonicalize().unwrap_or(file.to_owned()).with_extension("")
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
        assert!(design.fits_checkpoint(&apply("p-2")));
        // What was applied is no plan.
        design.did("pcb_apply_plan", json!({}), json!({ "plan_id": "p-3" }));
        assert!(design.plan(&apply("p-3")).is_none() && !design.fits_checkpoint(&apply("p-3")));
        for beyond in [json!({ "target_sheet": "/sub/" }), json!({ "sheet_edits": [{}] })] {
            let mut plan = json!({ "plan_id": "p-4", "can_apply": true });
            plan.as_object_mut()
                .unwrap()
                .extend(beyond.as_object().unwrap().clone());
            design.did("sch_wire_plan", json!({}), plan);
            assert!(!design.fits_checkpoint(&apply("p-4")));
        }
    }
}
