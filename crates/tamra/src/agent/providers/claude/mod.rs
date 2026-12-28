// SPDX-License-Identifier: GPL-3.0-or-later
//! Claude Code, as the user installed it and signed in to it. Tamra runs the program unmodified and
//! never sees a password, a code or a token.

mod messages;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Deserialize;
use serde_json::{json, Value};
use tempfile::TempPath;
use tokio::sync::mpsc;

use self::messages::{models, Out, Reader};
use super::super::process::{Line, Program};
use super::super::{
    Access, At, BoxFuture, Command, Detected, Event, Info, Model, Provider, Readiness, Server, Session, Start, WAITING,
};
use crate::fetch;
use crate::install::claude_code;
use crate::tools::version_of;

pub struct Claude;

/// The tools that only read. Claude Code would let them run, but the user's own settings can let
/// them read everywhere, and Tamra decides about that.
const READING: &[&str] = &["Read", "Glob", "Grep"];
/// The others that it gets. It has more, such as agents that work in the background, which would go
/// on after a turn.
const CHANGING: &[&str] = &[
    "Bash",
    "PowerShell",
    "Edit",
    "Write",
    "NotebookEdit",
    "WebFetch",
    "WebSearch",
];

/// How Tamra talks with it, whatever about.
const TALK: &[&str] = &[
    "-p",
    "--input-format=stream-json",
    "--output-format=stream-json",
    "--verbose",
    "--include-partial-messages",
    "--permission-prompt-tool=stdio",
    "--permission-mode=manual",
    // Not those of the project: a downloaded one could bring commands that run without asking.
    "--setting-sources=user",
    "--strict-mcp-config",
    "--disable-slash-commands",
];

impl Provider for Claude {
    fn info(&self) -> &'static Info {
        &Info {
            id: "claude",
            name: "Claude Code",
            home: "https://code.claude.com/docs/en/setup",
            sign_in: "claude auth login",
        }
    }

    fn detect(&self) -> BoxFuture<'_, Detected> {
        Box::pin(async {
            let Some(program) = claude_code() else {
                return Detected {
                    state: Readiness::Missing,
                    version: None,
                    account: None,
                };
            };
            let (version, status) = tokio::join!(version_of(&program), status(&program));
            let (state, account) = match status {
                Some(status) if status.logged_in => (Readiness::Ready, status.account()),
                Some(_) => (Readiness::SignedOut, None),
                None => (Readiness::Unknown, None),
            };
            Detected {
                state,
                version: version.ok(),
                account,
            }
        })
    }

    fn sign_in(&self) -> Option<(PathBuf, &'static [&'static str])> {
        Some((claude_code()?, &["auth", "login"]))
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>> {
        Box::pin(async {
            let program = claude_code().ok_or("Claude Code was not found on this computer.")?;
            let mut command = fetch::command(program);
            // Nothing is asked, so nothing is kept and no model works.
            command
                .args([TALK, &["--tools="]].concat())
                .current_dir(std::env::temp_dir())
                .env_remove("CLAUDECODE");
            let mut program = Program::start(command).map_err(|e| format!("Claude Code could not be started: {e}"))?;
            let mut found = Err("Claude Code did not name its models.".to_owned());
            if program.send(&hello()).await.is_ok() {
                while let Some(Line::Text(line)) = program.next().await {
                    if let Some(models) = serde_json::from_str(&line).ok().as_ref().and_then(models) {
                        found = Ok(models);
                        break;
                    }
                }
            }
            program.stop().await;
            found
        })
    }

    fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>> {
        Box::pin(async move {
            let program = claude_code().ok_or("Claude Code was not found on this computer.")?;
            // In a file, because the command line is short on Windows, and its shell knows no new lines.
            let guide = written(start.instructions).map_err(|e| format!("Claude Code could not be started: {e}"))?;
            let mut command = fetch::command(program);
            command.args(arguments(&start, &guide)).current_dir(&start.dir);
            // Set where Tamra itself was started by Claude Code, which refuses to run inside itself.
            command.env_remove("CLAUDECODE");
            let mut program = Program::start(command).map_err(|e| format!("Claude Code could not be started: {e}"))?;
            if let Err(error) = program.send(&hello()).await {
                let why = program.complaint().await.unwrap_or(error.to_string());
                program.stop().await;
                return Err(format!("Claude Code does not listen: {why}"));
            }
            let (commands, orders) = mpsc::channel(WAITING);
            let (to, events) = mpsc::channel(WAITING);
            tokio::spawn(async move {
                translate(program, orders, to).await;
                drop(guide);
            });
            Ok(Session { commands, events })
        })
    }
}

/// The first message, which Claude Code answers with what it can do.
fn hello() -> Value {
    json!({
        "type": "control_request",
        "request_id": "initialize",
        "request": { "subtype": "initialize" },
    })
}

/// The file is there until the answer is dropped.
fn written(text: &str) -> std::io::Result<TempPath> {
    let mut file = tempfile::Builder::new()
        .prefix("tamra-guide-")
        .suffix(".md")
        .tempfile()?;
    file.write_all(text.as_bytes())?;
    Ok(file.into_temp_path())
}

fn arguments(start: &Start, guide: &Path) -> Vec<OsString> {
    let tools = match start.access {
        Access::Look => READING.to_vec(),
        Access::Ask | Access::Edit => [READING, CHANGING].concat(),
    };
    // Asks for all of them, also for those that the user's own settings allow. Tamra answers.
    let servers = start.servers.iter().map(|s| format!("mcp__{}", s.name));
    let ask: Vec<_> = tools.iter().map(|t| (*t).to_owned()).chain(servers).collect();
    let settings = json!({ "permissions": { "ask": ask } });
    let mut arguments: Vec<OsString> = TALK.iter().map(Into::into).collect();
    arguments.push(format!("--tools={}", tools.join(",")).into());
    arguments.push(format!("--settings={settings}").into());
    arguments.push(format!("--mcp-config={}", servers_of(&start.servers)).into());
    let mut guided = OsString::from("--append-system-prompt-file=");
    guided.push(guide);
    arguments.push(guided);
    if let Some(native) = &start.resume {
        arguments.push(format!("--resume={native}").into());
    }
    if let Some(model) = &start.model {
        arguments.push(format!("--model={model}").into());
    }
    arguments
}

fn servers_of(servers: &[Server]) -> Value {
    let servers = servers.iter().map(|server| {
        let at = match &server.at {
            At::Program { path, env } => {
                let env: serde_json::Map<_, _> = env.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
                json!({ "command": path.to_string_lossy(), "env": env })
            }
            At::Address(url) => json!({ "type": "http", "url": url }),
        };
        (server.name.to_owned(), at)
    });
    json!({ "mcpServers": servers.collect::<serde_json::Map<_, _>>() })
}

/// What `claude auth status` tells. It also names the user, which is left out here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    logged_in: bool,
    #[serde(default)]
    auth_method: String,
    api_provider: Option<String>,
    subscription_type: Option<String>,
}

impl Status {
    fn account(&self) -> Option<String> {
        Some(match (self.auth_method.as_str(), &self.subscription_type) {
            ("api_key", _) => "API key".to_owned(),
            ("third_party", _) => self.api_provider.clone()?,
            (_, Some(plan)) => format!("Claude {plan} plan"),
            _ => return None,
        })
    }
}

async fn status(program: &Path) -> Option<Status> {
    let mut command = fetch::command(program);
    command
        .args(["auth", "status"])
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    // It fails when nobody is signed in, and still answers.
    let out = command.output().await.ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// Passes messages on in both directions until one side is gone, then stops the program.
async fn translate(mut program: Program, mut orders: mpsc::Receiver<Command>, to: mpsc::Sender<Event>) {
    let mut reader = Reader::default();
    let reason = 'talk: loop {
        tokio::select! {
            order = orders.recv() => {
                let Some(order) = order else { break None };
                let Some(message) = reader.order(order) else { continue };
                if let Err(error) = program.send(&message).await {
                    break Some(format!("Claude Code does not listen: {error}"));
                }
            }
            line = program.next() => {
                let message = match line {
                    None => break Some(program.complaint().await.unwrap_or("Claude Code ended.".to_owned())),
                    Some(Line::TooLong) => break Some("Claude Code sent a message that is too long.".to_owned()),
                    Some(Line::Text(line)) if line.trim().is_empty() => continue,
                    Some(Line::Text(line)) => match serde_json::from_str::<Value>(&line) {
                        Err(_) => break Some("Claude Code sent something that is no message.".to_owned()),
                        Ok(message) => message,
                    },
                };
                for out in reader.read(message) {
                    match out {
                        Out::Event(event) => if to.send(event).await.is_err() { break 'talk None },
                        Out::Reply(reply) => if let Err(error) = program.send(&reply).await {
                            break 'talk Some(format!("Claude Code does not listen: {error}"));
                        },
                    }
                }
            }
        }
    };
    program.stop().await;
    // Once it is gone, so that whoever waits for the end knows that nothing works on the project.
    if reason.is_some() {
        let _ = to.send(Event::Ended { reason }).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_closed_and_asks_for_everything() {
        let start = |access| Start {
            dir: "/x".into(),
            resume: Some("id".into()),
            model: None,
            access,
            servers: vec![
                Server {
                    name: "kicad-ai-mcp",
                    at: At::Program {
                        path: "/bin/k".into(),
                        env: &[("SHOWN", "on")],
                    },
                },
                Server {
                    name: "pcbparts",
                    at: At::Address("https://pcbparts.dev/mcp".into()),
                },
            ],
            instructions: "Be brief.",
        };
        let of = |access| {
            let arguments = arguments(&start(access), Path::new("/g.md")).into_iter();
            arguments.map(|a| a.into_string().unwrap()).collect::<Vec<_>>()
        };
        let value = |arguments: &[String], name: &str| {
            let found = arguments.iter().find_map(|a| a.strip_prefix(&format!("{name}=")));
            found.unwrap().to_owned()
        };
        let look = of(Access::Look);
        assert_eq!(value(&look, "--tools"), "Read,Glob,Grep");
        assert_eq!(value(&look, "--setting-sources"), "user");
        assert_eq!(value(&look, "--resume"), "id");
        assert_eq!(value(&look, "--append-system-prompt-file"), "/g.md");
        assert!(look.contains(&"--strict-mcp-config".to_owned()));
        let servers: Value = serde_json::from_str(&value(&look, "--mcp-config")).unwrap();
        assert_eq!(servers["mcpServers"]["kicad-ai-mcp"]["command"], "/bin/k");
        assert_eq!(servers["mcpServers"]["kicad-ai-mcp"]["env"]["SHOWN"], "on");
        assert_eq!(servers["mcpServers"]["pcbparts"]["type"], "http");

        let ask = of(Access::Ask);
        let settings: Value = serde_json::from_str(&value(&ask, "--settings")).unwrap();
        let asked = settings["permissions"]["ask"].as_array().unwrap();
        for tool in value(&ask, "--tools").split(',') {
            assert!(asked.contains(&tool.into()), "{tool}");
        }
        assert!(asked.contains(&"mcp__kicad-ai-mcp".into()) && asked.contains(&"mcp__pcbparts".into()));
    }

    #[test]
    fn the_guide_is_a_file_while_it_is_used() {
        let guide = written("Be brief.\n").unwrap();
        let path = guide.to_path_buf();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Be brief.\n");
        drop(guide);
        assert!(!path.exists());
    }

    #[test]
    fn tells_the_kind_of_account_and_not_whose_it_is() {
        let of = |status: Value| serde_json::from_value::<Status>(status).unwrap();
        let plan = json!({
            "loggedIn": true, "authMethod": "claude.ai", "email": "a@example.com", "subscriptionType": "max",
        });
        assert_eq!(of(plan).account().as_deref(), Some("Claude max plan"));
        let key = json!({ "loggedIn": true, "authMethod": "api_key", "apiProvider": "firstParty" });
        assert_eq!(of(key).account().as_deref(), Some("API key"));
        let other = json!({ "loggedIn": true, "authMethod": "third_party", "apiProvider": "bedrock" });
        assert_eq!(of(other).account().as_deref(), Some("bedrock"));
        assert!(!of(json!({ "loggedIn": false })).logged_in);
    }
}
