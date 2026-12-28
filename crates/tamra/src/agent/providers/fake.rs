// SPDX-License-Identifier: GPL-3.0-or-later
//! A provider for tests, and the pattern for new ones. Its program is Tamra itself, and does what
//! the words in a prompt say, so that everything but the model is tried out.
//!
//! Its messages are JSON, one in a line. Tamra sends `prompt`, `answer` and `interrupt`; the
//! program sends events as Tamra keeps them.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc as threads;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::super::process::{Line, Program};
use super::super::{
    policy, Answer, BoxFuture, Command, Detected, Event, Finish, Info, Kind, Provider, Readiness, Session, Start, Tool,
    WAITING,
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
pub fn program(resume: Option<String>, model: Option<String>, sleep: bool) {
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
        model,
        account: None,
    });
    let mut turn = 0;
    while let Ok(order) = orders.recv() {
        let Some(prompt) = order["prompt"].as_str() else {
            continue;
        };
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
                "design" => ask(&orders, Kind::Write, "Write", "a.kicad_sch"),
                "list" => ask(&orders, Kind::Mcp(policy::KICAD.into()), "sch_list_symbols", ""),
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
        say(&Event::TurnFinished { result, reason: None });
    }
}

fn say(event: &Event) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", serde_json::to_string(event).unwrap());
    let _ = out.flush();
}

/// Uses a tool as agents do. Tells whether it was interrupted instead.
fn ask(orders: &threads::Receiver<Value>, kind: Kind, name: &str, file: &str) -> bool {
    let call = format!("c-{name}");
    let tool = Tool {
        kind,
        name: name.to_owned(),
        files: [file].iter().filter(|f| !f.is_empty()).map(Into::into).collect(),
        input: json!({ "content": "written" }),
    };
    say(&Event::ToolStarted {
        call: call.clone(),
        tool: tool.clone(),
    });
    let request = format!("r-{name}");
    say(&Event::ApprovalWanted {
        request: request.clone(),
        tool,
    });
    while let Ok(order) = orders.recv() {
        if order["interrupt"] == true {
            say(&Event::ApprovalWithdrawn { request });
            return true;
        }
        if order["answer"] == request.as_str() {
            let ok = order["allow"] == true;
            if ok && !file.is_empty() {
                std::fs::write(Path::new(file), "written").unwrap();
            }
            let output = order["why"].as_str().unwrap_or("done").to_owned();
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
