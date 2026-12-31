// SPDX-License-Identifier: GPL-3.0-or-later
//! What the providers have in common: a program that takes and gives one JSON message a line.

use serde_json::Value;
use tokio::sync::mpsc;

use super::super::process::{Line, Program};
use super::super::{Command, Event};

#[derive(Debug, PartialEq)]
pub enum Out {
    Event(Event),
    /// For the program.
    Reply(Value),
}

/// Knows the messages of one program, and remembers what it takes to understand the next one.
pub trait Translator: Send {
    /// The messages for an order. None if there is nothing to say any more.
    fn order(&mut self, order: Command) -> Vec<Value>;
    fn read(&mut self, message: Value) -> Vec<Out>;
}

/// Passes messages on in both directions until one side is gone, then stops the program.
pub async fn talk(
    name: &str,
    mut program: Program,
    mut translator: impl Translator,
    mut orders: mpsc::Receiver<Command>,
    to: mpsc::Sender<Event>,
) {
    let reason = 'talk: loop {
        tokio::select! {
            order = orders.recv() => {
                let Some(order) = order else { break None };
                for message in translator.order(order) {
                    if let Err(error) = program.send(&message).await {
                        break 'talk Some(format!("{name} does not listen: {error}"));
                    }
                }
            }
            line = program.next() => {
                let message = match line {
                    None => break Some(program.complaint().await.unwrap_or(format!("{name} ended."))),
                    Some(Line::TooLong) => break Some(format!("{name} sent a message that is too long.")),
                    Some(Line::Text(line)) if line.trim().is_empty() => continue,
                    Some(Line::Text(line)) => match serde_json::from_str::<Value>(&line) {
                        Err(_) => break Some(format!("{name} sent something that is no message.")),
                        Ok(message) => message,
                    },
                };
                for out in translator.read(message) {
                    match out {
                        Out::Event(event) => if to.send(event).await.is_err() { break 'talk None },
                        Out::Reply(reply) => if let Err(error) = program.send(&reply).await {
                            break 'talk Some(format!("{name} does not listen: {error}"));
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

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A share as whole percent.
pub fn percent(share: f64) -> u8 {
    share.clamp(0.0, 100.0).round() as u8
}

pub fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or_default()
}

/// Whether an adapter was made for a version.
pub fn is_within(version: &str, tested: std::ops::Range<[u32; 3]>) -> bool {
    let mut parts = version.split('.').map(|n| n.parse().unwrap_or(0));
    let version = [(); 3].map(|()| parts.next().unwrap_or(0));
    tested.contains(&version)
}
