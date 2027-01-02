// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of `claude -p` with `stream-json` in both directions, and what they mean for Tamra.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::super::{Answer, Command, Event, Finish, Kind, Limit, Model, Spent, Tool, Usage};
use super::super::talk::{is_within, number, percent, text, Out, Translator};

/// The first version that was tried, and the first that may differ. Claude Code updates itself every
/// few days, so a notice about each new one would only be noise.
const TESTED: std::ops::Range<[u32; 3]> = [2, 1, 337]..[2, 2, 0];

/// Remembers what it takes to understand the next message.
#[derive(Default)]
pub struct Reader {
    /// The provider's id of the conversation, once it is known.
    native: Option<String>,
    model: Option<String>,
    /// The tokens that the last call of a model read.
    context: Option<u64>,
    /// What each model took so far, for versions that do not tell it by the turn.
    spent: HashMap<String, Value>,
    /// The message that is being streamed. It comes once more as a whole.
    streaming: String,
    /// What each tool that waits for an answer would get.
    inputs: HashMap<String, Value>,
    interrupts: u32,
    models: u32,
    /// The limits as they were told last, by name.
    limits: HashMap<String, Limit>,
}

impl Translator for Reader {
    fn order(&mut self, order: Command) -> Vec<Value> {
        let message = match order {
            Command::Prompt(text) => json!({ "type": "user", "message": { "role": "user", "content": text } }),
            Command::Interrupt => {
                self.interrupts += 1;
                json!({
                    "type": "control_request",
                    "request_id": format!("interrupt-{}", self.interrupts),
                    "request": { "subtype": "interrupt" },
                })
            }
            Command::Model(model) => {
                self.models += 1;
                json!({
                    "type": "control_request",
                    "request_id": format!("model-{}", self.models),
                    "request": { "subtype": "set_model", "model": model },
                })
            }
            Command::Answer { request, answer } => {
                let Some(input) = self.inputs.remove(&request) else {
                    return vec![];
                };
                let response = match answer {
                    Answer::Allow => json!({ "behavior": "allow", "updatedInput": input }),
                    Answer::Deny(why) => json!({ "behavior": "deny", "message": why }),
                };
                json!({
                    "type": "control_response",
                    "response": { "subtype": "success", "request_id": request, "response": response },
                })
            }
        };
        vec![message]
    }

    fn read(&mut self, message: Value) -> Vec<Out> {
        let events = match text(&message, "type") {
            "system" if text(&message, "subtype") == "init" => self.started(&message),
            "system" if text(&message, "subtype") == "compact_boundary" => vec![Event::Compacted],
            "stream_event" => self.streamed(&message["event"]).into_iter().collect(),
            "assistant" => self.said(&message),
            "user" => results(&message["message"]["content"]),
            "control_request" => return self.asked(&message),
            "control_cancel_request" => {
                let request = text(&message, "request_id").to_owned();
                let known = self.inputs.remove(&request).is_some();
                known
                    .then_some(Event::ApprovalWithdrawn { request })
                    .into_iter()
                    .collect()
            }
            "result" => self.usage(&message).into_iter().chain([finished(&message)]).collect(),
            "control_response" => not_changed(&message["response"]).into_iter().collect(),
            "rate_limit_event" => self.limit(&message["rate_limit_info"]).into_iter().collect(),
            "system" => vec![],
            kind => {
                tracing::info!(kind, "a message of Claude Code was skipped");
                vec![]
            }
        };
        events.into_iter().map(Out::Event).collect()
    }
}

impl Reader {
    /// Comes at the start of every turn.
    fn started(&mut self, message: &Value) -> Vec<Event> {
        let native = text(message, "session_id");
        let model = message["model"].as_str().map(str::to_owned);
        if self.native.as_deref() == Some(native) && self.model == model {
            return vec![];
        }
        self.model.clone_from(&model);
        let first = self.native.replace(native.to_owned()).is_none();
        let account = match text(message, "apiKeySource") {
            // It does not say more about a user who signed in.
            "" | "none" => None,
            source => Some(format!("API key ({source})")),
        };
        let mut events = vec![Event::Started {
            native: native.to_owned(),
            model,
            account,
        }];
        if first {
            let version = text(message, "claude_code_version");
            if !is_tested(version) {
                let text = format!("Tamra was not tested with Claude Code {version}. Most things should work.");
                events.push(Event::Notice { text });
            }
            let servers = message["mcp_servers"].as_array().into_iter().flatten();
            for server in servers.filter(|s| s["status"] == "failed") {
                let text = format!("Claude Code could not start {}.", text(server, "name"));
                events.push(Event::Notice { text });
            }
        }
        events
    }

    fn streamed(&mut self, event: &Value) -> Option<Event> {
        match text(event, "type") {
            "message_start" => {
                self.streaming = text(&event["message"], "id").to_owned();
                let usage = &event["message"]["usage"];
                let read = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"];
                self.context = Some(read.iter().map(|key| number(usage, key)).sum()).filter(|n| *n > 0);
                None
            }
            "content_block_delta" if event["delta"]["type"] == "text_delta" => Some(Event::Text {
                message: format!("{}-{}", self.streaming, event["index"]),
                text: text(&event["delta"], "text").to_owned(),
            }),
            _ => None,
        }
    }

    /// A part of an answer as a whole. Its text was streamed before.
    fn said(&self, message: &Value) -> Vec<Event> {
        // One that Claude Code made up about an error, which the result names too.
        if message.get("error").is_some_and(|e| !e.is_null()) {
            return vec![];
        }
        let id = text(&message["message"], "id");
        let blocks = message["message"]["content"].as_array().into_iter().flatten();
        let events = blocks.filter_map(|block| match text(block, "type") {
            "text" if id != self.streaming => Some(Event::Text {
                message: format!("{id}-{}", text(message, "uuid")),
                text: text(block, "text").to_owned(),
            }),
            "tool_use" => Some(Event::ToolStarted {
                call: text(block, "id").to_owned(),
                tool: tool(text(block, "name"), &block["input"]),
            }),
            _ => None,
        });
        events.collect()
    }

    /// Claude Code tells the limits of a plan, and repeats itself. One of them is what the message is
    /// about. Newer versions have how much is used beside it, for each window.
    fn limit(&mut self, info: &Value) -> Option<Event> {
        let named = |kind: &str| match kind {
            "five_hour" => "5-hour limit".to_owned(),
            "seven_day" | "seven_day_overage_included" => "Weekly limit".to_owned(),
            "seven_day_opus" => "Weekly limit for Opus".to_owned(),
            "seven_day_sonnet" => "Weekly limit for Sonnet".to_owned(),
            "overage" => "Extra usage".to_owned(),
            other => format!("Limit {}", other.replace('_', " ")),
        };
        let read = |kind: &str, window: &Value| Limit {
            used: window["utilization"].as_f64().map(|part| percent(part * 100.0)),
            resets_at: window["resetsAt"].as_u64(),
            // With extra usage, answers go on after the plan's own limits, until that is used up too.
            reached: window["status"] == "rejected" && (kind == "overage" || info["isUsingOverage"] != true),
            name: named(kind),
        };
        let windows = info["unifiedWindows"].as_object().into_iter().flatten();
        let mut told: Vec<Limit> = vec![];
        for limit in windows.map(|(kind, window)| read(kind, window)) {
            // Two windows can be the same limit to the user. The one that is fuller stops them first.
            match told.iter_mut().find(|l| l.name == limit.name) {
                Some(known) if (limit.reached, limit.used) > (known.reached, known.used) => *known = limit,
                Some(_) => {}
                None => told.push(limit),
            }
        }
        let kind = text(info, "rateLimitType");
        if !kind.is_empty() {
            let mut main = read(kind, info);
            if let Some(at) = told.iter().position(|l| l.name == main.name) {
                let window = told.remove(at);
                main.used = main.used.or(window.used);
                main.resets_at = main.resets_at.or(window.resets_at);
            }
            told.insert(0, main);
        }
        told.retain(|limit| self.limits.insert(limit.name.clone(), limit.clone()).as_ref() != Some(limit));
        (!told.is_empty()).then_some(Event::Limits(told))
    }

    fn usage(&mut self, message: &Value) -> Option<Event> {
        let total = message["modelUsage"].as_object()?;
        let turn = message["model_usage_since_last_result"].as_object();
        let models = turn.unwrap_or(total).iter().map(|(model, usage)| {
            let before = self.spent.get(model).filter(|_| turn.is_none());
            let since = |key| number(usage, key).saturating_sub(before.map_or(0, |b| number(b, key)));
            let cost = |usage: &Value| usage["costUSD"].as_f64();
            Spent {
                model: model.clone(),
                input: since("inputTokens"),
                cache_read: since("cacheReadInputTokens"),
                cache_written: since("cacheCreationInputTokens"),
                output: since("outputTokens"),
                cost_usd: cost(usage).map(|all| (all - before.and_then(cost).unwrap_or(0.0)).max(0.0)),
                window: usage["contextWindow"].as_u64(),
            }
        });
        let models: Vec<_> = models
            .filter(|m| m.input + m.cache_read + m.cache_written + m.output > 0)
            .collect();
        self.spent = total.clone().into_iter().collect();
        let calls = message["begun_message_ids"].as_array().map(|ids| ids.len() as u64);
        (!models.is_empty()).then(|| {
            Event::Usage(Usage {
                calls: calls.unwrap_or_else(|| number(message, "num_turns")),
                ms: message["duration_api_ms"].as_u64(),
                context: self.context,
                models,
            })
        })
    }

    /// Claude Code keeps long results of its tools, such as a datasheet it fetched, in a folder of the
    /// conversation, and reads them from there. The user allowed the tool itself already.
    fn is_own_result(&self, tool: &Tool) -> bool {
        let Some(native) = self.native.as_deref().filter(|n| !n.is_empty()) else {
            return false;
        };
        let is_own = |file: &PathBuf| {
            // Follows links, so that nothing else can look like it.
            let Ok(file) = file.canonicalize() else { return false };
            let mut above = file.ancestors().skip(1).filter_map(|dir| dir.file_name());
            file.is_file()
                && above.next().is_some_and(|n| n == "tool-results")
                && above.next().is_some_and(|n| n == native)
        };
        tool.name == "Read" && !tool.files.is_empty() && tool.files.iter().all(is_own)
    }

    fn asked(&mut self, message: &Value) -> Vec<Out> {
        let request = text(message, "request_id").to_owned();
        let asked = &message["request"];
        let subtype = text(asked, "subtype");
        if subtype != "can_use_tool" {
            tracing::info!(subtype, "a request of Claude Code was refused");
            return vec![Out::Reply(json!({
                "type": "control_response",
                "response": { "subtype": "error", "request_id": request, "error": "Tamra does not know this request." },
            }))];
        }
        self.inputs.insert(request.clone(), asked["input"].clone());
        let tool = tool(text(asked, "tool_name"), &asked["input"]);
        if self.is_own_result(&tool) {
            let answer = Answer::Allow;
            return self
                .order(Command::Answer { request, answer })
                .into_iter()
                .map(Out::Reply)
                .collect();
        }
        vec![Out::Event(Event::ApprovalWanted {
            request,
            tool,
            plan: None,
            no_way_back: None,
        })]
    }
}

/// The models in the answer to the first request, if this is it.
pub fn models(message: &Value) -> Option<Vec<Model>> {
    let response = &message["response"];
    if text(message, "type") != "control_response" || text(response, "request_id") != "initialize" {
        return None;
    }
    let models = response["response"]["models"].as_array().into_iter().flatten();
    let models = models.map(|model| Model {
        id: text(model, "value").to_owned(),
        name: text(model, "displayName").to_owned(),
        about: text(model, "description").to_owned(),
    });
    Some(models.filter(|m| !m.id.is_empty()).collect())
}

/// Tells when the user's choice of a model was refused.
fn not_changed(response: &Value) -> Option<Event> {
    let failed = text(response, "subtype") == "error" && text(response, "request_id").starts_with("model-");
    failed.then(|| Event::Notice {
        text: format!("The model was not changed: {}", text(response, "error")),
    })
}

fn is_tested(version: &str) -> bool {
    is_within(version, TESTED)
}

fn tool(name: &str, input: &Value) -> Tool {
    let file = |key: &str| input.get(key).and_then(Value::as_str).map(PathBuf::from);
    let (kind, files) = match name {
        "Read" => (Kind::Read, file("file_path").into_iter().collect()),
        "Glob" | "Grep" => (Kind::Read, searched(name, input)),
        "Write" | "Edit" => (Kind::Write, file("file_path").into_iter().collect()),
        "NotebookEdit" => (Kind::Write, file("notebook_path").into_iter().collect()),
        "Bash" | "PowerShell" => (Kind::Shell, vec![]),
        _ => match name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")) {
            Some((server, name)) => {
                return Tool {
                    kind: Kind::Mcp(server.to_owned()),
                    name: name.to_owned(),
                    files: vec![],
                    input: input.clone(),
                }
            }
            None => (Kind::Other, vec![]),
        },
    };
    Tool {
        kind,
        name: name.to_owned(),
        files,
        input: input.clone(),
    }
}

/// Where a search looks: the project, unless it names another place, which its pattern can do too.
fn searched(name: &str, input: &Value) -> Vec<PathBuf> {
    let place = input.get("path").and_then(Value::as_str).unwrap_or(".");
    let pattern = text(input, if name == "Glob" { "pattern" } else { "glob" });
    let leads_out = Path::new(pattern).has_root() || pattern.contains("..") || pattern.contains(':');
    let mut places = vec![PathBuf::from(place)];
    places.extend(leads_out.then(|| PathBuf::from(pattern)));
    places
}

fn results(content: &Value) -> Vec<Event> {
    let blocks = content.as_array().into_iter().flatten();
    let results = blocks.filter(|block| block["type"] == "tool_result");
    let events = results.map(|result| Event::ToolFinished {
        call: text(result, "tool_use_id").to_owned(),
        ok: result["is_error"] != true,
        output: match &result["content"] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => {
                let parts = parts.iter().map(|part| match text(part, "type") {
                    "text" => text(part, "text").to_owned(),
                    kind => format!("[{kind}]"),
                });
                parts.collect::<Vec<_>>().join("\n")
            }
            _ => String::new(),
        },
    });
    events.collect()
}

fn finished(message: &Value) -> Event {
    if message["is_error"] != true {
        return Event::TurnFinished {
            result: Finish::Done,
            reason: None,
        };
    }
    let said = text(message, "result");
    let errors = message["errors"].as_array().into_iter().flatten();
    // Notes for whoever looks for a fault in Claude Code itself.
    let errors = errors
        .filter_map(Value::as_str)
        .filter(|e| !e.starts_with("[ede_diagnostic]"));
    let errors: Vec<_> = errors.collect();
    let reason = if message["startup_failure_reason"] == "resume_target_not_found" {
        "Claude Code does not have this conversation any more. Start a new one.".to_owned()
    } else if message["api_error"] == "no_credential" {
        "Claude Code is not signed in. Sign in under Settings, then ask again.".to_owned()
    } else if said.is_empty() && errors.is_empty() {
        "Claude Code ended the turn without a reason.".to_owned()
    } else if said.is_empty() {
        errors.join("\n")
    } else {
        said.to_owned()
    };
    Event::TurnFinished {
        result: Finish::Failed,
        reason: Some(reason).filter(|r| !r.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversation with Claude Code 2.1.358 and a model that was played by a script. Fields that
    /// Tamra does not read were cut.
    const RECORDED: &str = include_str!("recorded.jsonl");

    fn read(reader: &mut Reader, lines: &str) -> Vec<Out> {
        let lines = lines.lines().map(|l| serde_json::from_str(l).unwrap());
        lines.flat_map(|message| reader.read(message)).collect()
    }

    /// In short: words are joined, and calls and requests go by the tool's name.
    fn told(out: &[Out]) -> Vec<String> {
        let mut told: Vec<(String, String)> = vec![];
        for out in out {
            let Out::Event(event) = out else {
                panic!("no reply is wanted")
            };
            let (key, text) = match event {
                Event::Started { account, .. } => (String::new(), format!("started with {account:?}")),
                Event::Text { message, text } => (message.clone(), text.clone()),
                Event::ToolStarted { tool, .. } => (String::new(), format!("starts {:?} {}", tool.kind, tool.name)),
                Event::ToolFinished { ok, output, .. } => (String::new(), format!("{ok}: {output}")),
                Event::ApprovalWanted { tool, .. } => (String::new(), format!("asks for {}", tool.name)),
                Event::ApprovalWithdrawn { .. } => (String::new(), "withdrawn".to_owned()),
                Event::TurnFinished { result, .. } => (String::new(), format!("{result:?}")),
                other => (String::new(), format!("{other:?}")),
            };
            match told.last_mut() {
                Some((last, all)) if *last == key && !key.is_empty() => all.push_str(&text),
                _ => told.push((key, text)),
            }
        }
        told.into_iter().map(|(_, text)| text).collect()
    }

    #[test]
    fn tells_when_the_conversation_was_shortened() {
        let line = r#"{"type":"system","subtype":"compact_boundary","session_id":"s"}"#;
        assert_eq!(told(&read(&mut Reader::default(), line)), ["Compacted"]);
    }

    #[test]
    fn understands_a_recorded_conversation() {
        let told = told(&read(&mut Reader::default(), RECORDED));
        let expected = [
            "started with Some(\"API key (ANTHROPIC_API_KEY)\")",
            // Written, and each text only once.
            "I will use it.",
            "starts Write Write",
            "asks for Write",
            "true: The file /tmp/rec/proj/a.txt has been updated successfully.",
            "All done.",
            "Done",
            // A tool of kicad-ai-mcp.
            "I will use it.",
            "starts Mcp(\"kicad-ai-mcp\") sch_list_symbols",
            "asks for sch_list_symbols",
            "true: result of sch_list_symbols",
            "All done.",
            "Done",
            // Interrupted while it waited for the user. The manager knows that it was.
            "I will use it.",
            "starts Write Write",
            "asks for Write",
            "withdrawn",
            "false: The user doesn't want to proceed with this tool use.",
            "Failed",
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn answers_a_request_once_and_with_its_input() {
        let mut reader = Reader::default();
        let asked = json!({
            "type": "control_request", "request_id": "r",
            "request": { "subtype": "can_use_tool", "tool_name": "Write", "input": { "file_path": "a.txt" } },
        });
        let answer = |answer| Command::Answer {
            request: "r".to_owned(),
            answer,
        };
        reader.read(asked.clone());
        let sent = reader.order(answer(Answer::Allow)).remove(0);
        assert_eq!(sent["response"]["request_id"], "r");
        assert_eq!(
            sent["response"]["response"],
            json!({ "behavior": "allow", "updatedInput": { "file_path": "a.txt" } })
        );
        assert!(reader.order(answer(Answer::Allow)).is_empty());
        reader.read(asked);
        let sent = reader.order(answer(Answer::Deny("no".to_owned()))).remove(0);
        assert_eq!(
            sent["response"]["response"],
            json!({ "behavior": "deny", "message": "no" })
        );
    }

    #[test]
    fn refuses_other_requests_and_skips_what_is_new() {
        let mut reader = Reader::default();
        let other = json!({ "type": "control_request", "request_id": "h", "request": { "subtype": "elicitation" } });
        let [Out::Reply(reply)] = &reader.read(other)[..] else {
            panic!("it waits for an answer")
        };
        assert_eq!(reply["response"]["subtype"], "error");
        assert_eq!(reader.read(json!({ "type": "from_the_future" })), []);
        assert_eq!(reader.read(json!([1])), []);
    }

    #[test]
    fn tells_what_each_turn_took() {
        let of = |tokens: u64, cost: f64| json!({ "inputTokens": tokens, "outputTokens": 1, "costUSD": cost, "contextWindow": 1000 });
        let mut reader = Reader::default();
        let start = json!({ "type": "message_start", "message": {
            "id": "m", "usage": { "input_tokens": 5, "cache_read_input_tokens": 70, "cache_creation_input_tokens": 25 },
        } });
        reader.read(json!({ "type": "stream_event", "event": start }));
        let mut take = |message: Value| match reader.read(message).remove(0) {
            Out::Event(Event::Usage(usage)) => usage,
            other => panic!("{other:?}"),
        };
        let first = take(json!({
            "type": "result", "num_turns": 2, "duration_api_ms": 30, "begun_message_ids": ["a", "b", "c"],
            "modelUsage": { "big": of(100, 0.5) }, "model_usage_since_last_result": { "big": of(100, 0.5) },
        }));
        assert_eq!((first.calls, first.ms, first.context), (3, Some(30), Some(100)));
        assert_eq!(
            (first.models[0].input, first.models[0].cost_usd, first.models[0].window),
            (100, Some(0.5), Some(1000))
        );
        // An older version only tells the sums.
        let mut later =
            json!({ "type": "result", "num_turns": 1, "modelUsage": { "big": of(130, 0.75), "small": of(7, 0.25) } });
        later["modelUsage"]["big"]["outputTokens"] = json!(3);
        let second = take(later);
        let told: Vec<_> = second
            .models
            .iter()
            .map(|m| (m.model.as_str(), m.input, m.output, m.cost_usd))
            .collect();
        assert_eq!(told, [("big", 30, 2, Some(0.25)), ("small", 7, 1, Some(0.25))]);
        assert_eq!(second.calls, 1);
    }

    #[test]
    fn changes_the_model_and_tells_when_it_did_not() {
        let mut reader = Reader::default();
        let sent = reader.order(Command::Model("opus".into())).remove(0);
        assert_eq!(
            (&sent["request_id"], &sent["request"]["model"]),
            (&json!("model-1"), &json!("opus"))
        );
        let answer = |subtype: &str| {
            json!({ "type": "control_response", "response": {
            "subtype": subtype, "request_id": "model-1", "error": "not in your plan",
        } })
        };
        assert_eq!(reader.read(answer("success")), []);
        assert!(
            matches!(&reader.read(answer("error"))[..], [Out::Event(Event::Notice { text })] if text.contains("plan"))
        );
        let init = |model: &str| json!({ "type": "system", "subtype": "init", "session_id": "s", "model": model, "claude_code_version": "2.1.358" });
        assert_eq!(reader.read(init("a")).len(), 1);
        assert_eq!(reader.read(init("a")).len(), 0);
        assert_eq!(reader.read(init("b")).len(), 1);
        let hello = json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "initialize", "response": {
            "models": [{ "value": "opus", "displayName": "Opus", "description": "For complex work" }, {}],
        } } });
        let opus = Model {
            id: "opus".into(),
            name: "Opus".into(),
            about: "For complex work".into(),
        };
        assert_eq!(models(&hello), Some(vec![opus]));
        assert_eq!(models(&init("a")), None);
    }

    #[test]
    fn tells_why_a_turn_failed() {
        let reason = |message: Value| match finished(&message) {
            Event::TurnFinished {
                result: Finish::Failed,
                reason,
            } => reason.unwrap(),
            other => panic!("{other:?}"),
        };
        let out = json!({ "is_error": true, "api_error": "no_credential", "result": "Not logged in" });
        assert!(reason(out).contains("not signed in"));
        let gone = json!({ "is_error": true, "startup_failure_reason": "resume_target_not_found", "errors": ["x"] });
        assert!(reason(gone).contains("Start a new one"));
        assert_eq!(
            reason(json!({ "is_error": true, "result": "Limit reached" })),
            "Limit reached"
        );
        // Then it is told only once, by the result.
        let made_up = json!({
            "type": "assistant", "error": "authentication_failed",
            "message": { "id": "x", "content": [{ "type": "text", "text": "Not logged in" }] },
        });
        assert_eq!(Reader::default().read(made_up), []);
    }

    #[test]
    fn knows_where_a_search_looks() {
        let of = |name, input: Value| tool(name, &input).files;
        assert_eq!(of("Glob", json!({ "pattern": "**/*.md" })), [Path::new(".")]);
        assert_eq!(
            of("Grep", json!({ "pattern": "a..b", "path": "docs" })),
            [Path::new("docs")]
        );
        let out = [Path::new("."), Path::new("../*")];
        assert_eq!(of("Glob", json!({ "pattern": "../*" })), out);
        assert_eq!(of("Glob", json!({ "pattern": "/etc/*" })).len(), 2);
        assert_eq!(of("Glob", json!({ "pattern": "C:/*" })).len(), 2);
    }

    #[test]
    fn knows_the_versions_it_was_made_for() {
        assert!(is_tested("2.1.337") && is_tested("2.1.400"));
        assert!(!is_tested("2.2.0") && !is_tested("2.0.400") && !is_tested(""));
    }

    #[test]
    fn tells_a_limit_of_the_plan_once() {
        let told = |status: &str, more: &str| {
            format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":1798750800,"rateLimitType":"five_hour"{more}}}}}"#
            )
        };
        let mut reader = Reader::default();
        let mut limit = |line: &str| match &read(&mut reader, line)[..] {
            [] => None,
            [Out::Event(Event::Limits(limits))] => Some(limits[0].clone()),
            _ => panic!(),
        };
        let expected = |used, reached| Limit {
            name: "5-hour limit".into(),
            used,
            resets_at: Some(1_798_750_800),
            reached,
        };
        assert_eq!(limit(&told("allowed", "")), Some(expected(None, false)));
        assert_eq!(limit(&told("allowed", "")), None);
        assert_eq!(
            limit(&told("allowed_warning", r#","utilization":0.815"#)),
            Some(expected(Some(82), false))
        );
        assert_eq!(
            limit(&told("rejected", r#","utilization":1.02"#)),
            Some(expected(Some(100), true))
        );
        let paid = r#","utilization":1.02,"isUsingOverage":true"#;
        assert_eq!(limit(&told("rejected", paid)), Some(expected(Some(100), false)));
        assert_eq!(
            limit(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#),
            None
        );
    }

    /// As Claude Code 2.1.358 told it.
    #[test]
    fn reads_how_much_of_each_window_is_used() {
        let told = |five_hour: f64| {
            format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"allowed","resetsAt":1798884000,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"out_of_credits","isUsingOverage":false,"unifiedWindows":{{"five_hour":{{"utilization":{five_hour},"resetsAt":1798884000,"status":"allowed"}},"seven_day":{{"utilization":0.07,"resetsAt":1799470800,"status":"allowed"}}}},"usageScopes":{{"others":{{}}}}}}}}"#
            )
        };
        let mut reader = Reader::default();
        let mut limits = |line: &str| match &read(&mut reader, line)[..] {
            [] => vec![],
            [Out::Event(Event::Limits(limits))] => limits.clone(),
            _ => panic!(),
        };
        let limit = |name: &str, used, resets_at| Limit {
            name: name.into(),
            used: Some(used),
            resets_at: Some(resets_at),
            reached: false,
        };
        let weekly = limit("Weekly limit", 7, 1_799_470_800);
        let first = [limit("5-hour limit", 56, 1_798_884_000), weekly];
        assert_eq!(limits(&told(0.56)), first);
        assert_eq!(limits(&told(0.56)), []);
        assert_eq!(limits(&told(0.59)), [limit("5-hour limit", 59, 1_798_884_000)]);

        let extra = r#"{"type":"rate_limit_event","rate_limit_info":{"isUsingOverage":true,"unifiedWindows":{"seven_day":{"utilization":1,"status":"rejected"},"seven_day_overage_included":{"utilization":0.5,"status":"allowed"},"overage":{"utilization":1,"status":"rejected"}}}}"#;
        let found = limits(extra);
        let found: Vec<_> = found.iter().map(|l| (l.name.as_str(), l.used, l.reached)).collect();
        assert_eq!(
            found,
            [("Extra usage", Some(100), true), ("Weekly limit", Some(100), false)]
        );
    }

    #[test]
    fn reads_what_its_own_tools_kept_without_a_question() {
        let dir = tempfile::tempdir().unwrap();
        let results = dir.path().join("native-1/tool-results");
        std::fs::create_dir_all(&results).unwrap();
        let own = results.join("webfetch-1-a.pdf");
        std::fs::write(&own, "").unwrap();
        let other = dir.path().join("other-1/tool-results/a.pdf");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "").unwrap();
        let mut reader = Reader {
            native: Some("native-1".into()),
            ..Reader::default()
        };
        let mut ask = |tool: &str, file: &Path| {
            let input = json!({ "file_path": file });
            let request = json!({ "subtype": "can_use_tool", "tool_name": tool, "input": input });
            let out = reader.read(json!({ "type": "control_request", "request_id": "r", "request": request }));
            matches!(&out[..], [Out::Reply(reply)] if reply["response"]["response"]["behavior"] == "allow")
        };
        assert!(ask("Read", &own));
        assert!(!ask("Edit", &own));
        assert!(!ask("Read", &other));
        assert!(!ask("Read", &results.join("../../secret")));
        assert!(!ask("Read", &results.join("missing.pdf")));
    }

    #[test]
    fn a_diagnostic_is_no_reason() {
        let result = json!({ "type": "result", "is_error": true, "errors": ["[ede_diagnostic] result_type=user"] });
        let Event::TurnFinished { reason, .. } = finished(&result) else {
            panic!()
        };
        assert_eq!(reason.unwrap(), "Claude Code ended the turn without a reason.");
    }
}
