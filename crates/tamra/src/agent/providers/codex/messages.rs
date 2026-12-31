// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of `codex app-server`, and what they mean for Tamra. `codex app-server generate-ts`
//! writes down what they hold.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::super::{Answer, Command, Event, Finish, Kind, Limit, Model, Spent, Tool, Usage};
use super::super::talk::{is_within, number, percent, text, Out, Translator};

/// The first version that was tried, and the first that may differ.
const TESTED: std::ops::Range<[u32; 3]> = [0, 180, 0]..[0, 190, 0];
/// What Tamra puts before the names of its servers, so that no setting of the user is about them.
pub const OWN: &str = "tamra-";

/// Remembers what it takes to understand the next message.
pub struct Reader {
    /// Codex's id of the conversation.
    thread: String,
    model: String,
    account: Option<String>,
    /// Another model that the user chose, for the next turn.
    wanted: Option<String>,
    /// The running turn.
    turn: Option<String>,
    /// The user stopped the turn before its id was known.
    stopping: bool,
    /// What is still to be told from before the first order.
    first: Vec<Out>,
    /// Messages to the program so far. Those of the start have low numbers.
    sent: u64,
    /// The message that started the turn.
    prompt: u64,
    /// The requests that wait for an answer, by Tamra's name for them.
    asked: HashMap<String, Asked>,
    /// What runs now, by Codex's id.
    items: HashMap<String, Tool>,
    /// The commands that Codex asked about, and whether the user let them run.
    commands: HashMap<String, bool>,
    /// The answers whose words were streamed. They come once more as a whole.
    streamed: HashSet<String>,
    usage: Usage,
    /// All tokens of the conversation, as told last.
    total: u64,
    /// The limits as they were told last, by name.
    limits: HashMap<String, Limit>,
}

struct Asked {
    id: Value,
    about: About,
}

enum About {
    Mcp,
    /// The files that would be written.
    File(Vec<PathBuf>),
    /// The command's item, and whether it is more than reading.
    Command(String, bool),
}

impl Reader {
    pub fn new(thread: &Value, account: Option<String>) -> Self {
        let mut reader = Self {
            thread: text(&thread["thread"], "id").to_owned(),
            model: text(thread, "model").to_owned(),
            account,
            wanted: None,
            turn: None,
            stopping: false,
            first: vec![],
            sent: 1000,
            prompt: 0,
            asked: HashMap::new(),
            items: HashMap::new(),
            commands: HashMap::new(),
            streamed: HashSet::new(),
            usage: nothing_used(),
            total: 0,
            limits: HashMap::new(),
        };
        let started = reader.started();
        reader.first.push(started);
        reader
    }

    pub fn greeted(&mut self, version: &str) {
        if !is_within(version, TESTED) {
            self.notice(&format!(
                "Tamra was not tested with Codex {version}. Most things should work."
            ));
        }
    }

    pub fn notice(&mut self, text: &str) {
        self.first.push(Out::Event(Event::Notice { text: text.to_owned() }));
    }

    /// Takes what came before the conversation was there.
    pub fn missed(&mut self, messages: Vec<Value>) {
        for message in messages {
            let out = self.read_one(&message);
            self.first.extend(out);
        }
    }

    fn started(&self) -> Out {
        Out::Event(Event::Started {
            native: self.thread.clone(),
            model: Some(self.model.clone()).filter(|m| !m.is_empty()),
            account: self.account.clone(),
        })
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.sent += 1;
        json!({ "id": self.sent, "method": method, "params": params })
    }

    fn interrupt(&mut self, turn: &str) -> Value {
        let params = json!({ "threadId": self.thread, "turnId": turn });
        self.call("turn/interrupt", params)
    }

    fn read_one(&mut self, message: &Value) -> Vec<Out> {
        let params = &message["params"];
        let method = text(message, "method");
        if method.is_empty() {
            return self.answered(message);
        }
        if let Some(id) = message.get("id") {
            return self.asks(id, method, params);
        }
        // Another conversation, which Tamra did not start.
        if params["threadId"].as_str().is_some_and(|id| id != self.thread) {
            return vec![];
        }
        let events = match method {
            "turn/started" => return self.turn_started(text(&params["turn"], "id")),
            "item/agentMessage/delta" => {
                let message = text(params, "itemId").to_owned();
                self.streamed.insert(message.clone());
                let text = text(params, "delta").to_owned();
                vec![Event::Text { message, text }]
            }
            "item/started" => self.item_started(&params["item"]),
            "item/completed" => self.item_completed(&params["item"]),
            "serverRequest/resolved" => {
                let request = self.name_of(&params["requestId"]);
                let known = self.asked.remove(&request).is_some();
                known
                    .then_some(Event::ApprovalWithdrawn { request })
                    .into_iter()
                    .collect()
            }
            "thread/tokenUsage/updated" => {
                self.used(&params["tokenUsage"]);
                vec![]
            }
            "account/rateLimits/updated" => self.limited(&params["rateLimits"]).into_iter().collect(),
            "turn/completed" => {
                // Codex lets a command go on after its turn, also after a stop.
                let clean = json!({ "threadId": self.thread });
                let clean = self.call("thread/backgroundTerminals/clean", clean);
                let events = self.turn_completed(&params["turn"]).into_iter().map(Out::Event);
                return [Out::Reply(clean)].into_iter().chain(events).collect();
            }
            "mcpServer/startupStatus/updated" if params["status"] == "failed" => {
                let name = text(params, "name");
                let text = format!("Codex could not start {}.", name.strip_prefix(OWN).unwrap_or(name));
                vec![Event::Notice { text }]
            }
            "model/rerouted" => {
                let text = format!("Codex goes on with the model {}.", text(params, "toModel"));
                vec![Event::Notice { text }]
            }
            "warning" => vec![Event::Notice {
                text: text(params, "message").to_owned(),
            }],
            _ => vec![],
        };
        events.into_iter().map(Out::Event).collect()
    }

    /// Comes with every answer. What Codex leaves out has not changed.
    fn limited(&mut self, told: &Value) -> Option<Event> {
        let reached = !told["rateLimitReachedType"].is_null();
        let of = told["limitName"].as_str().map(|name| format!("{name}: "));
        let windows = ["primary", "secondary"].map(|key| &told[key]);
        let limits = windows
            .into_iter()
            .filter(|w| w["usedPercent"].is_number())
            .map(|window| {
                let name = match window["windowDurationMins"].as_u64() {
                    Some(10_080) => "Weekly limit".to_owned(),
                    Some(minutes) if minutes % 1440 == 0 => format!("{}-day limit", minutes / 1440),
                    Some(minutes) => format!("{}-hour limit", minutes.div_ceil(60)),
                    None => "Limit".to_owned(),
                };
                let used = percent(window["usedPercent"].as_f64().unwrap_or_default());
                Limit {
                    name: format!("{}{name}", of.as_deref().unwrap_or_default()),
                    used: Some(used),
                    resets_at: window["resetsAt"].as_u64(),
                    reached: reached && used == 100,
                }
            });
        let changed: Vec<Limit> = limits
            .filter(|limit| self.limits.insert(limit.name.clone(), limit.clone()).as_ref() != Some(limit))
            .collect();
        (!changed.is_empty()).then_some(Event::Limits(changed))
    }

    /// Codex numbers its requests from the start in every program.
    fn name_of(&self, id: &Value) -> String {
        let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        format!("{}-{id}", self.turn.as_deref().unwrap_or("turn"))
    }

    /// The answer to one of Tamra's own messages.
    fn answered(&mut self, message: &Value) -> Vec<Out> {
        // Others can fail because the turn is over, which is no harm.
        if message["id"] != self.prompt {
            return vec![];
        }
        match message.get("error") {
            Some(error) => {
                self.turn = None;
                vec![Out::Event(Event::TurnFinished {
                    result: Finish::Failed,
                    reason: Some(text(error, "message").to_owned()).filter(|r| !r.is_empty()),
                })]
            }
            None => self.turn_started(text(&message["result"]["turn"], "id")),
        }
    }

    /// Told twice, in either order.
    fn turn_started(&mut self, id: &str) -> Vec<Out> {
        if self.prompt == 0 || self.turn.is_some() || id.is_empty() {
            return vec![];
        }
        self.turn = Some(id.to_owned());
        if !std::mem::take(&mut self.stopping) {
            return vec![];
        }
        vec![Out::Reply(self.interrupt(id))]
    }

    fn asks(&mut self, id: &Value, method: &str, params: &Value) -> Vec<Out> {
        let is_ours = text(params, "threadId") == self.thread;
        let item = text(params, "itemId");
        let reply = |result: Value| vec![Out::Reply(json!({ "id": id, "result": result }))];
        let (about, tool) = match method {
            "mcpServer/elicitation/request" => {
                let meta = &params["_meta"];
                if !is_ours || text(meta, "codex_approval_kind") != "mcp_tool_call" {
                    return reply(json!({ "action": "decline", "content": null, "_meta": null }));
                }
                let tool = mcp(
                    text(params, "serverName"),
                    text(meta, "tool_name"),
                    &meta["tool_params"],
                );
                (About::Mcp, tool)
            }
            "item/fileChange/requestApproval" => match self.items.get(item) {
                // It asks for the whole folder from now on, or for something that was never named.
                Some(tool) if is_ours && params["grantRoot"].is_null() => {
                    (About::File(tool.files.clone()), tool.clone())
                }
                _ => return reply(json!({ "decision": "decline" })),
            },
            "item/commandExecution/requestApproval" => {
                if !is_ours {
                    return reply(json!({ "decision": "decline" }));
                }
                let is_retry = text(params, "approvalId").starts_with("sandbox-retry");
                let known = self.commands.get(item).copied();
                if is_retry && known == Some(true) {
                    // The user let it run, and it could not do its work in the sandbox.
                    return reply(json!({ "decision": "accept" }));
                }
                self.commands.insert(item.to_owned(), false);
                let mut tool = command(params);
                if is_retry || !params["networkApprovalContext"].is_null() {
                    tool = as_shell(params);
                }
                (About::Command(item.to_owned(), tool.kind == Kind::Shell), tool)
            }
            _ => {
                tracing::info!(method, "a request of Codex was refused");
                let error = json!({ "code": -32601, "message": "Tamra does not know this request." });
                return vec![Out::Reply(json!({ "id": id, "error": error }))];
            }
        };
        let request = self.name_of(id);
        self.asked.insert(request.clone(), Asked { id: id.clone(), about });
        vec![Out::Event(Event::ApprovalWanted {
            request,
            tool,
            plan: None,
            no_way_back: None,
        })]
    }

    fn item_started(&mut self, item: &Value) -> Vec<Event> {
        let Some(tool) = tool(item) else { return vec![] };
        let call = text(item, "id").to_owned();
        self.items.insert(call.clone(), tool.clone());
        vec![Event::ToolStarted { call, tool }]
    }

    fn item_completed(&mut self, item: &Value) -> Vec<Event> {
        let id = text(item, "id").to_owned();
        if text(item, "type") == "contextCompaction" {
            return vec![Event::Compacted];
        }
        if text(item, "type") == "agentMessage" {
            let text = text(item, "text").to_owned();
            let is_new = !self.streamed.remove(&id) && !text.is_empty();
            return is_new
                .then_some(Event::Text { message: id, text })
                .into_iter()
                .collect();
        }
        // One that was stopped with its turn.
        if self.turn.is_none() {
            return vec![];
        }
        let mut events = vec![];
        if self.items.remove(&id).is_none() {
            match tool(item) {
                Some(tool) => events.push(Event::ToolStarted { call: id.clone(), tool }),
                None => return vec![],
            }
        }
        events.push(Event::ToolFinished {
            call: id,
            ok: text(item, "status") == "completed" && item["exitCode"].as_i64().unwrap_or(0) == 0,
            output: output(item),
        });
        events
    }

    fn used(&mut self, tokens: &Value) {
        let (last, total) = (&tokens["last"], number(&tokens["total"], "totalTokens"));
        // It is also told again without a new call, and for the turns before.
        if self.turn.is_none() || total == self.total {
            self.total = total;
            return;
        }
        self.total = total;
        self.usage.calls += 1;
        self.usage.context = Some(number(last, "inputTokens"));
        let [spent] = &mut self.usage.models[..] else { return };
        let (cached, written) = (number(last, "cachedInputTokens"), number(last, "cacheWriteInputTokens"));
        spent.input += number(last, "inputTokens").saturating_sub(cached + written);
        spent.cache_read += cached;
        spent.cache_written += written;
        spent.output += number(last, "outputTokens");
        spent.window = tokens["modelContextWindow"].as_u64();
    }

    fn turn_completed(&mut self, turn: &Value) -> Vec<Event> {
        self.turn = None;
        self.prompt = 0;
        let stopped = self.items.drain().map(|(call, _)| Event::ToolFinished {
            call,
            ok: false,
            output: String::new(),
        });
        let stopped: Vec<_> = stopped.collect();
        self.commands.clear();
        let mut usage = std::mem::replace(&mut self.usage, nothing_used());
        usage.models.iter_mut().for_each(|m| m.model.clone_from(&self.model));
        let used = (usage.calls > 0).then_some(Event::Usage(usage));
        let error = &turn["error"];
        let result = match text(turn, "status") {
            "completed" => Finish::Done,
            "interrupted" => Finish::Interrupted,
            _ => Finish::Failed,
        };
        let reason = if error["codexErrorInfo"] == "unauthorized" {
            "Codex is not signed in any more. Sign in under Settings, then ask again."
        } else {
            text(error, "message")
        };
        let reason = Some(reason.to_owned()).filter(|r| !r.is_empty() && result == Finish::Failed);
        stopped
            .into_iter()
            .chain(used)
            .chain([Event::TurnFinished { result, reason }])
            .collect()
    }
}

impl Translator for Reader {
    fn order(&mut self, order: Command) -> Vec<Value> {
        match order {
            Command::Prompt(text) => {
                let mut params = json!({ "threadId": self.thread, "input": said(&text) });
                if let Some(model) = &self.wanted {
                    params["model"] = json!(model);
                }
                let message = self.call("turn/start", params);
                self.prompt = self.sent;
                self.stopping = false;
                vec![message]
            }
            Command::Model(model) => {
                self.wanted = Some(model);
                vec![]
            }
            Command::Interrupt => match self.turn.clone() {
                Some(turn) => vec![self.interrupt(&turn)],
                None => {
                    self.stopping = self.prompt != 0;
                    vec![]
                }
            },
            Command::Answer { request, answer } => {
                let Some(Asked { id, about }) = self.asked.remove(&request) else {
                    return vec![];
                };
                let allow = answer == Answer::Allow;
                let result = match about {
                    About::Mcp => {
                        json!({ "action": if allow { "accept" } else { "decline" }, "content": null, "_meta": null })
                    }
                    About::File(files) => {
                        if allow {
                            make_folders(&files);
                        }
                        json!({ "decision": if allow { "accept" } else { "decline" } })
                    }
                    About::Command(item, is_more) => {
                        self.commands.insert(item, allow && is_more);
                        json!({ "decision": if allow { "accept" } else { "decline" } })
                    }
                };
                let mut messages = vec![json!({ "id": id, "result": result })];
                // A refusal has no room for a reason, so that is said to the running turn.
                if let (Answer::Deny(why), Some(turn)) = (answer, self.turn.clone()) {
                    let text = format!("The last tool call was refused. {why}");
                    let params = json!({ "threadId": self.thread, "expectedTurnId": turn, "input": said(&text) });
                    messages.push(self.call("turn/steer", params));
                }
                messages
            }
        }
    }

    fn read(&mut self, message: Value) -> Vec<Out> {
        let mut out = std::mem::take(&mut self.first);
        if self.prompt != 0 && self.turn.is_none() {
            if let Some(model) = self
                .wanted
                .take_if(|_| message["id"] == self.prompt && message.get("error").is_none())
            {
                self.model = model;
                out.push(self.started());
            }
        }
        out.extend(self.read_one(&message));
        out
    }
}

fn nothing_used() -> Usage {
    Usage {
        calls: 0,
        ms: None,
        context: None,
        models: vec![Spent {
            model: String::new(),
            input: 0,
            cache_read: 0,
            cache_written: 0,
            output: 0,
            cost_usd: None,
            window: None,
        }],
    }
}

fn said(text: &str) -> Value {
    json!([{ "type": "text", "text": text, "text_elements": [] }])
}

fn mcp(server: &str, name: &str, input: &Value) -> Tool {
    // One that is not Tamra's keeps a name that Tamra does not trust.
    let server = server
        .strip_prefix(OWN)
        .map_or_else(|| format!("{server} (yours)"), str::to_owned);
    Tool {
        kind: Kind::Mcp(server),
        name: name.to_owned(),
        files: vec![],
        input: input.clone(),
    }
}

fn tool(item: &Value) -> Option<Tool> {
    Some(match text(item, "type") {
        "commandExecution" => command(item),
        "fileChange" => file_change(item),
        "mcpToolCall" => mcp(text(item, "server"), text(item, "tool"), &item["arguments"]),
        "imageView" => Tool {
            kind: Kind::Read,
            name: "View".to_owned(),
            files: vec![text(item, "path").into()],
            input: Value::Null,
        },
        _ => return None,
    })
}

/// Codex cannot make a folder in its sandbox, and then does not write the file that the user allowed.
fn make_folders(files: &[PathBuf]) {
    for folder in files.iter().filter(|f| f.is_absolute()).filter_map(|f| f.parent()) {
        if let Err(error) = std::fs::create_dir_all(folder) {
            tracing::warn!(%error, "no folder for a file of Codex");
        }
    }
}

fn file_change(item: &Value) -> Tool {
    let changes = item["changes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut files = vec![];
    let mut texts = vec![];
    for change in changes {
        let (path, diff) = (text(change, "path"), text(change, "diff"));
        let moved = change["kind"]["move_path"].as_str();
        files.extend([Some(path), moved].into_iter().flatten().map(PathBuf::from));
        let what = match (text(&change["kind"], "type"), moved) {
            (_, Some(to)) => format!("Move {path} to {to}\n"),
            ("delete", _) => format!("Delete {path}\n"),
            _ if changes.len() > 1 => format!("{path}\n"),
            _ => String::new(),
        };
        texts.push(what + diff);
    }
    Tool {
        kind: Kind::Write,
        name: "Edit".to_owned(),
        files,
        input: json!({ "diff": texts.join("\n") }),
    }
}

/// A command counts as reading if Codex knows each of its parts, and which files they read. It then
/// runs where it can only read, whatever it is.
fn command(params: &Value) -> Tool {
    let cwd = Path::new(text(params, "cwd"));
    let actions = params["commandActions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    // Only for reading a file does Codex tell where a `cd` before it leads.
    let moves = text(params, "command")
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "cd");
    let files = actions.iter().map(|action| match text(action, "type") {
        "read" => Some(vec![cwd.join(action["path"].as_str()?)]),
        "listFiles" | "search" if !moves => looks_in(cwd, text(action, "command")),
        _ => None,
    });
    match files.collect::<Option<Vec<_>>>().map(|files| files.concat()) {
        Some(files) if !files.is_empty() => Tool {
            kind: Kind::Read,
            name: "Shell".to_owned(),
            files,
            input: json!({ "command": params["command"] }),
        },
        _ => as_shell(params),
    }
}

/// Where a command lists or searches, with everything in it that may be a place. Codex itself names
/// only the last part of one place: `docs` for `/home/me/docs`, and nothing for `/`. `None` if that
/// cannot be told for sure.
fn looks_in(cwd: &Path, command: &str) -> Option<Vec<PathBuf>> {
    let mut places = vec![cwd.to_owned()];
    // The shell or the system could read more into these than is seen here.
    if command.is_empty() || command.contains("..") || command.contains(['~', '$', '`', '\\']) {
        return None;
    }
    let words = command.split(|c: char| c.is_whitespace() || "'\"=".contains(c));
    for word in words.filter(|word| !word.is_empty()) {
        // These run a program for each file.
        let runs = word.starts_with("--pre") || word.starts_with("--exec") || word.starts_with("-exec");
        if runs || ["-x", "-X", "-ok", "-okdir"].contains(&word) || word.get(1..2) == Some(":") {
            return None;
        }
        let place = cwd.join(word);
        if word.contains('/') || place.exists() {
            places.push(place);
        }
    }
    Some(places)
}

fn as_shell(params: &Value) -> Tool {
    let mut input = json!({ "command": params["command"], "cwd": params["cwd"] });
    for (from, to) in [("reason", "description"), ("networkApprovalContext", "network")] {
        if !params[from].is_null() {
            input[to] = params[from].clone();
        }
    }
    Tool {
        kind: Kind::Shell,
        name: "Shell".to_owned(),
        files: vec![],
        input,
    }
}

fn output(item: &Value) -> String {
    if let Some(output) = item["aggregatedOutput"].as_str() {
        return output.to_owned();
    }
    if let Some(error) = item["error"]["message"].as_str() {
        return error.to_owned();
    }
    let parts = item["result"]["content"].as_array().into_iter().flatten();
    let parts = parts.map(|part| match text(part, "type") {
        "text" => text(part, "text").to_owned(),
        kind => format!("[{kind}]"),
    });
    parts.collect::<Vec<_>>().join("\n")
}

/// The kind of account, and never whose it is.
pub fn account_of(answer: &Value) -> Option<String> {
    let account = &answer["account"];
    Some(match text(account, "type") {
        "apiKey" => "API key".to_owned(),
        "chatgpt" => match text(account, "planType") {
            "" | "unknown" => "ChatGPT".to_owned(),
            plan => format!("ChatGPT {} plan", plan.replace('_', " ")),
        },
        "amazonBedrock" => "Amazon Bedrock".to_owned(),
        "gcp" => "Google Cloud".to_owned(),
        _ => return None,
    })
}

/// The usual one first.
pub fn models_in(answer: &Value) -> Vec<Model> {
    let models = answer["data"].as_array().into_iter().flatten();
    let mut models: Vec<_> = models
        .filter(|m| m["hidden"] != true && !text(m, "model").is_empty())
        .collect();
    models.sort_by_key(|m| m["isDefault"] != true);
    let models = models.into_iter().map(|model| Model {
        id: text(model, "model").to_owned(),
        name: text(model, "displayName").to_owned(),
        about: text(model, "description").to_owned(),
    });
    models.collect()
}

/// The names of the MCP servers in the user's own settings. The rest of them is not looked at.
pub fn servers_in(answer: &Value) -> Vec<String> {
    let servers = answer["config"]["mcp_servers"].as_object();
    servers.into_iter().flat_map(|s| s.keys().cloned()).collect()
}

/// The files of the skills that Codex found: those of the project, of the user and its own.
pub fn skills_in(answer: &Value) -> Vec<String> {
    let folders = answer["data"].as_array().into_iter().flatten();
    let skills = folders.flat_map(|folder| folder["skills"].as_array().into_iter().flatten());
    skills
        .map(|skill| text(skill, "path").to_owned())
        .filter(|path| !path.is_empty())
        .collect()
}

/// It comes as `tamra/0.180.0 (…)`: the client's name with Codex's version.
pub fn version_in(hello: &Value) -> String {
    let agent = text(hello, "userAgent").split_whitespace().next().unwrap_or_default();
    agent.rsplit('/').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> Reader {
        let mut reader = Reader::new(&json!({ "thread": { "id": "t" }, "model": "big" }), None);
        let started = Out::Event(Event::Started {
            native: "t".into(),
            model: Some("big".into()),
            account: None,
        });
        assert_eq!(
            reader.read(json!({ "method": "thread/started", "params": {} })),
            [started]
        );
        reader
    }

    /// One whose turn runs.
    fn working() -> Reader {
        let mut reader = reader();
        let sent = reader.order(Command::Prompt("hi".into()));
        assert_eq!(sent[0]["method"], "turn/start");
        assert!(reader
            .read(json!({ "id": sent[0]["id"], "result": { "turn": { "id": "turn" } } }))
            .is_empty());
        reader
    }

    fn asks_to_run(id: u64, more: Value) -> Value {
        let mut params = json!({ "threadId": "t", "itemId": "i", "command": "x", "cwd": "/p" });
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({ "id": id, "method": "item/commandExecution/requestApproval", "params": params })
    }

    fn wanted(out: &[Out]) -> (&str, &Tool) {
        match out {
            [Out::Event(Event::ApprovalWanted { request, tool, .. })] => (request, tool),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn finds_the_skills_of_every_folder() {
        let answer = json!({ "data": [
            { "cwd": "/x", "skills": [{ "name": "a", "path": "/x/a/SKILL.md" }, { "name": "b", "path": "/b/SKILL.md" }] },
            { "cwd": "/y", "skills": [] },
        ] });
        assert_eq!(skills_in(&answer), ["/x/a/SKILL.md", "/b/SKILL.md"]);
        assert!(skills_in(&json!({})).is_empty());
    }

    #[test]
    fn a_command_reads_only_if_all_its_parts_do() {
        let read = json!({ "type": "read", "path": "a.md" });
        let of = |actions: Value| command(&json!({ "command": "x", "cwd": "/p", "commandActions": actions }));
        let tool = of(json!([read, { "type": "search", "command": "rg x", "path": null }]));
        assert_eq!(
            (tool.kind, tool.files),
            (Kind::Read, vec!["/p/a.md".into(), "/p".into()])
        );
        assert_eq!(of(json!([read, { "type": "unknown" }])).kind, Kind::Shell);
        assert_eq!(of(json!([{ "type": "read", "path": null }])).kind, Kind::Shell);
        assert_eq!(of(json!([])).kind, Kind::Shell);
        assert_eq!(of(Value::Null).kind, Kind::Shell);
    }

    /// The names are those that Codex 0.180.0 gave for these commands.
    #[test]
    fn a_command_that_lists_or_searches_names_all_its_places() {
        let of = |whole: &str, part: &str, path: Value| {
            let action = json!({ "type": "listFiles", "command": part, "path": path });
            command(&json!({ "command": whole, "cwd": "/p", "commandActions": [action] }))
        };
        for (line, path, files) in [
            ("ls", Value::Null, vec!["/p"]),
            ("ls docs", json!("docs"), vec!["/p"]),
            ("ls /", json!(""), vec!["/p", "/"]),
            ("rg S /home/me/docs", json!("docs"), vec!["/p", "/home/me/docs"]),
            ("ls docs /home/me/docs", json!("docs"), vec!["/p", "/home/me/docs"]),
            (
                "rg --file=/etc/hosts a/b",
                json!("b"),
                vec!["/p", "/etc/hosts", "/p/a/b"],
            ),
        ] {
            let tool = of(line, line, path);
            let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
            assert_eq!((tool.kind, tool.files), (Kind::Read, files), "{line}");
        }
        for line in [
            "ls ..",
            "ls ~",
            "rg S $HOME",
            r"dir \\nas",
            "dir C:",
            "rg --pre x S",
            "fd a -x x",
            "find . -exec x",
        ] {
            assert_eq!(of(line, line, Value::Null).kind, Kind::Shell, "{line}");
        }
        assert_eq!(of("cd /home/me && ls", "ls", Value::Null).kind, Kind::Shell);
    }

    #[test]
    fn asks_again_without_the_sandbox_only_if_the_user_did_not_say_yes() {
        let retry = |id| asks_to_run(id, json!({ "approvalId": "sandbox-retry:1" }));
        let mut reader = working();
        let out = reader.read(asks_to_run(1, json!({})));
        let request = wanted(&out).0.to_owned();
        let answer = Answer::Allow;
        assert_eq!(
            reader.order(Command::Answer { request, answer }),
            [json!({ "id": 1, "result": { "decision": "accept" } })]
        );
        let accepted = json!({ "id": 2, "result": { "decision": "accept" } });
        assert_eq!(reader.read(retry(2)), [Out::Reply(accepted)]);

        // Tamra lets reading pass by itself, and that is no yes to more.
        let mut reader = working();
        let out = reader.read(asks_to_run(
            1,
            json!({ "commandActions": [{ "type": "read", "path": "a" }] }),
        ));
        let (request, tool) = wanted(&out);
        assert_eq!(tool.kind, Kind::Read);
        let request = request.to_owned();
        reader.order(Command::Answer {
            request,
            answer: Answer::Allow,
        });
        assert_eq!(wanted(&reader.read(retry(2))).1.kind, Kind::Shell);
    }

    #[test]
    fn shows_what_changes_and_makes_the_folder_for_it() {
        let work = tempfile::tempdir().unwrap();
        let file = work.path().join("docs/brief.md");
        let item = |changes: Value| json!({ "id": "i", "type": "fileChange", "changes": changes });
        let add = json!({ "path": file, "diff": "# Brief", "kind": { "type": "add" } });
        let mut reader = working();
        reader.read(json!({ "method": "item/started", "params": { "threadId": "t", "item": item(json!([add])) } }));
        let params = json!({ "threadId": "t", "itemId": "i" });
        let out = reader.read(json!({ "id": 1, "method": "item/fileChange/requestApproval", "params": params }));
        let (request, tool) = wanted(&out);
        assert_eq!(
            (&tool.kind, &tool.files, &tool.input),
            (&Kind::Write, &vec![file.clone()], &json!({ "diff": "# Brief" }))
        );
        assert!(!work.path().join("docs").exists());
        let request = request.to_owned();
        reader.order(Command::Answer {
            request,
            answer: Answer::Allow,
        });
        assert!(work.path().join("docs").exists());

        let gone = json!({ "path": "/p/a", "diff": "old", "kind": { "type": "delete" } });
        let shown = file_change(&item(json!([gone, add]))).input.to_string();
        assert!(shown.contains("Delete /p/a") && shown.contains("brief.md"), "{shown}");
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        let mut reader = working();
        let mut other = asks_to_run(1, json!({}));
        other["params"]["threadId"] = json!("another");
        let declined = |id| Out::Reply(json!({ "id": id, "result": { "decision": "decline" } }));
        assert_eq!(reader.read(other), [declined(1)]);
        let params = json!({ "threadId": "t", "itemId": "never seen" });
        let file = json!({ "id": 2, "method": "item/fileChange/requestApproval", "params": params });
        assert_eq!(reader.read(file), [declined(2)]);
        let out = reader.read(json!({ "id": 3, "method": "item/permissions/requestApproval", "params": params }));
        assert!(matches!(&out[..], [Out::Reply(reply)] if reply["error"]["code"] == -32601));
    }

    #[test]
    fn tells_the_reason_of_a_refusal_to_the_turn() {
        let mut reader = working();
        let request = wanted(&reader.read(asks_to_run(1, json!({})))).0.to_owned();
        let answer = Answer::Deny("Use 4k7.".into());
        let sent = reader.order(Command::Answer {
            request: request.clone(),
            answer,
        });
        assert_eq!(sent[0]["result"]["decision"], "decline");
        assert_eq!(
            (&sent[1]["method"], &sent[1]["params"]["expectedTurnId"]),
            (&json!("turn/steer"), &json!("turn"))
        );
        assert!(sent[1].to_string().contains("Use 4k7."));
        assert!(
            reader
                .order(Command::Answer {
                    request,
                    answer: Answer::Allow
                })
                .is_empty(),
            "answered twice"
        );
    }

    #[test]
    fn stops_a_turn_whose_id_comes_later() {
        let mut reader = reader();
        assert!(reader.order(Command::Interrupt).is_empty());
        reader.order(Command::Prompt("hi".into()));
        assert!(reader.order(Command::Interrupt).is_empty());
        let out =
            reader.read(json!({ "method": "turn/started", "params": { "threadId": "t", "turn": { "id": "a" } } }));
        assert!(matches!(&out[..], [Out::Reply(m)] if m["method"] == "turn/interrupt" && m["params"]["turnId"] == "a"));
    }

    #[test]
    fn leaves_no_command_running_after_a_turn() {
        let mut reader = working();
        let item = |status: &str| json!({ "id": "i", "type": "commandExecution", "command": "x", "cwd": "/p", "status": status });
        let told = |method: &str, what: &str, value: Value| json!({ "method": method, "params": { "threadId": "t", what: value } });
        reader.read(told("item/started", "item", item("inProgress")));
        let turn = json!({ "id": "turn", "status": "interrupted" });
        let out = reader.read(told("turn/completed", "turn", turn));
        let [Out::Reply(clean), Out::Event(stopped), Out::Event(finished)] = &out[..] else {
            panic!("{out:?}")
        };
        assert_eq!(clean["method"], "thread/backgroundTerminals/clean");
        assert!(matches!(stopped, Event::ToolFinished { ok: false, .. }));
        assert!(matches!(
            finished,
            Event::TurnFinished {
                result: Finish::Interrupted,
                ..
            }
        ));
        assert!(reader
            .read(told("item/completed", "item", item("completed")))
            .is_empty());
    }

    #[test]
    fn tells_when_the_conversation_was_shortened() {
        let item = json!({ "type": "contextCompaction", "id": "i" });
        let message = |method: &str| json!({ "method": method, "params": { "threadId": "t", "item": item.clone() } });
        let mut reader = reader();
        assert!(reader.read(message("item/started")).is_empty());
        let out = reader.read(message("item/completed"));
        assert!(matches!(&out[..], [Out::Event(Event::Compacted)]), "{out:?}");
    }

    #[test]
    fn tells_the_limits_of_the_plan_when_they_change() {
        let mut reader = reader();
        let mut limits = |primary: u64, reached: Value| {
            let window = |used: u64, minutes: u64| json!({ "usedPercent": used, "windowDurationMins": minutes, "resetsAt": 1_798_750_800 });
            let told = json!({
                "limitId": "codex", "limitName": null, "rateLimitReachedType": reached,
                "primary": window(primary, 300), "secondary": window(12, 10_080),
            });
            let told = json!({ "method": "account/rateLimits/updated", "params": { "rateLimits": told } });
            let words = |l: &Limit| format!("{} {:?} {}", l.name, l.used.unwrap(), l.reached);
            match &reader.read(told)[..] {
                [] => vec![],
                [Out::Event(Event::Limits(limits))] => limits.iter().map(words).collect(),
                _ => panic!(),
            }
        };
        assert_eq!(
            limits(40, Value::Null),
            ["5-hour limit 40 false", "Weekly limit 12 false"]
        );
        assert_eq!(limits(40, Value::Null), Vec::<String>::new());
        assert_eq!(limits(100, json!("rate_limit_reached")), ["5-hour limit 100 true"]);
    }

    #[test]
    fn changes_the_model_with_the_next_turn() {
        let mut reader = reader();
        assert!(reader.order(Command::Model("small".into())).is_empty());
        let sent = reader.order(Command::Prompt("hi".into()));
        assert_eq!(sent[0]["params"]["model"], "small");
        let out = reader.read(json!({ "id": sent[0]["id"], "result": { "turn": { "id": "a" } } }));
        assert!(matches!(&out[..], [Out::Event(Event::Started { model: Some(m), .. })] if m == "small"));
    }

    #[test]
    fn a_turn_that_does_not_start_has_failed() {
        let mut reader = reader();
        let sent = reader.order(Command::Prompt("hi".into()));
        let out = reader.read(json!({ "id": sent[0]["id"], "error": { "code": 1, "message": "No such model" } }));
        let failed = Event::TurnFinished {
            result: Finish::Failed,
            reason: Some("No such model".into()),
        };
        assert_eq!(out, [Out::Event(failed)]);
    }

    #[test]
    fn counts_each_call_once() {
        let mut reader = working();
        let told = |total: u64| {
            let last = json!({ "totalTokens": 105, "inputTokens": 100, "cachedInputTokens": 60, "outputTokens": 5 });
            let usage = json!({ "total": { "totalTokens": total }, "last": last, "modelContextWindow": 1000 });
            json!({ "method": "thread/tokenUsage/updated", "params": { "threadId": "t", "tokenUsage": usage } })
        };
        for total in [105, 105, 210] {
            assert!(reader.read(told(total)).is_empty());
        }
        let turn = json!({ "id": "turn", "status": "completed", "error": null });
        let out = reader.read(json!({ "method": "turn/completed", "params": { "threadId": "t", "turn": turn } }));
        let [Out::Reply(_), Out::Event(Event::Usage(usage)), Out::Event(Event::TurnFinished {
            result: Finish::Done, ..
        })] = &out[..]
        else {
            panic!("{out:?}")
        };
        let spent = &usage.models[0];
        assert_eq!(
            (usage.calls, usage.context, spent.model.as_str()),
            (2, Some(100), "big")
        );
        assert_eq!(
            (spent.input, spent.cache_read, spent.output, spent.window),
            (80, 120, 10, Some(1000))
        );
    }

    #[test]
    fn reads_what_codex_tells_about_itself() {
        let plan = json!({ "account": { "type": "chatgpt", "planType": "plus", "email": "a@b" } });
        assert_eq!(account_of(&plan).as_deref(), Some("ChatGPT plus plan"));
        assert_eq!(account_of(&json!({ "account": null })), None);
        let version = version_in(&json!({ "userAgent": "tamra/0.180.0-alpha.5.1 (Windows; x64)" }));
        assert_eq!(version, "0.180.0-alpha.5.1");
        assert!(is_within(&version, TESTED));
        let model = |id: &str, usual: bool, hidden: bool| json!({ "model": id, "displayName": id, "description": "", "isDefault": usual, "hidden": hidden });
        let models = json!({ "data": [model("a", false, false), model("b", true, false), model("c", false, true)] });
        let ids: Vec<_> = models_in(&models).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["b", "a"]);
    }
}
