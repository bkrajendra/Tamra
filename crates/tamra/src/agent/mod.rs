// SPDX-License-Identifier: GPL-3.0-or-later
//! Coding agents that run on the user's machine, such as Claude Code. docs/ai-workspace-spec.md is
//! the design.
//!
//! A [`Provider`] starts one program and translates its messages. The [`Manager`] decides what the
//! program may do, keeps the conversations and tells the pages.

mod api;
pub mod compared;
mod design;
mod findings;
mod manager;
pub mod past;
mod policy;
mod process;
mod providers;
mod store;
mod terminal;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::skills::offer::Attached;
pub use api::routes;
pub use design::{is_inside, KICAD};
use findings::Findings;
pub use manager::{not_saved, refuse, ConversationView, Manager, Refusal, Status, Use};
pub use past::Past;
pub use policy::PARTS;
#[cfg(debug_assertions)]
pub use providers::fake::program as fake_program;
pub use store::now;
pub use store::Store;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How many messages may wait between a program and the manager.
const WAITING: usize = 256;

pub trait Provider: Send + Sync {
    fn info(&self) -> &'static Info;
    /// Looks for the program and asks it who is signed in.
    fn detect(&self) -> BoxFuture<'_, Detected>;
    /// The program and the arguments with which it signs the user in, if it is installed.
    fn sign_in(&self) -> Option<(PathBuf, &'static [&'static str])>;
    /// The models that the user's account can choose from, the usual one first.
    fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>>;
    /// Starts the program. Dropping the future stops it again.
    fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>>;
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: &'static str,
    pub name: &'static str,
    /// Where its makers tell how to install it.
    pub home: &'static str,
    /// The command that signs in, for people who type it themselves.
    pub sign_in: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Model {
    /// As the provider takes it.
    pub id: String,
    pub name: String,
    pub about: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub state: Readiness,
    pub version: Option<String>,
    /// The kind of account, and never whose it is.
    pub account: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Readiness {
    Missing,
    SignedOut,
    Ready,
    /// The program did not tell. The user may still try.
    Unknown,
}

pub struct Start {
    /// The project's folder, where the program works.
    pub dir: PathBuf,
    /// The provider's own id of a conversation to go on with.
    pub resume: Option<String>,
    pub model: Option<String>,
    pub access: Access,
    /// The only MCP servers that it may use, where the program lets Tamra choose.
    pub servers: Vec<Server>,
    /// What every agent is told about its work, whoever made it.
    pub instructions: String,
}

/// The same for all conversations: a program may keep what it was told first.
pub const GUIDE: &str = include_str!("guide.md");
/// Instead of it, for one that reviews a copy of the design.
pub const REVIEWER: &str = include_str!("reviewer.md");

#[derive(Debug, Clone)]
pub struct Server {
    pub name: &'static str,
    pub at: At,
}

#[derive(Debug, Clone)]
pub enum At {
    Program {
        path: PathBuf,
        args: &'static [&'static str],
        /// The same where it may only read.
        reading: &'static [&'static str],
        /// What it gets besides the user's own environment.
        env: &'static [(&'static str, &'static str)],
    },
    Address(String),
}

/// What the agent may do.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    /// Read, and change nothing.
    Look,
    /// Ask the user before each change.
    #[default]
    Ask,
    /// Change the design once Tamra has kept it as it was, and ask before everything else.
    Edit,
    /// Read a copy of the design, and ask before each look at the web. Only a review has it.
    Review,
}

impl Access {
    /// Whether it can lead to a change, even if the user is asked first.
    pub fn changes(self) -> bool {
        matches!(self, Self::Ask | Self::Edit)
    }
}

/// A running program. It ends when `commands` is dropped, and `events` closes once it is gone.
pub struct Session {
    pub commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

#[derive(Debug)]
pub enum Command {
    Prompt(String),
    Answer {
        request: String,
        answer: Answer,
    },
    /// Goes on with another model.
    Model(String),
    Interrupt,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Allow,
    /// The reason goes to the agent.
    Deny(String),
}

/// What happens in a conversation, as it is kept and as pages get it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// The program runs.
    Started {
        /// The provider's own id of the conversation.
        native: String,
        model: Option<String>,
        account: Option<String>,
    },
    /// What the user asked. The manager adds it.
    Prompt {
        id: String,
        text: String,
    },
    /// What Tamra put before the prompt about skills. The manager adds it.
    Skills(Attached),
    /// A piece of an answer.
    Text {
        message: String,
        text: String,
    },
    ToolStarted {
        call: String,
        tool: Tool,
    },
    ToolFinished {
        call: String,
        ok: bool,
        output: String,
    },
    ApprovalWanted {
        request: String,
        tool: Tool,
        /// What the tool would carry out. The manager adds it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<Plan>,
        /// Why the project cannot go back to before this turn. The manager adds it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        no_way_back: Option<String>,
    },
    /// The program does not wait for the answer any more.
    ApprovalWithdrawn {
        request: String,
    },
    /// The manager adds it.
    ApprovalSettled {
        request: String,
        allowed: bool,
        by: By,
    },
    /// The program made the conversation shorter by itself, so the assistant may have lost what it read.
    Compacted,
    /// What a turn took. It comes before the turn's end, if the provider tells.
    Usage(Usage),
    /// How much of the user's plan is used. Only the limits that the provider told now.
    Limits(Vec<Limit>),
    /// The turn changed files of the design. It comes before the turn's end. The manager adds it.
    Changed {
        /// Its entry in the project's history.
        entry: u64,
        files: Vec<String>,
        /// What going back would not bring back.
        gaps: Vec<String>,
    },
    /// What a review found. It comes before the turn's end. The manager adds it.
    Findings(Findings),
    /// The user says why a finding is no problem, or takes that back. The manager adds it.
    Judged {
        /// Its place in the list.
        finding: usize,
        reason: Option<String>,
    },
    /// The user went back to before turns of this conversation, or took that back. The manager adds
    /// it.
    WentBack {
        turns: usize,
        /// The turns came back.
        again: bool,
    },
    TurnFinished {
        result: Finish,
        reason: Option<String>,
    },
    Notice {
        text: String,
    },
    /// The program is gone. The manager adds it.
    Ended {
        reason: Option<String>,
    },
}

/// A limit of the user's plan, which counts over some time and then starts again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    /// E.g. `5-hour limit`.
    pub name: String,
    /// In whole percent, if the provider tells.
    pub used: Option<u8>,
    /// When it starts again, in seconds since 1970.
    pub resets_at: Option<u64>,
    /// Nothing more is answered until then.
    pub reached: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// How often a model was asked.
    pub calls: u64,
    /// How long the models took, in milliseconds.
    pub ms: Option<u64>,
    /// The tokens that the last call had to read: the size of the conversation.
    pub context: Option<u64>,
    pub models: Vec<Spent>,
}

/// The tokens of one model in one turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spent {
    pub model: String,
    /// Read for the full price, without the two below.
    pub input: u64,
    pub cache_read: u64,
    pub cache_written: u64,
    pub output: u64,
    /// By the provider's price list. A plan is not billed by it.
    pub cost_usd: Option<f64>,
    /// The most tokens that it can read at once.
    pub window: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Finish {
    Done,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    User,
    Timeout,
}

/// A tool call, in the same form for every provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub kind: Kind,
    pub name: String,
    /// The files that a tool of the kind `read` or `write` works on, as the agent named them.
    #[serde(default)]
    pub files: Vec<PathBuf>,
    #[serde(default)]
    pub input: serde_json::Value,
}

/// A change to the design that was described and not made yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The tool that made it.
    pub tool: String,
    /// As that tool describes it.
    pub result: serde_json::Value,
    /// Long lists or texts in `result` were shortened.
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Read,
    Write,
    Shell,
    /// A tool of an MCP server, by the name that Tamra gave the server.
    Mcp(String),
    Other,
}
