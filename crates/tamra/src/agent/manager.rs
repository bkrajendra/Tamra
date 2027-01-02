// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the conversation that is being worked on: one at a time, because one project is open.
//!
//! Each running program has a task, [`Work`], that alone talks to it. Requests of pages reach the
//! task as [`Order`]s, and what happens reaches the pages through the conversation's log.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as Shared};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tamra_core::back::Went;
use tamra_core::Snapshot;
use tokio::sync::{mpsc, oneshot, watch, Mutex};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::design::Design;
use super::findings;
use super::past::{changed_files, Past, DESIGN};
use super::policy::{decide, is_harmless, Verdict};
use super::store::{now, Conversation, Hold, Log, Store};
use super::{
    providers, terminal, Access, Answer, At, By, Command, Detected, Event, Finish, Info, Kind, Model, Provider, Server,
    Session, Start, Tool, GUIDE, REVIEWER,
};
use crate::datasheets;
use crate::folders::{home, shown};
use crate::server::new_token;
use crate::skills::offer::{Offer, Told};

/// How long an approval waits for the user.
const APPROVAL_LIMIT: Duration = Duration::from_secs(30 * 60);
const START_LIMIT: Duration = Duration::from_secs(60);
const DETECT_LIMIT: Duration = Duration::from_secs(20);
/// How long a program may take to stop its turn. After that it is ended.
const INTERRUPT_LIMIT: Duration = Duration::from_secs(10);
/// How long a program may take to end. It is stopped by force well before that.
const END_LIMIT: Duration = Duration::from_secs(20);
/// The most that is kept and shown of one text in a tool's input or output.
const LONGEST_TEXT: usize = 32 * 1024;
const TITLE: usize = 60;
/// The most of a review's answer in which findings are looked for, in bytes.
const LONGEST_REVIEW: usize = 4 * 1024 * 1024;
/// The most of an error that is kept for a report, in characters.
const LONGEST_PROBLEM: usize = 500;

/// Counts one more use of Tamra until it is dropped. Without any, Tamra ends by itself.
pub struct Use(watch::Sender<usize>);

impl Use {
    pub fn new(uses: &watch::Sender<usize>) -> Self {
        uses.send_modify(|n| *n += 1);
        Self(uses.clone())
    }
}

impl Drop for Use {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}

/// Why a request was not done.
#[derive(Debug, PartialEq, Serialize)]
pub struct Refusal {
    pub code: &'static str,
    pub error: String,
}

pub fn refuse<T>(code: &'static str, error: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        code,
        error: error.into(),
    })
}

/// The conversation whose program runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub conversation: String,
    pub state: State,
    /// The files with changes that are lost when the program ends.
    pub unsaved: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Starting,
    Ready,
    Working,
    /// For the user, to allow something.
    Waiting,
    Ended,
}

#[derive(Serialize)]
pub struct ProviderView {
    #[serde(flatten)]
    info: &'static Info,
    #[serde(flatten)]
    detected: Detected,
    /// Where the program is, without the name of the user's folder.
    program: Option<String>,
    /// The last error since Tamra started, unless a turn went well after it.
    problem: Option<String>,
}

/// The last error of each provider, by its id.
type Problems = Arc<Shared<HashMap<String, String>>>;

/// For a report that the user may pass on: the user's folder often holds their name.
fn without_home(text: &str) -> String {
    match home() {
        Some(home) if home.parent().is_some() => text.replace(&shown(&home), "~"),
        _ => text.to_owned(),
    }
}

#[derive(Serialize)]
pub struct ConversationView {
    #[serde(flatten)]
    pub conversation: Conversation,
    state: State,
}

pub struct Manager {
    providers: Vec<Arc<dyn Provider>>,
    store: Arc<Store>,
    uses: watch::Sender<usize>,
    status: watch::Sender<Option<Status>>,
    problems: Problems,
    /// Held while a program is started or ended, so that there is never a second one.
    live: Mutex<Option<Live>>,
    /// The same for a review, which works beside the conversation at rest. Locked after `live`.
    review: Mutex<Option<Live>>,
    review_status: watch::Sender<Option<Status>>,
}

struct Live {
    id: String,
    /// With which the program was started.
    access: Access,
    orders: mpsc::Sender<Order>,
    work: JoinHandle<()>,
}

type Reply = oneshot::Sender<Result<(), Refusal>>;

enum Order {
    Prompt(Prompt, Reply),
    Answer(String, Answer, Reply),
    Change(Change, Reply),
    Interrupt(Reply),
    End,
}

/// What the user can choose anew. What is not there stays.
#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    access: Option<Access>,
    pub model: Option<String>,
}

impl Change {
    fn apply(self, conversation: &mut Conversation) {
        conversation.access = self.access.unwrap_or(conversation.access);
        conversation.model = self.model.or(conversation.model.take());
    }
}

#[derive(Clone)]
pub struct Prompt {
    /// Made by the page, so that a request that is sent again does nothing.
    pub id: String,
    pub text: String,
    pub skills: Arc<Offer>,
    /// Go on without the skills that were asked for and cannot be had.
    pub anyway: bool,
}

impl Manager {
    pub fn new(store: Store, uses: watch::Sender<usize>) -> Self {
        Self::with(providers::all(), store, uses)
    }

    fn with(providers: Vec<Arc<dyn Provider>>, store: Store, uses: watch::Sender<usize>) -> Self {
        Self {
            providers,
            store: Arc::new(store),
            uses,
            status: watch::Sender::new(None),
            problems: Problems::default(),
            live: Mutex::new(None),
            review: Mutex::new(None),
            review_status: watch::Sender::new(None),
        }
    }

    pub fn status(&self) -> Option<Status> {
        self.status.borrow().clone()
    }

    /// The review that runs.
    pub fn review_status(&self) -> Option<Status> {
        self.review_status.borrow().clone()
    }

    pub fn review_changes(&self) -> watch::Receiver<Option<Status>> {
        self.review_status.subscribe()
    }

    pub fn changes(&self) -> watch::Receiver<Option<Status>> {
        self.status.subscribe()
    }

    /// Whether a turn or a review runs, which ending the program would cut short.
    pub fn is_busy(&self) -> bool {
        self.check_idle().is_err()
    }

    fn check_idle(&self) -> Result<(), Refusal> {
        if self.review_status().is_some() {
            return refuse("turn-running", "A review is running. Stop it first, or wait.");
        }
        match self.status() {
            Some(status) if status.state != State::Ready => {
                refuse("turn-running", "The agent is still working. Stop it first, or wait.")
            }
            _ => Ok(()),
        }
    }

    /// The files with changes that are lost when the program ends.
    pub fn unsaved(&self) -> Vec<String> {
        self.status().map(|s| s.unsaved).unwrap_or_default()
    }

    /// Refuses to lose changes for the sake of another conversation, or of none.
    fn check_unsaved(&self, discard: bool) -> Result<(), Refusal> {
        match self.unsaved() {
            files if discard || files.is_empty() => Ok(()),
            files => refuse("unsaved-work", not_saved(&files)),
        }
    }

    pub async fn providers(&self) -> Vec<ProviderView> {
        let looks = self.providers.iter().map(|provider| {
            let provider = provider.clone();
            let problem = self.problems.lock().unwrap().get(provider.info().id).cloned();
            tokio::spawn(async move {
                let found = tokio::time::timeout(DETECT_LIMIT, provider.detect()).await;
                ProviderView {
                    info: provider.info(),
                    detected: found.unwrap_or(Detected {
                        state: super::Readiness::Unknown,
                        version: None,
                        account: None,
                    }),
                    program: provider.sign_in().map(|(path, _)| without_home(&shown(&path))),
                    problem,
                }
            })
        });
        let looks: Vec<_> = looks.collect();
        let mut views = vec![];
        for look in looks {
            views.extend(look.await.ok());
        }
        views
    }

    /// The models that can be chosen for a provider. Starts its program for a moment.
    pub async fn models(&self, provider: &str) -> Result<Vec<Model>, Refusal> {
        let provider = self.provider(provider)?;
        match tokio::time::timeout(DETECT_LIMIT, provider.models()).await {
            Ok(models) => models.or_else(|e| refuse("start-failed", e)),
            Err(_) => refuse("start-failed", format!("{} did not answer.", provider.info().name)),
        }
    }

    /// Opens a window in which the provider's own program signs the user in.
    pub fn sign_in(&self, provider: &str) -> Result<(), Refusal> {
        let provider = self.provider(provider)?;
        let info = provider.info();
        let Some((program, arguments)) = provider.sign_in() else {
            return refuse(
                "not-installed",
                format!("{} was not found on this computer.", info.name),
            );
        };
        let folder = self.store.folder().map_err(|e| e.to_string());
        let opened = folder.and_then(|dir| terminal::open(&program, arguments, dir));
        opened.or_else(|e| {
            let by_hand = format!("{e} Run this in a terminal: {}", info.sign_in);
            refuse("start-failed", by_hand)
        })
    }

    /// What a conversation knows of skills.
    pub fn told(&self, project: &Path, id: &str) -> Option<Told> {
        self.conversation(project, id).ok().map(|c| c.skills)
    }

    /// The digests of all skills that a conversation may come back to. Blocks.
    pub fn skills_told(&self) -> BTreeSet<String> {
        let all = self.store.all();
        all.flat_map(|c| c.skills.digests().collect::<Vec<_>>()).collect()
    }

    fn view(&self, mut conversation: Conversation) -> ConversationView {
        // No page needs it.
        conversation.skills = Default::default();
        let mut running = [self.status(), self.review_status()].into_iter().flatten();
        let running = running.find(|s| s.conversation == conversation.id);
        ConversationView {
            state: running.map_or(State::Ended, |s| s.state),
            conversation,
        }
    }

    /// The conversations of a project, without its reviews.
    pub fn list(&self, project: &Path) -> Vec<ConversationView> {
        self.those(project, |c| c.access != Access::Review)
    }

    pub fn reviews(&self, project: &Path) -> Vec<ConversationView> {
        self.those(project, |c| c.access == Access::Review)
    }

    fn those(&self, project: &Path, wanted: impl Fn(&Conversation) -> bool) -> Vec<ConversationView> {
        let list = self.store.list(project).into_iter().filter(wanted);
        list.map(|c| self.view(c)).collect()
    }

    /// Makes a conversation. Its program starts with the first prompt.
    pub fn create(
        &self,
        project: &Path,
        provider: &str,
        access: Access,
        model: Option<String>,
    ) -> Result<ConversationView, Refusal> {
        if access == Access::Review {
            return refuse("start-failed", ONLY_REVIEWS);
        }
        let conversation = self.new_conversation(project, provider, access, model)?;
        self.put(&conversation)?;
        Ok(self.view(conversation))
    }

    fn put(&self, conversation: &Conversation) -> Result<(), Refusal> {
        let kept = self.store.put(conversation);
        kept.or_else(|e| refuse("start-failed", format!("The conversation could not be kept: {e}")))
    }

    fn new_conversation(
        &self,
        project: &Path,
        provider: &str,
        access: Access,
        model: Option<String>,
    ) -> Result<Conversation, Refusal> {
        self.provider(provider)?;
        let id = new_token().map_err(|e| Refusal {
            code: "start-failed",
            error: e.to_string(),
        })?;
        let time = now();
        Ok(Conversation {
            id: id[..32].to_owned(),
            provider: provider.to_owned(),
            native: None,
            dir: project.to_owned(),
            title: String::new(),
            access,
            model,
            created: time,
            used: time,
            skills: Default::default(),
            reviewed: None,
        })
    }

    fn provider(&self, id: &str) -> Result<Arc<dyn Provider>, Refusal> {
        let found = self.providers.iter().find(|p| p.info().id == id).cloned();
        found.map_or_else(
            || refuse("not-installed", format!("This Tamra cannot work with {id}.")),
            Ok,
        )
    }

    fn conversation(&self, project: &Path, id: &str) -> Result<Conversation, Refusal> {
        match self.store.get(id) {
            None => refuse("not-found", "There is no such conversation."),
            Some(c) if c.dir != project => refuse("other-project", "This conversation belongs to another project."),
            Some(conversation) => Ok(conversation),
        }
    }

    /// Everything that happened in a conversation, and what happens next.
    pub fn log(&self, project: &Path, id: &str) -> Result<Arc<Log>, Refusal> {
        self.conversation(project, id)?;
        Ok(self.store.log(id))
    }

    /// Starts a turn, and the program if it does not run. The program of another conversation ends,
    /// which can lose changes: only with `discard`.
    pub async fn prompt(
        &self,
        project: &Path,
        id: &str,
        prompt: Prompt,
        servers: Vec<Server>,
        past: Arc<Past>,
        discard: bool,
    ) -> Result<(), Refusal> {
        let mut live = self.live.lock().await;
        let conversation = self.conversation(project, id)?;
        if conversation.access == Access::Review {
            return refuse("ended", ONLY_REVIEWS);
        }
        let log = self.store.log(id);
        if log.has_prompt(&prompt.id) {
            return Ok(());
        }
        self.check_idle()?;
        let missing = prompt.skills.missing(!log.has_prompts());
        if !missing.is_empty() && !prompt.anyway {
            return refuse("skills-missing", missing.join("\n"));
        }
        if let Some(running) = live.as_ref().filter(|l| l.id == id) {
            let (reply, answer) = oneshot::channel();
            let asked = running.ask(Order::Prompt(prompt.clone(), reply), answer).await;
            // Its program may just have ended, and then a new one takes the prompt.
            if !asked.as_ref().is_err_and(|refusal| refusal.code == "ended") {
                return asked;
            }
        }
        if live.as_ref().is_some_and(|l| l.id != id) {
            self.check_unsaved(discard)?;
        }
        if let Some(other) = live.take() {
            other.end().await;
        }
        let instructions = match prompt.skills.catalogue() {
            Some(catalogue) => format!("{GUIDE}\n{catalogue}"),
            None => GUIDE.to_owned(),
        };
        let notices = prompt.skills.found.notices.clone();
        *live = Some(self.launch(conversation, None, instructions, prompt, notices, servers, past)?);
        Ok(())
    }

    /// Has a new program review a copy of the design, once. The conversation of the user stays, but
    /// takes no prompt meanwhile. `gaps` is what the copy lacks.
    pub async fn review(
        &self,
        project: &Path,
        provider: &str,
        model: Option<String>,
        (copy, gaps): (Snapshot, Vec<String>),
        servers: Vec<Server>,
        past: Arc<Past>,
    ) -> Result<ConversationView, Refusal> {
        // Held, so that no turn starts meanwhile.
        let _live = self.live.lock().await;
        let mut review = self.review.lock().await;
        self.check_idle()?;
        self.check_unsaved(false)?;
        let mut conversation = self.new_conversation(project, provider, Access::Review, model)?;
        conversation.title = "Review".to_owned();
        conversation.reviewed = Some(copy.hash(DESIGN));
        self.put(&conversation)?;
        let prompt = Prompt {
            id: conversation.id.clone(),
            text: "Review the design in this folder.".to_owned(),
            skills: Arc::default(),
            anyway: true,
        };
        let notices = gaps
            .iter()
            .map(|gap| format!("Not in the copy that is reviewed: {gap}"));
        let started = self.launch(
            conversation.clone(),
            Some(copy),
            REVIEWER.to_owned(),
            prompt,
            notices.collect(),
            servers.into_iter().map(only_reading).collect(),
            past,
        )?;
        // One that ended by itself is still there.
        if let Some(old) = review.replace(started) {
            old.end().await;
        }
        Ok(self.view(conversation))
    }

    /// Starts a program with its first prompt. It works in `copy` if there is one.
    #[allow(clippy::too_many_arguments)]
    fn launch(
        &self,
        conversation: Conversation,
        copy: Option<Snapshot>,
        instructions: String,
        prompt: Prompt,
        notices: Vec<String>,
        mut servers: Vec<Server>,
        past: Arc<Past>,
    ) -> Result<Live, Refusal> {
        let provider = self.provider(&conversation.provider)?;
        let id = conversation.id.clone();
        let Some(hold) = self.store.hold(&id) else {
            return refuse("turn-running", "Another Tamra works on this conversation.");
        };
        let (orders, inbox) = mpsc::channel(16);
        // Not every program takes the long form that Windows gives for a real path.
        let dir: PathBuf = shown(copy.as_ref().map_or(&conversation.dir, |c| c.dir())).into();
        let access = conversation.access;
        // Also for a review: a datasheet that the user agreed to stays when the copy is gone.
        servers.extend(datasheets::server(Path::new(&shown(&conversation.dir))));
        let status = match access {
            Access::Review => &self.review_status,
            _ => &self.status,
        };
        let mut work = Work {
            design: Design::new(dir.clone()),
            start: Start {
                dir,
                resume: conversation.native.clone(),
                model: conversation.model.clone(),
                access,
                servers,
                instructions,
            },
            conversation,
            store: self.store.clone(),
            log: self.store.log(&id),
            uses: self.uses.clone(),
            status: status.clone(),
            problems: self.problems.clone(),
            turn: None,
            pending: vec![],
            past,
            keep: None,
            copy,
            said: String::new(),
            _hold: hold,
        };
        // Before the answer, so that the next request already finds the turn.
        let text = work.begin(&prompt, State::Starting);
        for text in notices {
            work.log.add(Event::Notice { text });
        }
        Ok(Live {
            id,
            access,
            orders,
            work: tokio::spawn(work.run(provider, text, inbox)),
        })
    }

    pub async fn change(&self, project: &Path, id: &str, change: Change) -> Result<ConversationView, Refusal> {
        let mut live = self.live.lock().await;
        let is_review = self.conversation(project, id)?.access == Access::Review;
        if is_review || change.access == Some(Access::Review) {
            return refuse("ended", ONLY_REVIEWS);
        }
        if let Some(running) = live.take_if(|l| l.id == id) {
            // A program that may only look was started without the tools to change something. It has
            // nothing to lose either.
            let more = !running.access.changes() && change.access.is_some_and(Access::changes);
            if !more {
                let (reply, answer) = oneshot::channel();
                let changed = running.ask(Order::Change(change.clone(), reply), answer).await;
                *live = Some(running);
                if !changed.as_ref().is_err_and(|refusal| refusal.code == "ended") {
                    changed?;
                    return Ok(self.view(self.conversation(project, id)?));
                }
            } else if self.is_busy() {
                *live = Some(running);
                return refuse("turn-running", "The agent is still working. Stop it first, or wait.");
            } else {
                running.end().await;
            }
        }
        // Read only now, because its program may have changed it.
        let mut conversation = self.conversation(project, id)?;
        change.apply(&mut conversation);
        match self.store.put(&conversation) {
            Ok(()) => Ok(self.view(conversation)),
            Err(error) => refuse("start-failed", format!("The change could not be kept: {error}")),
        }
    }

    pub async fn interrupt(&self, project: &Path, id: &str) -> Result<(), Refusal> {
        self.conversation(project, id)?;
        let (reply, answer) = oneshot::channel();
        self.order(id, Order::Interrupt(reply), answer).await
    }

    pub async fn answer(&self, project: &Path, id: &str, request: String, given: Answer) -> Result<(), Refusal> {
        self.conversation(project, id)?;
        let (reply, answer) = oneshot::channel();
        self.order(id, Order::Answer(request, given, reply), answer).await
    }

    async fn order(
        &self,
        id: &str,
        order: Order,
        answer: oneshot::Receiver<Result<(), Refusal>>,
    ) -> Result<(), Refusal> {
        let is_review = self.review_status().is_some_and(|s| s.conversation == id);
        let slot = if is_review { &self.review } else { &self.live };
        match slot.lock().await.as_ref().filter(|l| l.id == id) {
            Some(live) => live.ask(order, answer).await,
            None => refuse("ended", "The agent does not run any more."),
        }
    }

    pub async fn delete(&self, project: &Path, id: &str, discard: bool) -> Result<(), Refusal> {
        let mut live = self.live.lock().await;
        self.conversation(project, id)?;
        if live.as_ref().is_some_and(|l| l.id == id) {
            self.check_unsaved(discard)?;
        }
        if let Some(running) = live.take_if(|l| l.id == id) {
            running.end().await;
        }
        if let Some(running) = self.review.lock().await.take_if(|l| l.id == id) {
            running.end().await;
        }
        if self.store.hold(id).is_none() {
            return refuse("turn-running", "Another Tamra works on this conversation.");
        }
        let deleted = self.store.delete(id);
        deleted.or_else(|e| refuse("start-failed", format!("The conversation could not be deleted: {e}")))
    }

    /// Notes why a finding of a review is no problem, or with no reason that it may be one after all.
    pub fn judge(&self, project: &Path, id: &str, finding: usize, reason: Option<String>) -> Result<(), Refusal> {
        self.conversation(project, id)?;
        let Some(_hold) = self.store.hold(id) else {
            return refuse("turn-running", "The review is still running. Wait until it is done.");
        };
        let log = self.store.log(id);
        if finding >= log.findings() {
            return refuse("not-found", "The review has no such finding.");
        }
        log.add(Event::Judged { finding, reason });
        Ok(())
    }

    /// Notes in the conversations that the user went back. Their agents read it with the next prompt.
    pub fn went_back(&self, went: &Went) {
        for id in &went.conversations {
            // One that was deleted meanwhile needs no note.
            if self.store.get(id).is_some() {
                self.store.log(id).add(Event::WentBack {
                    turns: went.turns,
                    again: went.again,
                });
            }
        }
    }

    /// Ends the programs that run. Afterwards nothing works on the project.
    pub async fn end(&self) {
        let mut live = self.live.lock().await;
        if let Some(review) = self.review.lock().await.take() {
            review.end().await;
        }
        if let Some(live) = live.take() {
            live.end().await;
        }
    }
}

impl Live {
    async fn ask(&self, order: Order, answer: oneshot::Receiver<Result<(), Refusal>>) -> Result<(), Refusal> {
        let gone = || refuse("ended", "The agent does not run any more.");
        if self.orders.send(order).await.is_err() {
            return gone();
        }
        answer.await.unwrap_or_else(|_| gone())
    }

    async fn end(self) {
        let _ = self.orders.send(Order::End).await;
        let _ = self.work.await;
    }
}

struct Turn {
    /// Keeps Tamra from ending because no page is open.
    _use: Use,
    /// When the program is ended if it did not stop by then.
    stop_by: Option<Instant>,
    /// The entry with the project as it was before this turn, or why there is none.
    before: Option<Result<u64, String>>,
    /// Something that can change the project was allowed.
    is_changing: bool,
}

struct Pending {
    request: String,
    until: Instant,
}

/// One running program.
struct Work {
    start: Start,
    conversation: Conversation,
    store: Arc<Store>,
    log: Arc<Log>,
    uses: watch::Sender<usize>,
    status: watch::Sender<Option<Status>>,
    problems: Problems,
    turn: Option<Turn>,
    /// What waits for the user.
    pending: Vec<Pending>,
    design: Design,
    past: Arc<Past>,
    /// Keeps Tamra from ending while something is not saved.
    keep: Option<Use>,
    /// The files that a review works on. They go when its program is gone.
    copy: Option<Snapshot>,
    /// What the reviewer said, with its findings somewhere in it.
    said: String,
    /// Keeps other Tamras away.
    _hold: Hold,
}

/// Why the task goes on or ends.
enum Next {
    On,
    End(Option<String>),
}

impl Work {
    async fn run(mut self, provider: Arc<dyn Provider>, prompt: String, mut inbox: mpsc::Receiver<Order>) {
        let start = Start {
            dir: self.start.dir.clone(),
            resume: self.start.resume.take(),
            model: self.start.model.take(),
            access: self.start.access,
            servers: std::mem::take(&mut self.start.servers),
            instructions: std::mem::take(&mut self.start.instructions),
        };
        let reason = match self.open(&*provider, start, &mut inbox).await {
            Ok(session) => self.talk(session, prompt, &mut inbox).await,
            Err(reason) => reason,
        };
        self.withdraw();
        if self.turn.is_some() {
            let stopped = reason.is_none();
            let result = if stopped { Finish::Interrupted } else { Finish::Failed };
            self.finish(result, reason.clone()).await;
        }
        let lost = self.design.unsaved();
        if !lost.is_empty() {
            let text = format!(
                "The program ended before this was saved, so its changes are lost: {}",
                lost.join(", ")
            );
            self.log.add(Event::Notice { text });
        }
        // First, because who reads that it ended may ask for the next turn at once.
        self.status.send_replace(None);
        self.log.add(Event::Ended { reason });
    }

    /// Starts the program. An error without a reason means that the user stopped it.
    async fn open(
        &mut self,
        provider: &dyn Provider,
        start: Start,
        inbox: &mut mpsc::Receiver<Order>,
    ) -> Result<Session, Option<String>> {
        let opening = tokio::time::timeout(START_LIMIT, provider.open(start));
        tokio::pin!(opening);
        loop {
            tokio::select! {
                opened = &mut opening => return match opened {
                    Ok(opened) => opened.map_err(Some),
                    Err(_) => Err(Some("The program did not start in time.".to_owned())),
                },
                order = inbox.recv() => match order {
                    None | Some(Order::End) => return Err(None),
                    Some(Order::Interrupt(reply)) => {
                        let _ = reply.send(Ok(()));
                        return Err(None);
                    }
                    Some(Order::Prompt(_, reply) | Order::Answer(_, _, reply) | Order::Change(_, reply)) => {
                        let _ = reply.send(refuse("turn-running", "The agent is still starting."));
                    }
                }
            }
        }
    }

    async fn talk(&mut self, session: Session, prompt: String, inbox: &mut mpsc::Receiver<Order>) -> Option<String> {
        let Session { commands, mut events } = session;
        let _ = commands.send(Command::Prompt(prompt)).await;
        self.show();
        let mut reason = loop {
            let next = tokio::select! {
                event = events.recv() => match event {
                    None => Next::End(Some("The program ended.".to_owned())),
                    Some(event) => self.happened(event, &mut events, &commands).await,
                },
                order = inbox.recv() => self.ordered(order, &commands).await,
                () = sleep_until(self.deadline()) => self.late(&commands).await,
            };
            if let Next::End(reason) = next {
                break reason;
            }
        };
        // The program ends without commands, and closes `events` once it is gone.
        drop(commands);
        let gone = async { while events.recv().await.is_some() {} };
        if tokio::time::timeout(END_LIMIT, gone).await.is_err() {
            reason = Some("The program could not be stopped.".to_owned());
        }
        reason
    }

    /// Notes a prompt, which starts a turn. Gives what the program gets.
    fn begin(&mut self, prompt: &Prompt, state: State) -> String {
        let mut text = with_note(&self.log.went_back(), &prompt.text);
        let missing = prompt.skills.missing(!self.log.has_prompts());
        let attached = prompt.skills.attach(&mut self.conversation.skills);
        self.design.offer_skills(self.conversation.skills.copies.clone());
        self.design.begin_turn();
        self.turn = Some(Turn {
            _use: Use::new(&self.uses),
            stop_by: None,
            before: None,
            is_changing: false,
        });
        if self.conversation.title.is_empty() {
            let words = prompt.text.split_whitespace().collect::<Vec<_>>().join(" ");
            self.conversation.title = words.chars().take(TITLE).collect();
        }
        self.conversation.used = now();
        self.keep();
        self.log.add(Event::Prompt {
            id: prompt.id.clone(),
            text: prompt.text.clone(),
        });
        if !missing.is_empty() {
            let text = format!("Without a skill that was asked for. {}.", missing.join("; "));
            self.log.add(Event::Notice { text });
        }
        if let Some(attached) = attached {
            text = format!("{}\n\n{text}", attached.text);
            self.log.add(Event::Skills(attached));
        }
        self.tell(state);
        text
    }

    async fn finish(&mut self, result: Finish, reason: Option<String>) {
        self.withdraw();
        self.note_changes().await;
        let stopping = self.turn.take().is_some_and(|t| t.stop_by.is_some());
        // Some programs call a turn that was stopped a failed one.
        let result = if stopping { Finish::Interrupted } else { result };
        // The user knows why, and what the program says about it is for its makers.
        let reason = reason.filter(|_| result != Finish::Interrupted);
        if result == Finish::Done {
            self.note_findings().await;
        }
        let mut problems = self.problems.lock().unwrap();
        match (result, &reason) {
            (Finish::Done, _) => drop(problems.remove(&self.conversation.provider)),
            (Finish::Failed, Some(reason)) => {
                let short = without_home(reason).chars().take(LONGEST_PROBLEM).collect();
                problems.insert(self.conversation.provider.clone(), short);
            }
            _ => {}
        }
        drop(problems);
        if result != Finish::Done {
            // It may not have got that far.
            self.hand_over_again();
        }
        self.log.add(Event::TurnFinished { result, reason });
    }

    /// The next message names the skills again, because the assistant may not have them in mind.
    fn hand_over_again(&mut self) {
        if self.conversation.skills.handed.take().is_some() {
            self.keep();
        }
    }

    /// Keeps the project as it is, unless this turn may have changed it already.
    async fn keep_before(&mut self) {
        let Some(turn) = self.turn.as_mut().filter(|t| !t.is_changing) else {
            return;
        };
        let entry = turn.before.take().and_then(Result::ok);
        let kept = self
            .past
            .begin(&self.conversation.id, entry, self.design.unseen())
            .await;
        if let (Err(_), Some(old)) = (&kept, entry) {
            // It is about an earlier state than the one that this turn begins with.
            self.past.forget(old).await;
        }
        turn.before = Some(kept);
    }

    /// Why the project cannot go back to before this turn.
    fn no_way_back(&self) -> Option<&String> {
        self.turn.as_ref()?.before.as_ref()?.as_ref().err()
    }

    async fn note_changes(&mut self) {
        let Some(turn) = &mut self.turn else { return };
        let Some(Ok(entry)) = turn.before.take() else { return };
        if !turn.is_changing {
            return self.past.forget(entry).await;
        }
        match self.past.finish(entry, self.design.unseen()).await {
            Ok(None) => {}
            Ok(Some(changed)) => {
                let mut gaps = changed.before.gaps.clone();
                gaps.extend(changed.after.iter().flat_map(|a| a.gaps.clone()));
                gaps.sort();
                gaps.dedup();
                self.log.add(Event::Changed {
                    entry,
                    files: changed_files(&changed),
                    gaps,
                });
            }
            Err(why) => self.log.add(Event::Notice {
                text: format!("Tamra could not keep what this turn changed: {why}"),
            }),
        }
    }

    /// Reads what a review found, and leaves out what is not in the design.
    async fn note_findings(&mut self) {
        let Some(copy) = &self.copy else { return };
        let mut found = match findings::read(&self.said) {
            Ok(found) => found,
            Err(why) => {
                let text = format!("Tamra could not read a list of findings in the answer: {why}");
                return self.log.add(Event::Notice { text });
            }
        };
        match self.past.names(copy.dir()).await {
            Ok(names) => names.check(&mut found),
            Err(why) => self.log.add(Event::Notice {
                text: format!("Tamra could not check that what the findings name is in the design: {why}"),
            }),
        }
        self.log.add(Event::Findings(found));
    }

    fn keep(&self) {
        if let Err(error) = self.store.put(&self.conversation) {
            tracing::warn!(%error, "could not keep what a conversation is about");
        }
    }

    fn tell(&mut self, state: State) {
        let unsaved = self.design.unsaved();
        self.keep = (!unsaved.is_empty()).then(|| self.keep.take().unwrap_or_else(|| Use::new(&self.uses)));
        self.status.send_replace(Some(Status {
            conversation: self.conversation.id.clone(),
            state,
            unsaved,
        }));
    }

    fn show(&mut self) {
        self.tell(match (&self.turn, self.pending.is_empty()) {
            (None, _) => State::Ready,
            (Some(_), true) => State::Working,
            (Some(_), false) => State::Waiting,
        });
    }

    fn deadline(&self) -> Option<Instant> {
        let stop_by = self.turn.as_ref().and_then(|t| t.stop_by);
        self.pending.iter().map(|p| p.until).chain(stop_by).min()
    }

    /// Nothing can be allowed any more.
    fn withdraw(&mut self) {
        for Pending { request, .. } in self.pending.drain(..) {
            self.log.add(Event::ApprovalWithdrawn { request });
        }
    }

    async fn happened(
        &mut self,
        event: Event,
        events: &mut mpsc::Receiver<Event>,
        commands: &mpsc::Sender<Command>,
    ) -> Next {
        match event {
            Event::Ended { reason } => return Next::End(reason),
            // The manager's own.
            Event::Prompt { .. } | Event::Skills(_) | Event::ApprovalSettled { .. } => {}
            Event::Changed { .. } | Event::WentBack { .. } | Event::Findings(_) | Event::Judged { .. } => {}
            Event::Started { ref native, .. } => {
                if self.conversation.native.as_ref() != Some(native) {
                    self.conversation.native = Some(native.clone());
                    self.keep();
                }
                self.log.add(event);
            }
            Event::Text { message, mut text } => {
                // Joins what is there already, because agents send every word by itself.
                let mut other = None;
                while let Ok(next) = events.try_recv() {
                    match next {
                        Event::Text { message: m, text: more } if m == message => text.push_str(&more),
                        next => {
                            other = Some(next);
                            break;
                        }
                    }
                }
                if self.copy.is_some() && self.said.len() < LONGEST_REVIEW {
                    self.said.push_str(&text);
                }
                self.log.add(Event::Text { message, text });
                if let Some(next) = other {
                    return Box::pin(self.happened(next, events, commands)).await;
                }
            }
            Event::ToolStarted { call, tool } => {
                self.design.started(&call, &tool);
                let tool = shortened(tool);
                self.log.add(Event::ToolStarted { call, tool });
            }
            Event::ToolFinished { call, ok, output } => {
                let before = self.design.unsaved();
                self.design.finished(&call, ok, &output);
                let output = cut(output);
                self.log.add(Event::ToolFinished { call, ok, output });
                if self.design.unsaved() != before {
                    self.show();
                }
            }
            Event::ApprovalWanted { request, tool, .. } => return self.wanted(request, tool, commands).await,
            Event::ApprovalWithdrawn { request } => {
                if self.settle(&request) {
                    self.log.add(Event::ApprovalWithdrawn { request });
                    self.show();
                }
            }
            Event::TurnFinished { result, reason } => {
                if self.turn.is_some() {
                    self.finish(result, reason).await;
                    if self.conversation.access == Access::Review {
                        return Next::End(None);
                    }
                    self.show();
                }
            }
            Event::Compacted => {
                self.hand_over_again();
                self.log.add(event);
            }
            Event::Usage(_) | Event::Limits(_) | Event::Notice { .. } => self.log.add(event),
        }
        Next::On
    }

    async fn wanted(&mut self, request: String, tool: Tool, commands: &mpsc::Sender<Command>) -> Next {
        let stopping = self.turn.as_ref().is_none_or(|t| t.stop_by.is_some());
        let access = self.conversation.access;
        let changes = !stopping && access.changes() && !is_harmless(&self.design, &tool);
        if changes {
            self.keep_before().await;
        }
        let answer = match decide(access, &self.design, &tool, self.no_way_back().is_none()) {
            _ if stopping => Answer::Deny("The user stopped the turn.".to_owned()),
            Verdict::Run => {
                self.may_change(changes);
                Answer::Allow
            }
            Verdict::Refuse(why) => Answer::Deny(why.to_owned()),
            Verdict::Ask => {
                self.pending.push(Pending {
                    request: request.clone(),
                    until: Instant::now() + APPROVAL_LIMIT,
                });
                let plan = self.design.plan(&tool).cloned();
                let mut tool = shortened(tool);
                tool.files.extend(self.design.file(&tool).map(Path::to_owned));
                // The web and the like change nothing here.
                let no_way_back = self.no_way_back().filter(|_| tool.kind != Kind::Other).cloned();
                self.log.add(Event::ApprovalWanted {
                    request,
                    tool,
                    plan,
                    no_way_back,
                });
                self.show();
                return Next::On;
            }
        };
        send(commands, Command::Answer { request, answer }).await
    }

    fn may_change(&mut self, changes: bool) {
        if let Some(turn) = &mut self.turn {
            turn.is_changing |= changes;
        }
    }

    /// Takes a request off the list. Tells whether it was there.
    fn settle(&mut self, request: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|p| p.request != request);
        self.pending.len() < before
    }

    async fn ordered(&mut self, order: Option<Order>, commands: &mpsc::Sender<Command>) -> Next {
        match order {
            None | Some(Order::End) => Next::End(None),
            Some(Order::Prompt(prompt, reply)) => {
                if self.turn.is_some() {
                    let _ = reply.send(refuse("turn-running", "The agent is still working."));
                    return Next::On;
                }
                let text = self.begin(&prompt, State::Working);
                let _ = reply.send(Ok(()));
                send(commands, Command::Prompt(text)).await
            }
            Some(Order::Change(change, reply)) => {
                let model = change.model.clone();
                change.apply(&mut self.conversation);
                self.keep();
                let _ = reply.send(Ok(()));
                match model {
                    Some(model) => send(commands, Command::Model(model)).await,
                    None => Next::On,
                }
            }
            Some(Order::Interrupt(reply)) => {
                let _ = reply.send(Ok(()));
                match &mut self.turn {
                    Some(turn) if turn.stop_by.is_none() => turn.stop_by = Some(Instant::now() + INTERRUPT_LIMIT),
                    _ => return Next::On,
                }
                self.withdraw();
                self.show();
                send(commands, Command::Interrupt).await
            }
            Some(Order::Answer(request, answer, reply)) => {
                if !self.settle(&request) {
                    let _ = reply.send(refuse("approval-expired", "The agent does not wait for this any more."));
                    return Next::On;
                }
                self.answered(request, answer, By::User, commands, Some(reply)).await
            }
        }
    }

    async fn answered(
        &mut self,
        request: String,
        answer: Answer,
        by: By,
        commands: &mpsc::Sender<Command>,
        reply: Option<Reply>,
    ) -> Next {
        if answer == Answer::Allow && self.conversation.access.changes() {
            // Again, because the user may have changed something while the question waited.
            self.keep_before().await;
            self.may_change(true);
        }
        self.log.add(Event::ApprovalSettled {
            request: request.clone(),
            allowed: answer == Answer::Allow,
            by,
        });
        self.show();
        if let Some(reply) = reply {
            let _ = reply.send(Ok(()));
        }
        send(commands, Command::Answer { request, answer }).await
    }

    /// Something took too long.
    async fn late(&mut self, commands: &mpsc::Sender<Command>) -> Next {
        let now = Instant::now();
        if self.turn.as_ref().and_then(|t| t.stop_by).is_some_and(|by| by <= now) {
            return Next::End(None);
        }
        let Some(at) = self.pending.iter().position(|p| p.until <= now) else {
            return Next::On;
        };
        let request = self.pending.remove(at).request;
        let answer = Answer::Deny("The user did not answer in time.".to_owned());
        self.answered(request, answer, By::Timeout, commands, None).await
    }
}

const ONLY_REVIEWS: &str = "A review is started by itself, and ends with its answer.";

/// The server without its tools that change something, and without a word to the pages.
fn only_reading(server: Server) -> Server {
    let at = match server.at {
        At::Program { path, reading, .. } => At::Program {
            path,
            args: reading.clone(),
            reading,
            env: &[],
        },
        at => at,
    };
    Server { at, ..server }
}

/// The agent remembers a design that is not there any more, so it is told before what the user says.
fn with_note(went: &[(usize, bool)], text: &str) -> String {
    let Some((turns, again)) = went.last() else {
        return text.to_owned();
    };
    let count = match turns {
        1 => "the last turn that changed the project".to_owned(),
        n => format!("the last {n} turns that changed the project"),
    };
    let what = if *again {
        format!("The user had undone {count}, and has brought the changes back.")
    } else {
        format!("The user has undone {count}. The files are as they were before.")
    };
    format!("[Note from Tamra: {what} Read the files again before you go on.]\n\n{text}")
}

pub fn not_saved(files: &[String]) -> String {
    format!(
        "The agent has not saved its changes to {}. They are lost when it ends.",
        files.join(", ")
    )
}

async fn send(commands: &mpsc::Sender<Command>, command: Command) -> Next {
    // If the program is gone, its events tell why.
    let _ = commands.send(command).await;
    Next::On
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

fn cut(mut text: String) -> String {
    if text.len() > LONGEST_TEXT {
        let end = (0..=LONGEST_TEXT).rev().find(|i| text.is_char_boundary(*i));
        let left = text.len() - end.unwrap_or_default();
        text.truncate(end.unwrap_or_default());
        text.push_str(&format!("\n… {left} more bytes are not shown"));
    }
    text
}

fn shortened(mut tool: Tool) -> Tool {
    fn walk(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(text) => *text = cut(std::mem::take(text)),
            serde_json::Value::Array(all) => all.iter_mut().for_each(walk),
            serde_json::Value::Object(all) => all.values_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut tool.input);
    tool
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tamra_kicad::Project;

    use super::super::design::tests::call;
    use super::super::{BoxFuture, Kind, Readiness};
    use super::*;

    /// A program that the test speaks for.
    struct Puppet(mpsc::Sender<(Option<String>, mpsc::Receiver<Command>, mpsc::Sender<Event>)>);

    impl Provider for Puppet {
        fn info(&self) -> &'static Info {
            &Info {
                id: "puppet",
                name: "Puppet",
                home: "",
                sign_in: "",
            }
        }

        fn detect(&self) -> BoxFuture<'_, Detected> {
            Box::pin(async {
                Detected {
                    state: Readiness::Ready,
                    version: None,
                    account: None,
                }
            })
        }

        fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>> {
            Box::pin(async { Ok(vec![]) })
        }

        fn sign_in(&self) -> Option<(std::path::PathBuf, &'static [&'static str])> {
            None
        }

        fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>> {
            Box::pin(async move {
                let ((commands, told), (tell, events)) = (mpsc::channel(8), mpsc::channel(8));
                self.0
                    .send((start.resume, told, tell))
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(Session { commands, events })
            })
        }
    }

    struct Stage {
        dir: tempfile::TempDir,
        manager: Manager,
        opened: mpsc::Receiver<(Option<String>, mpsc::Receiver<Command>, mpsc::Sender<Event>)>,
        id: String,
        uses: watch::Receiver<usize>,
        past: Arc<Past>,
        skills: Arc<Offer>,
    }

    impl Stage {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let (to, opened) = mpsc::channel(1);
            let uses = watch::Sender::new(0);
            let store = Store::at(Some(dir.path().join("state")));
            let manager = Manager::with(vec![Arc::new(Puppet(to))], store, uses.clone());
            let made = manager.create(dir.path(), "puppet", Access::Ask, None);
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer");
            let loaded = Project::locate(&fixture).unwrap().load(&Default::default()).unwrap();
            let project = Project {
                dir: dir.path().canonicalize().unwrap(),
                name: "mixer".into(),
            };
            let state = Arc::new(crate::render::State::new(project, &loaded));
            let id = made.ok().unwrap().conversation.id;
            Self {
                manager,
                opened,
                id,
                uses: uses.subscribe(),
                past: Arc::new(Past::new(state, Some(&dir.path().join("state")))),
                skills: Arc::default(),
                dir,
            }
        }

        async fn prompt(&self, id: &str) -> Result<(), Refusal> {
            let prompt = Prompt {
                id: id.into(),
                text: format!("do {id}"),
                skills: self.skills.clone(),
                anyway: false,
            };
            self.manager
                .prompt(self.dir.path(), &self.id, prompt, vec![], self.past.clone(), false)
                .await
        }

        async fn answer(&self, request: &str, answer: Answer) -> Result<(), Refusal> {
            let project = self.dir.path();
            self.manager.answer(project, &self.id, request.into(), answer).await
        }

        async fn until(&self, state: Option<State>) {
            let mut changes = self.manager.changes();
            let reached = changes.wait_for(|s| s.as_ref().map(|s| s.state) == state);
            tokio::time::timeout(Duration::from_secs(3600), reached)
                .await
                .expect("the state is not reached")
                .unwrap();
        }

        /// What was noted, in short.
        fn noted(&self) -> Vec<String> {
            let log = self.manager.log(self.dir.path(), &self.id).unwrap();
            let events = log.after(0).unwrap().events;
            let short = events.iter().map(|e| match &e.event {
                Event::Text { text, .. } => format!("text {text}"),
                Event::ApprovalSettled { allowed, by, .. } => format!("settled {allowed} {by:?}"),
                Event::TurnFinished { result, .. } => format!("{result:?}"),
                other => serde_json::to_value(other).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            });
            short.collect()
        }
    }

    fn shell(request: &str) -> Event {
        Event::ApprovalWanted {
            request: request.into(),
            tool: Tool {
                kind: Kind::Shell,
                name: "Bash".into(),
                files: vec![],
                input: Default::default(),
            },
            plan: None,
            no_way_back: None,
        }
    }

    /// A call of `kicad-ai-mcp` that worked.
    fn did(name: &str, input: Value, result: Value) -> [Event; 2] {
        let started = Event::ToolStarted {
            call: "c".into(),
            tool: call(name, input),
        };
        let finished = Event::ToolFinished {
            call: "c".into(),
            ok: true,
            output: json!({ "ok": true, "result": result }).to_string(),
        };
        [started, finished]
    }

    fn text(text: &str) -> Event {
        Event::Text {
            message: "m".into(),
            text: text.into(),
        }
    }

    fn done() -> Event {
        Event::TurnFinished {
            result: Finish::Done,
            reason: None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_waits_for_the_user_and_counts_as_use() {
        let mut stage = Stage::new();
        stage.prompt("p1").await.unwrap();
        assert!(stage.manager.is_busy(), "at once, before the program runs");
        assert_eq!(*stage.uses.borrow_and_update(), 1);
        let (resume, mut told, tell) = stage.opened.recv().await.unwrap();
        assert_eq!(resume, None);
        assert!(matches!(told.recv().await, Some(Command::Prompt(text)) if text == "do p1"));
        tell.send(Event::Started {
            native: "n".into(),
            model: None,
            account: None,
        })
        .await
        .unwrap();
        for piece in [text("a"), text("b"), shell("r")] {
            tell.send(piece).await.unwrap();
        }
        stage.until(Some(State::Waiting)).await;
        assert_eq!(stage.prompt("p2").await.unwrap_err().code, "turn-running");
        assert_eq!(
            stage.answer("other", Answer::Allow).await.unwrap_err().code,
            "approval-expired"
        );
        stage.answer("r", Answer::Allow).await.unwrap();
        assert!(matches!(
            told.recv().await,
            Some(Command::Answer {
                answer: Answer::Allow,
                ..
            })
        ));
        assert_eq!(
            stage.answer("r", Answer::Allow).await.unwrap_err().code,
            "approval-expired"
        );
        tell.send(done()).await.unwrap();
        stage.until(Some(State::Ready)).await;
        assert_eq!(*stage.uses.borrow(), 0);
        assert!(!stage.manager.is_busy());

        // The same request once more, as after a lost answer.
        stage.prompt("p1").await.unwrap();
        assert!(told.try_recv().is_err());
        let noted = stage.noted();
        let expected = ["prompt", "started", "approval-wanted", "settled true User", "Done"];
        let rest: Vec<_> = noted.iter().filter(|n| !n.starts_with("text")).collect();
        assert_eq!(rest, expected);
        let texts = noted.iter().filter_map(|n| n.strip_prefix("text "));
        assert_eq!(texts.collect::<String>(), "ab");

        // Goes on in a new program after the first is gone.
        drop((told, tell));
        stage.until(None).await;
        stage.prompt("p2").await.unwrap();
        assert_eq!(stage.opened.recv().await.unwrap().0.as_deref(), Some("n"));
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_error_is_kept_for_a_report_without_the_users_folder() {
        let mut stage = Stage::new();
        stage.prompt("p").await.unwrap();
        let (_, _told, tell) = stage.opened.recv().await.unwrap();
        let file = home().unwrap().join("broken.json");
        let failed = Event::TurnFinished {
            result: Finish::Failed,
            reason: Some(format!("cannot read {}", file.display())),
        };
        tell.send(failed).await.unwrap();
        stage.until(Some(State::Ready)).await;
        let problem = stage.manager.providers().await.remove(0).problem.unwrap();
        assert!(
            problem.starts_with("cannot read ~") && problem.ends_with("broken.json"),
            "{problem}"
        );

        stage.prompt("again").await.unwrap();
        tell.send(Event::TurnFinished {
            result: Finish::Done,
            reason: None,
        })
        .await
        .unwrap();
        stage.until(Some(State::Ready)).await;
        assert_eq!(stage.manager.providers().await.remove(0).problem, None);
    }

    /// Tamra's own skills, for a message in a stage.
    fn offer(dir: &Path, stage: crate::flow::Id) -> Arc<Offer> {
        use crate::skills::{registry::Registry, resolver, roles};
        let found = Registry::in_dir(dir).look(None, &Default::default(), 0);
        let input = resolver::Input {
            stage: Some(stage),
            role: &roles::skills(stage),
            ..resolver::NOTHING
        };
        let choice = resolver::choose(&found, &input);
        let stage = Some(stage);
        Arc::new(Offer {
            found,
            choice,
            stage,
            attached: vec![],
            rules: None,
        })
    }

    #[tokio::test(start_paused = true)]
    async fn skills_go_with_a_message_when_they_are_new_and_can_be_read() {
        let mut stage = Stage::new();
        let change = serde_json::from_value(json!({ "access": "look" })).unwrap();
        stage
            .manager
            .change(stage.dir.path(), &stage.id, change)
            .await
            .ok()
            .unwrap();
        stage.skills = offer(stage.dir.path(), crate::flow::Id::Brief);
        stage.prompt("p1").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        let mut heard = async || match told.recv().await {
            Some(Command::Prompt(text)) => text,
            Some(Command::Answer { answer, .. }) => format!("{answer:?}"),
            other => panic!("{other:?}"),
        };
        let first = heard().await;
        assert!(first.starts_with("[Tamra] Stage: Brief. Read these first"), "{first}");
        assert!(first.ends_with("SKILL.md\n\ndo p1"), "{first}");
        let log = stage.manager.log(stage.dir.path(), &stage.id).unwrap();
        let events = log.after(0).unwrap().events;
        let shown = events.iter().find_map(|e| match &e.event {
            Event::Skills(attached) => Some(attached.clone()),
            _ => None,
        });
        let shown = shown.unwrap();
        assert_eq!(first, format!("{}\n\ndo p1", shown.text), "the user sees all of it");

        let file = PathBuf::from(&shown.offered[0].file);
        for (file, runs) in [(file.clone(), true), (file.join("../../x"), false)] {
            let tool = Tool {
                kind: Kind::Read,
                name: "Read".into(),
                files: vec![file],
                input: Default::default(),
            };
            tell.send(Event::ApprovalWanted {
                request: "r".into(),
                tool,
                plan: None,
                no_way_back: None,
            })
            .await
            .unwrap();
            assert_eq!(heard().await == "Allow", runs);
        }
        let mut turn = async |stage: &Stage, id: &str, end: Vec<Event>| {
            for event in end {
                tell.send(event).await.unwrap();
            }
            stage.until(Some(State::Ready)).await;
            stage.prompt(id).await.unwrap();
            heard().await
        };
        assert_eq!(turn(&stage, "p2", vec![done()]).await, "do p2", "it has them already");
        let failed = Event::TurnFinished {
            result: Finish::Failed,
            reason: None,
        };
        assert_eq!(
            turn(&stage, "p3", vec![failed]).await,
            format!("{}\n\ndo p3", shown.text)
        );
        assert_eq!(
            turn(&stage, "p4", vec![Event::Compacted, done()]).await,
            format!("{}\n\ndo p4", shown.text)
        );
        stage.skills = offer(stage.dir.path(), crate::flow::Id::Board);
        let next = turn(&stage, "p5", vec![done()]).await;
        assert!(next.starts_with("[Tamra] Stage: Board."), "{next}");
        assert!(stage.manager.skills_told().contains(&shown.offered[0].digest));
    }

    #[tokio::test(start_paused = true)]
    async fn an_approval_is_denied_when_nobody_answers() {
        let mut stage = Stage::new();
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        told.recv().await.unwrap();
        tell.send(shell("r")).await.unwrap();
        stage.until(Some(State::Waiting)).await;
        let asked = Instant::now();
        assert!(matches!(
            told.recv().await,
            Some(Command::Answer {
                answer: Answer::Deny(_),
                ..
            })
        ));
        assert_eq!(asked.elapsed().as_secs(), APPROVAL_LIMIT.as_secs());
        stage.until(Some(State::Working)).await;
        assert_eq!(stage.noted()[1..], ["approval-wanted", "settled false Timeout"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopped_turn_allows_nothing_and_a_deaf_program_is_ended() {
        let mut stage = Stage::new();
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        told.recv().await.unwrap();
        tell.send(shell("r")).await.unwrap();
        stage.until(Some(State::Waiting)).await;
        let project = stage.dir.path().to_owned();
        stage.manager.interrupt(&project, &stage.id).await.unwrap();
        assert!(matches!(told.recv().await, Some(Command::Interrupt)));
        assert_eq!(
            stage.answer("r", Answer::Allow).await.unwrap_err().code,
            "approval-expired"
        );
        tell.send(shell("r2")).await.unwrap();
        assert!(matches!(
            told.recv().await,
            Some(Command::Answer {
                answer: Answer::Deny(_),
                ..
            })
        ));

        // It never stops, so its commands end, which is how a program is told to end.
        assert!(told.recv().await.is_none());
        drop(tell);
        stage.until(None).await;
        assert_eq!(
            stage.noted()[1..],
            ["approval-wanted", "approval-withdrawn", "Interrupted", "ended"]
        );
        assert_eq!(*stage.uses.borrow(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_approval_shows_the_plan_and_unsaved_work_is_not_lost_unasked() {
        let mut stage = Stage::new();
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        told.recv().await.unwrap();
        let file = "/p/a.kicad_sch";
        let status = json!({ "session_id": "s", "document": file, "provider": "headless" });
        let plan = json!({ "plan_id": "p-1", "can_apply": true });
        let apply = json!({ "session": "s", "plan_id": "p-1" });
        let before = [
            did("session_open", json!({}), status),
            did("sch_wire_plan", json!({}), plan.clone()),
        ];
        let wanted = Event::ApprovalWanted {
            request: "r".into(),
            tool: call("sch_apply_plan", apply.clone()),
            plan: None,
            no_way_back: None,
        };
        for event in before.into_iter().flatten().chain([wanted]) {
            tell.send(event).await.unwrap();
        }
        stage.until(Some(State::Waiting)).await;
        let log = stage.manager.log(stage.dir.path(), &stage.id).unwrap();
        let last = log.after(0).unwrap().events.pop().unwrap();
        let Event::ApprovalWanted { tool, plan: shown, .. } = &last.event else {
            panic!("{last:?}")
        };
        assert_eq!(tool.files, [PathBuf::from(file)]);
        assert_eq!(shown.as_ref().unwrap().result, plan);

        stage.answer("r", Answer::Allow).await.unwrap();
        for event in did("sch_apply_plan", apply, json!({})).into_iter().chain([done()]) {
            tell.send(event).await.unwrap();
        }
        stage.until(Some(State::Ready)).await;
        assert_eq!(stage.manager.unsaved(), ["a.kicad_sch"]);
        assert_eq!(*stage.uses.borrow(), 1, "Tamra does not end by itself");

        let project = stage.dir.path().to_owned();
        let made = stage.manager.create(&project, "puppet", Access::Ask, None);
        let other = made.ok().unwrap().conversation.id;
        let prompt = Prompt {
            id: "q".into(),
            text: "q".into(),
            skills: Arc::default(),
            anyway: false,
        };
        let past = stage.past.clone();
        let refused = stage
            .manager
            .prompt(&project, &other, prompt, vec![], past, false)
            .await;
        assert_eq!(refused.unwrap_err().code, "unsaved-work");
        let refused = stage.manager.delete(&project, &stage.id, false).await;
        assert_eq!(refused.unwrap_err().code, "unsaved-work");
        stage.manager.delete(&project, &other, false).await.unwrap();

        drop((told, tell));
        stage.until(None).await;
        assert_eq!(
            stage.noted().iter().rev().take(2).collect::<Vec<_>>(),
            ["ended", "notice"]
        );
        assert_eq!(*stage.uses.borrow(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_is_kept_from_the_moment_the_user_allows_a_change() {
        let mut stage = Stage::new();
        let brief = stage.dir.path().join("docs/brief.md");
        std::fs::create_dir(brief.parent().unwrap()).unwrap();
        std::fs::write(&brief, "first").unwrap();
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        told.recv().await.unwrap();
        tell.send(shell("r")).await.unwrap();
        stage.until(Some(State::Waiting)).await;
        std::fs::write(&brief, "by the user").unwrap();
        stage.answer("r", Answer::Allow).await.unwrap();
        told.recv().await.unwrap();
        std::fs::write(&brief, "by the agent").unwrap();
        tell.send(done()).await.unwrap();
        stage.until(Some(State::Ready)).await;

        let log = stage.manager.log(stage.dir.path(), &stage.id).unwrap();
        let events = log.after(0).unwrap().events;
        let Event::Changed { entry, files, gaps } = &events[events.len() - 2].event else {
            panic!("{events:?}")
        };
        assert_eq!(
            (files.as_slice(), gaps.len()),
            (["docs/brief.md".to_owned()].as_slice(), 0)
        );
        assert_eq!(
            stage.past.held(*entry, "docs/brief.md"),
            ["by the user", "by the agent"]
        );

        // Denied, while the user goes on working.
        stage.prompt("q").await.unwrap();
        told.recv().await.unwrap();
        tell.send(shell("r2")).await.unwrap();
        stage.until(Some(State::Waiting)).await;
        std::fs::write(&brief, "by the user again").unwrap();
        stage.answer("r2", Answer::Deny("no".into())).await.unwrap();
        tell.send(done()).await.unwrap();
        stage.until(Some(State::Ready)).await;
        assert_eq!(stage.past.count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn says_when_there_is_no_way_back() {
        let mut stage = Stage::new();
        std::fs::write(stage.dir.path().join("state/history"), "in the way").unwrap();
        stage.prompt("p").await.unwrap();
        let (_, _told, tell) = stage.opened.recv().await.unwrap();
        tell.send(shell("r")).await.unwrap();
        stage.until(Some(State::Waiting)).await;
        let log = stage.manager.log(stage.dir.path(), &stage.id).unwrap();
        let last = log.after(0).unwrap().events.pop().unwrap();
        assert!(
            matches!(
                &last.event,
                Event::ApprovalWanted {
                    no_way_back: Some(_),
                    ..
                }
            ),
            "{last:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ending_waits_until_the_program_is_gone() {
        let mut stage = Stage::new();
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        let program = tokio::spawn(async move {
            while told.recv().await.is_some() {}
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(tell);
        });
        let started = Instant::now();
        stage.manager.end().await;
        assert_eq!(started.elapsed().as_secs(), 5);
        program.await.unwrap();
        assert_eq!(stage.manager.status(), None);
        stage.manager.delete(stage.dir.path(), &stage.id, false).await.unwrap();
        assert_eq!(stage.prompt("q").await.unwrap_err().code, "not-found");
    }

    #[tokio::test(start_paused = true)]
    async fn a_review_runs_beside_a_conversation_at_rest() {
        let mut stage = Stage::new();
        std::fs::write(stage.dir.path().join("mixer.kicad_sch"), "(kicad_sch)").unwrap();
        let review = |stage: &Stage| {
            let (past, project) = (stage.past.clone(), stage.dir.path().to_owned());
            async move { (past.copy().await.unwrap(), past, project) }
        };
        stage.prompt("p").await.unwrap();
        let (_, mut told, tell) = stage.opened.recv().await.unwrap();
        let (copy, past, project) = review(&stage).await;
        let start = stage.manager.review(&project, "puppet", None, copy, vec![], past);
        assert_eq!(start.await.err().unwrap().code, "turn-running");
        tell.send(done()).await.unwrap();
        stage.until(Some(State::Ready)).await;

        let (copy, past, project) = review(&stage).await;
        let folder = copy.0.dir().to_owned();
        let start = stage.manager.review(&project, "puppet", None, copy, vec![], past);
        let id = start.await.ok().unwrap().conversation.id;
        let (_, mut asked, answers) = stage.opened.recv().await.unwrap();
        assert!(matches!(asked.recv().await, Some(Command::Prompt(text)) if text.starts_with("Review")));
        assert!(stage.manager.is_busy() && folder.join("mixer.kicad_sch").is_file());
        assert_eq!(stage.prompt("q").await.unwrap_err().code, "turn-running");
        assert_eq!(
            stage.manager.status().unwrap().state,
            State::Ready,
            "the other program stays"
        );

        answers.send(done()).await.unwrap();
        // The program ends with its only turn.
        while asked.recv().await.is_some() {}
        drop(answers);
        let mut changes = stage.manager.review_changes();
        changes.wait_for(Option::is_none).await.unwrap();
        stage.manager.delete(&project, &id, false).await.unwrap();
        assert!(!folder.exists());
        stage.prompt("q").await.unwrap();
        assert!(matches!(told.recv().await, Some(Command::Prompt(_))));
    }

    #[test]
    fn long_texts_are_cut_between_letters() {
        let long = "ä".repeat(LONGEST_TEXT);
        let short = cut(format!("x{long}"));
        assert!(short.starts_with("xä") && short.ends_with("more bytes are not shown"));
        assert!(short.len() < LONGEST_TEXT + 100);
        assert_eq!(cut("ä".into()), "ä");
    }
}
