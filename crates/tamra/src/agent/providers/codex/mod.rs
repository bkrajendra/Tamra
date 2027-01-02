// SPDX-License-Identifier: GPL-3.0-or-later
//! Codex, as the user installed it and signed in to it, over `codex app-server`. Tamra runs the
//! program unmodified and never sees a password, a code or a token.

mod messages;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;

use self::messages::{account_of, models_in, servers_in, skills_in, version_in, Reader, OWN};
use super::super::process::{Line, Program};
use super::super::{
    Access, At, BoxFuture, Detected, Info, Model, Provider, Readiness, Server, Session, Start, WAITING,
};
use super::talk::{talk, text};
use crate::fetch;
use crate::tools::version_of;

pub struct Codex;

/// How long it may take until a conversation can begin.
const PATIENCE: Duration = Duration::from_secs(60);
const NOT_FOUND: &str = "Codex was not found on this computer.";

impl Provider for Codex {
    fn info(&self) -> &'static Info {
        &Info {
            id: "codex",
            name: "Codex",
            home: "https://learn.chatgpt.com/docs/codex/cli",
            sign_in: "codex login",
        }
    }

    fn detect(&self) -> BoxFuture<'_, Detected> {
        Box::pin(async {
            let Some(program) = codex() else {
                return Detected {
                    state: Readiness::Missing,
                    version: None,
                    account: None,
                };
            };
            let (version, answer) = tokio::join!(version_of(&program), ask_once(&program, "account/read", json!({})));
            let (state, account) = match answer {
                Ok(answer) if is_signed_out(&answer) => (Readiness::SignedOut, None),
                Ok(answer) => (Readiness::Ready, account_of(&answer)),
                Err(why) => {
                    tracing::warn!(why, "Codex did not tell who is signed in");
                    (Readiness::Unknown, None)
                }
            };
            Detected {
                state,
                version: version.ok(),
                account,
            }
        })
    }

    fn sign_in(&self) -> Option<(PathBuf, &'static [&'static str])> {
        Some((codex()?, &["login"]))
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>> {
        Box::pin(async {
            let program = codex().ok_or(NOT_FOUND)?;
            Ok(models_in(&ask_once(&program, "model/list", json!({})).await?))
        })
    }

    fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>> {
        Box::pin(async move {
            let mut line = Connection::open(&codex().ok_or(NOT_FOUND)?, &start.dir)?;
            let reader = match tokio::time::timeout(PATIENCE, begin(&mut line, &start)).await {
                Ok(Ok(reader)) => reader,
                failed => {
                    line.program.stop().await;
                    return Err(failed.map_or("Codex did not answer in time.".to_owned(), |r| {
                        r.err().unwrap_or_default()
                    }));
                }
            };
            let (commands, orders) = mpsc::channel(WAITING);
            let (to, events) = mpsc::channel(WAITING);
            tokio::spawn(async move { talk("Codex", line.program, reader, orders, to).await });
            Ok(Session { commands, events })
        })
    }
}

/// Codex's own program, or the copy in its desktop app.
fn codex() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd"]
    } else {
        &["codex"]
    };
    let found = fetch::find(names).or_else(in_the_app)?;
    if found.extension().is_none_or(|e| e != "cmd") {
        return Some(found);
    }
    // npm puts a script before the program, and stopping that would leave the program running.
    let modules = found.with_file_name("node_modules").join("@openai");
    let kinds = [("x64", "x86_64"), ("arm64", "aarch64")];
    let behind = kinds.iter().flat_map(|(short, long)| {
        let inner = format!("codex-win32-{short}/vendor/{long}-pc-windows-msvc/bin/codex.exe");
        [
            modules.join("codex/node_modules/@openai").join(&inner),
            modules.join(&inner),
        ]
    });
    Some(behind.into_iter().find(|p| p.is_file()).unwrap_or(found))
}

/// The desktop app has the same program, and works with the same sign-in.
#[cfg(target_os = "macos")]
fn in_the_app() -> Option<PathBuf> {
    let program = PathBuf::from("/Applications/Codex.app/Contents/Resources/codex");
    program.is_file().then_some(program)
}

/// The store keeps the app in a folder that gets another name with each version.
#[cfg(windows)]
fn in_the_app() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::null_mut;
    use windows_sys::w;
    use windows_sys::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};

    let family = w!("OpenAI.Codex_2p2nqsd0c76g0");
    let (mut count, mut length) = (0, 0);
    // SAFETY: `family` ends with a zero. Without room for names it only tells how much they need.
    unsafe { GetPackagesByPackageFamily(family, &mut count, null_mut(), &mut length, null_mut()) };
    if count == 0 {
        return None;
    }
    let mut starts = vec![null_mut(); count as usize];
    let mut names = vec![0; length as usize];
    // SAFETY: both have the room that the numbers say. `starts` then points into `names`, which lives on.
    let failed =
        unsafe { GetPackagesByPackageFamily(family, &mut count, starts.as_mut_ptr(), &mut length, names.as_mut_ptr()) };
    if failed != 0 {
        return None;
    }
    let mut path = vec![0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the name ends with a zero, and `path` has the room that `length` says.
    let failed = unsafe { GetPackagePathByFullName(*starts.first()?, &mut length, path.as_mut_ptr()) };
    if failed != 0 {
        return None;
    }
    // The length counts the zero at the end.
    let folder = std::ffi::OsString::from_wide(path.get(..(length as usize).checked_sub(1)?)?);
    let program = PathBuf::from(folder).join(r"app\resources\codex.exe");
    program.is_file().then_some(program)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn in_the_app() -> Option<PathBuf> {
    None
}

/// The conversation with a program before anything is asked of a model.
struct Connection {
    program: Program,
    asked: u64,
    /// What it said besides the answers.
    aside: Vec<Value>,
}

impl Connection {
    fn open(program: &Path, dir: &Path) -> Result<Self, String> {
        let mut command = fetch::command(program);
        command.arg("app-server").current_dir(dir);
        let program = Program::start(command).map_err(|e| format!("Codex could not be started: {e}"))?;
        Ok(Self {
            program,
            asked: 0,
            aside: vec![],
        })
    }

    async fn send(&mut self, message: &Value) -> Result<(), String> {
        match self.program.send(message).await {
            Ok(()) => Ok(()),
            Err(error) => {
                let why = self.program.complaint().await.unwrap_or(error.to_string());
                Err(format!("Codex does not listen: {why}"))
            }
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.asked += 1;
        let id = self.asked;
        self.send(&json!({ "id": id, "method": method, "params": params }))
            .await?;
        loop {
            let line = match self.program.next().await {
                Some(Line::Text(line)) => line,
                Some(Line::TooLong) => return Err("Codex sent a message that is too long.".to_owned()),
                None => return Err(self.program.complaint().await.unwrap_or("Codex ended.".to_owned())),
            };
            let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
                return Err("Codex sent something that is no message.".to_owned());
            };
            if message["id"] != id || message.get("method").is_some() {
                self.aside.push(message);
            } else if let Some(error) = message.get("error") {
                return Err(text(error, "message").to_owned());
            } else {
                return Ok(message["result"].take());
            }
        }
    }

    /// Has to come first. The answer names the version.
    async fn greet(&mut self) -> Result<Value, String> {
        let client = json!({ "name": "tamra", "title": "Tamra", "version": env!("CARGO_PKG_VERSION") });
        // For `thread/backgroundTerminals/clean`.
        let capabilities = json!({ "experimentalApi": true });
        let answer = self
            .ask(
                "initialize",
                json!({ "clientInfo": client, "capabilities": capabilities }),
            )
            .await?;
        self.send(&json!({ "method": "initialized" })).await?;
        Ok(answer)
    }
}

/// One question, without a conversation. No model works.
async fn ask_once(program: &Path, method: &str, params: Value) -> Result<Value, String> {
    let mut line = Connection::open(program, &std::env::temp_dir())?;
    let answer = async {
        line.greet().await?;
        line.ask(method, params).await
    };
    let answer = tokio::time::timeout(PATIENCE, answer).await;
    line.program.stop().await;
    answer.map_err(|_| "Codex did not answer in time.".to_owned())?
}

fn is_signed_out(account: &Value) -> bool {
    account["requiresOpenaiAuth"] == true && account["account"].is_null()
}

/// Starts a conversation, or takes one up again.
async fn begin(line: &mut Connection, start: &Start) -> Result<Reader, String> {
    let hello = line.greet().await?;
    let account = line.ask("account/read", json!({})).await?;
    if is_signed_out(&account) {
        return Err("Codex is not signed in. Sign in under Settings, then ask again.".to_owned());
    }
    let config = line
        .ask("config/read", json!({ "cwd": start.dir, "includeLayers": false }))
        .await?;
    let theirs = servers_in(&config);
    let skills = skills_in(&line.ask("skills/list", json!({ "cwds": [start.dir] })).await?);
    let method = if start.resume.is_some() {
        "thread/resume"
    } else {
        "thread/start"
    };
    let thread = line
        .ask(method, thread(start, &theirs, &skills))
        .await
        .map_err(|why| match &start.resume {
            Some(id) if why.contains(id.as_str()) => {
                "Codex does not have this conversation any more. Start a new one.".to_owned()
            }
            _ => why,
        })?;
    // An organisation can forbid what Tamra asks for, and then gets something else.
    let is_safe = text(&thread, "approvalPolicy") == POLICY
        && text(&thread["sandbox"], "type") == "readOnly"
        && text(&thread, "approvalsReviewer") == "user";
    if !is_safe {
        return Err("Codex would not ask before each change, so Tamra did not go on. Its settings, or those of your organisation, demand that.".to_owned());
    }
    let mut reader = Reader::new(&thread, account_of(&account));
    reader.greeted(&version_in(&hello));
    if has_rules(Path::new(text(&hello, "codexHome"))) {
        reader.notice("Rules in your own Codex settings (its folder \"rules\") let some commands run without asking. Codex keeps to them here too, also for commands that change files.");
    }
    reader.missed(std::mem::take(&mut line.aside));
    Ok(reader)
}

/// Whether the user, or a click on "always" in Codex, let some commands run without asking. Codex
/// has no switch for a conversation without them.
fn has_rules(home: &Path) -> bool {
    let files = std::fs::read_dir(home.join("rules")).into_iter().flatten().flatten();
    let mut rules = files
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rules"));
    rules.any(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("_rule(")))
}

/// Codex tells the model that it can only read, and the model then does not even try to write.
const WRITING: &str = "
## Writing files and running commands in Codex

Codex tells you that the sandbox is read-only. That is where a command begins, and not what the user permits. To write a file such as `docs/brief.md`, call `apply_patch`: Tamra then shows the change to the user, and it is made if the user agrees. A command that has to write works the same way: run it, and the user is asked. So never answer that the project is read-only, and do not ask for permission in the chat. Only a refusal tells you that something is not allowed.
";

/// Asks before every command, also one that only reads.
const POLICY: &str = "untrusted";

fn thread(start: &Start, theirs: &[String], skills: &[String]) -> Value {
    // Those of the user stay out, also one for the same program: it can have tools that run without asking.
    let mut servers: serde_json::Map<_, _> = theirs
        .iter()
        .map(|name| (name.clone(), json!({ "enabled": false })))
        .collect();
    for server in &start.servers {
        servers.insert(format!("{OWN}{}", server.name), server_of(server));
    }
    // Without the list of them, `$name` in a message would still bring one in.
    let skills: Vec<_> = skills
        .iter()
        .map(|path| json!({ "path": path, "enabled": false }))
        .collect();
    let instructions = match start.access {
        Access::Review => start.instructions.clone(),
        _ => format!("{}\n{WRITING}", start.instructions),
    };
    let mut thread = json!({
        "cwd": start.dir,
        "approvalPolicy": POLICY,
        // Not another model, which is the usual one for some accounts.
        "approvalsReviewer": "user",
        "sandbox": "read-only",
        "developerInstructions": instructions,
        "config": {
            "mcp_servers": servers,
            "agents": { "enabled": false },
            "web_search": "disabled",
            // Instructions that a downloaded project brings.
            "project_doc_max_bytes": 0,
            "skills": { "include_instructions": false, "config": skills },
            "features": {
                "apps": false,
                "goals": false,
                "hooks": false,
                "image_generation": false,
                "multi_agent": false,
                "multi_agent_v2": false,
                "plugins": false,
                // Its commands could go on after a turn.
                "unified_exec": false,
            },
        },
    });
    if let Some(model) = &start.model {
        thread["model"] = json!(model);
    }
    if let Some(native) = &start.resume {
        thread["threadId"] = json!(native);
        thread["excludeTurns"] = json!(true);
    }
    thread
}

fn server_of(server: &Server) -> Value {
    let mut at = match &server.at {
        At::Program { path, args, env, .. } => {
            let env: serde_json::Map<_, _> = env.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
            json!({ "command": path.to_string_lossy(), "args": args, "env": env })
        }
        At::Address(url) => json!({ "url": url }),
    };
    at["default_tools_approval_mode"] = json!("prompt");
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_closed_and_with_the_servers_of_tamra_only() {
        let start = Start {
            dir: "/x".into(),
            resume: Some("id".into()),
            model: Some("big".into()),
            access: Access::Ask,
            servers: vec![
                Server {
                    name: "kicad-ai-mcp",
                    at: At::Program {
                        path: "/bin/k".into(),
                        args: vec!["--quiet".into()],
                        reading: vec![],
                        env: &[("SHOWN", "on")],
                    },
                },
                Server {
                    name: "pcbparts",
                    at: At::Address("https://pcbparts.dev/mcp".into()),
                },
            ],
            instructions: "Be brief.".to_owned(),
        };
        let thread = thread(&start, &["kicad-ai-mcp".into(), "a.b".into()], &["/x/SKILL.md".into()]);
        assert_eq!(thread["sandbox"], "read-only");
        assert_eq!(thread["approvalPolicy"], "untrusted");
        assert_eq!(thread["approvalsReviewer"], "user");
        assert!(text(&thread, "developerInstructions").starts_with("Be brief.\n"));
        assert_eq!((&thread["threadId"], &thread["model"]), (&json!("id"), &json!("big")));
        assert_eq!(
            thread["config"]["skills"],
            json!({ "include_instructions": false, "config": [{ "path": "/x/SKILL.md", "enabled": false }] })
        );
        let servers = &thread["config"]["mcp_servers"];
        for theirs in ["kicad-ai-mcp", "a.b"] {
            assert_eq!(servers[theirs], json!({ "enabled": false }));
        }
        assert_eq!(
            servers["tamra-kicad-ai-mcp"],
            json!({ "command": "/bin/k", "args": ["--quiet"], "env": { "SHOWN": "on" }, "default_tools_approval_mode": "prompt" })
        );
        assert_eq!(servers["tamra-pcbparts"]["url"], "https://pcbparts.dev/mcp");
    }

    #[test]
    fn knows_when_nobody_is_signed_in() {
        assert!(is_signed_out(&json!({ "account": null, "requiresOpenaiAuth": true })));
        assert!(!is_signed_out(&json!({ "account": null, "requiresOpenaiAuth": false })));
        assert!(!is_signed_out(
            &json!({ "account": { "type": "apiKey" }, "requiresOpenaiAuth": true })
        ));
    }
}
