// SPDX-License-Identifier: GPL-3.0-or-later
//! A provider for tests, and the pattern for new ones. Its program is Tamra itself, and does what
//! the words in a prompt say, so that everything but the model is tried out.
//!
//! Its messages are JSON, one in a line. Tamra sends `prompt`, `answer`, `model` and `interrupt`;
//! the program sends events as Tamra keeps them.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc as threads;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::super::process::{Line, Program};
use super::super::{
    Answer, BoxFuture, Command, Detected, Event, Finish, Info, Kind, Limit, Model, Provider, Readiness, Session, Spent,
    Start, Tool, Usage, KICAD, WAITING,
};

pub struct Fake;

impl Provider for Fake {
    fn info(&self) -> &'static Info {
        &Info {
            id: "fake",
            name: "Fake",
            home: "https://github.com/bkrajendra/Tamra",
            sign_in: "",
        }
    }

    fn detect(&self) -> BoxFuture<'_, Detected> {
        Box::pin(async {
            Detected {
                state: Readiness::Ready,
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                account: None,
            }
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>> {
        let model = |id: &str, name: &str| Model {
            id: id.to_owned(),
            name: name.to_owned(),
            about: format!("{name} of the fake"),
        };
        Box::pin(async move { Ok(vec![model("default", "Default"), model("small", "Small")]) })
    }

    fn sign_in(&self) -> Option<(PathBuf, &'static [&'static str])> {
        None
    }

    fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>> {
        Box::pin(async move {
            let own = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut command = crate::fetch::command(own);
            command.arg("fake-agent").current_dir(&start.dir);
            if let Some(native) = &start.resume {
                command.args(["--resume", native]);
            }
            if let Some(model) = &start.model {
                command.args(["--model", model]);
            }
            let program = Program::start(command).map_err(|e| format!("The program could not be started: {e}"))?;
            let (commands, orders) = mpsc::channel(WAITING);
            let (to, events) = mpsc::channel(WAITING);
            tokio::spawn(translate(program, orders, to));
            Ok(Session { commands, events })
        })
    }
}

/// Passes messages on in both directions until one side is gone, then stops the program.
async fn translate(mut program: Program, mut orders: mpsc::Receiver<Command>, to: mpsc::Sender<Event>) {
    let reason = loop {
        tokio::select! {
            order = orders.recv() => {
                let message = match order {
                    None => break None,
                    Some(Command::Prompt(text)) => json!({ "prompt": text }),
                    Some(Command::Model(model)) => json!({ "model": model }),
                    Some(Command::Interrupt) => json!({ "interrupt": true }),
                    Some(Command::Answer { request, answer }) => match answer {
                        Answer::Allow => json!({ "answer": request, "allow": true }),
                        Answer::Deny(why) => json!({ "answer": request, "allow": false, "why": why }),
                    },
                };
                if let Err(error) = program.send(&message).await {
                    break Some(format!("The program does not listen: {error}"));
                }
            }
            line = program.next() => {
                let event = match line {
                    None => break Some(program.complaint().await.unwrap_or("The program ended.".to_owned())),
                    Some(Line::TooLong) => break Some("The program sent a message that is too long.".to_owned()),
                    Some(Line::Text(line)) => match serde_json::from_str::<Value>(&line) {
                        Err(_) => break Some("The program sent something that is no message.".to_owned()),
                        Ok(message) => serde_json::from_value(message.clone()).map_err(|_| message),
                    },
                };
                match event {
                    Ok(event) => if to.send(event).await.is_err() { break None },
                    Err(message) => tracing::info!(kind = %message["type"], "a message of the agent was skipped"),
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

/// The program. It ends with its input.
pub fn program(resume: Option<String>, mut model: Option<String>, sleep: bool) {
    if sleep {
        std::thread::sleep(Duration::from_secs(120));
        return;
    }
    let (to, orders) = threads::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = to.send(serde_json::from_str::<Value>(&line).unwrap());
        }
    });
    let resumed = resume.is_some();
    say(&Event::Started {
        native: resume.unwrap_or("native-1".to_owned()),
        model: model.clone(),
        account: None,
    });
    let mut turn = 0;
    // The file of the first skill that it was told of last.
    let mut skill = String::new();
    while let Ok(order) = orders.recv() {
        if let Some(chosen) = order["model"].as_str() {
            model = Some(chosen.to_owned());
            continue;
        }
        let Some(prompt) = order["prompt"].as_str() else {
            continue;
        };
        let (skills, prompt) = match prompt.split_once("\n\n") {
            Some((skills, prompt)) if skills.starts_with("[Tamra]") => (skills, prompt),
            _ => ("", prompt),
        };
        if let Some((_, file)) = skills.lines().nth(1).and_then(|line| line.split_once(": ")) {
            skill = file.to_owned();
        }
        turn += 1;
        let message = format!("m{turn}");
        let text = |text: &str| {
            say(&Event::Text {
                message: message.clone(),
                text: text.to_owned(),
            })
        };
        let mut result = Finish::Done;
        text(if resumed { "Again: " } else { "First: " });
        for word in prompt.split_whitespace() {
            let interrupted = match word {
                "write" => ask(&orders, Kind::Write, "Write", "agent.txt"),
                "note" => ask(&orders, Kind::Write, "Write", "docs/decisions.md"),
                "design" => ask(&orders, Kind::Write, "Write", "a.kicad_sch"),
                "skill" => read(&orders, &skill),
                // Beside the copies of the skills.
                "beside" => {
                    let store = Path::new(&skill).ancestors().nth(2).unwrap_or(Path::new(""));
                    read(&orders, &store.join("other/SKILL.md").to_string_lossy())
                }
                "list" => use_kicad(&orders, "sch_list_symbols", json!({}), json!({})),
                // Its KiCad holds the design in memory, as the real one of kicad-ai-mcp does.
                "open" => {
                    let file = std::env::current_dir().unwrap().join("mixer.kicad_sch");
                    let status = json!({ "session_id": "s", "document": file, "provider": "headless" });
                    use_kicad(&orders, "session_open", json!({ "schematic_path": file }), status)
                }
                "plan" => {
                    let change = json!({ "reference": "R1", "field": "Value", "from": "10k", "to": "4k7" });
                    let plan = json!({ "plan_id": "plan-1", "can_apply": true, "property_changes": [change] });
                    use_kicad(&orders, "sch_set_fields_plan", json!({ "session": "s" }), plan)
                }
                "apply" => {
                    let input = json!({ "session": "s", "plan_id": "plan-1", "confirm": true });
                    use_kicad(&orders, "sch_apply_plan", input, json!({}))
                }
                "checkpoint" => use_kicad(&orders, "checkpoint_create", json!({ "session": "s" }), json!({})),
                "save" => use_kicad(&orders, "sch_save", json!({ "session": "s" }), json!({})),
                // The plan's limit, at a word such as `limit=85`.
                word if word.starts_with("limit=") => {
                    let used = word[6..].parse().unwrap();
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
                    say(&Event::Limits(vec![Limit {
                        name: "5-hour limit".to_owned(),
                        used: Some(used),
                        resets_at: Some(now + 3600),
                        reached: used == 100,
                    }]));
                    if used == 100 {
                        result = Finish::Failed;
                    }
                    false
                }
                // What a reviewer may, and what it may not.
                "Review" => {
                    let file = std::env::current_dir().unwrap().join("mixer.kicad_sch");
                    let input = json!({ "schematic_path": file });
                    let page = Tool {
                        kind: Kind::Other,
                        name: "WebFetch".to_owned(),
                        files: vec![],
                        input: json!({ "url": "https://example.com/" }),
                    };
                    use_kicad(&orders, "session_open", input, json!({}))
                        || use_kicad(&orders, "sch_apply_plan", json!({}), json!({}))
                        || ask(&orders, Kind::Write, "Write", "agent.txt")
                        || use_tool(&orders, page, || "a page".to_owned())
                        || {
                            let of = |title: &str, part: &str| json!({ "severity": "must", "title": title, "places": [{ "part": part }] });
                            let mut real = of("Real", "R1");
                            real["evidence"] = "The datasheet, page 3".into();
                            let found = json!({ "findings": [real, of("Made up", "U99"), { "severity": "could", "title": "Guess", "places": [{ "net": "GND" }] }], "notChecked": ["The rest"] });
                            text(&format!("\n```findings\n{found}\n```\n"));
                            false
                        }
                }
                "model" => {
                    text(model.as_deref().unwrap_or("default"));
                    false
                }
                "slow" => loop {
                    text(".");
                    match orders.recv_timeout(Duration::from_millis(50)) {
                        Ok(order) if order["interrupt"] == true => break true,
                        Err(threads::RecvTimeoutError::Disconnected) => return,
                        _ => {}
                    }
                },
                // Hears nothing, and leaves a program behind that is not in its group.
                "deaf" => {
                    let id = leave_one();
                    text(&format!("started {id}"));
                    std::thread::sleep(Duration::from_secs(120));
                    false
                }
                "crash" => {
                    eprintln!("It fell over.");
                    std::process::exit(3);
                }
                "broken" => {
                    println!("{{ no message");
                    false
                }
                "newer" => {
                    println!("{}", json!({ "type": "from-the-future", "data": {} }));
                    false
                }
                "long" => {
                    println!("{}", "x".repeat(17 * 1024 * 1024));
                    false
                }
                other => {
                    text(other);
                    false
                }
            };
            if interrupted {
                result = Finish::Interrupted;
                break;
            }
        }
        say(&Event::Usage(Usage {
            calls: 2,
            ms: Some(1500),
            context: Some(1200),
            models: vec![Spent {
                model: model.clone().unwrap_or("default".to_owned()),
                input: 200,
                cache_read: 900,
                cache_written: 100,
                output: 50,
                cost_usd: Some(0.01),
                window: Some(200_000),
            }],
        }));
        say(&Event::TurnFinished { result, reason: None });
    }
}

fn say(event: &Event) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", serde_json::to_string(event).unwrap());
    let _ = out.flush();
}

/// Writes a file, if it may.
fn ask(orders: &threads::Receiver<Value>, kind: Kind, name: &str, file: &str) -> bool {
    let tool = Tool {
        kind,
        name: name.to_owned(),
        files: vec![file.into()],
        input: json!({ "content": "written" }),
    };
    use_tool(orders, tool, || {
        let file = Path::new(file);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(file, "written").unwrap();
        "done".to_owned()
    })
}

fn read(orders: &threads::Receiver<Value>, file: &str) -> bool {
    let tool = Tool {
        kind: Kind::Read,
        name: "Read".to_owned(),
        files: vec![file.into()],
        input: json!({ "file_path": file }),
    };
    use_tool(orders, tool, || {
        std::fs::read_to_string(file).unwrap_or_else(|e| e.to_string())
    })
}

/// Pretends to use `kicad-ai-mcp`.
fn use_kicad(orders: &threads::Receiver<Value>, name: &str, input: Value, result: Value) -> bool {
    let tool = Tool {
        kind: Kind::Mcp(KICAD.into()),
        name: name.to_owned(),
        files: vec![],
        input,
    };
    use_tool(orders, tool, || json!({ "ok": true, "result": result }).to_string())
}

/// Uses a tool as agents do. Tells whether it was interrupted instead.
fn use_tool(orders: &threads::Receiver<Value>, tool: Tool, work: impl FnOnce() -> String) -> bool {
    let name = tool.name.clone();
    let call = format!("c-{name}");
    say(&Event::ToolStarted {
        call: call.clone(),
        tool: tool.clone(),
    });
    let request = format!("r-{name}");
    say(&Event::ApprovalWanted {
        request: request.clone(),
        tool,
        plan: None,
        no_way_back: None,
    });
    while let Ok(order) = orders.recv() {
        if order["interrupt"] == true {
            say(&Event::ApprovalWithdrawn { request });
            return true;
        }
        if order["answer"] == request.as_str() {
            let ok = order["allow"] == true;
            let output = match order["why"].as_str() {
                Some(why) => why.to_owned(),
                None => work(),
            };
            say(&Event::ToolFinished { call, ok, output });
            return false;
        }
    }
    std::process::exit(0)
}

fn leave_one() -> u32 {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args(["fake-agent", "--sleep"]);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().unwrap().id()
}
