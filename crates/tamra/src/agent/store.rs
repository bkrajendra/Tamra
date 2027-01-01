// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversations, kept in the user's own state folder and never in a project.
//!
//! Each has two files: `<id>.json` says what it is, and `<id>.jsonl` holds its events, one in a line.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use super::{Access, Event, Finish};
use crate::bridge::{create_private_dir, state_dir};
use crate::json;
use crate::skills::offer::Told;

/// How much is kept of one conversation. The oldest events go first.
const LOG_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub provider: String,
    /// The provider's own id, once it told.
    pub native: Option<String>,
    /// The project's folder.
    pub dir: PathBuf,
    pub title: String,
    pub access: Access,
    pub model: Option<String>,
    /// In milliseconds since 1970, as is `used`.
    pub created: u64,
    pub used: u64,
    #[serde(default, skip_serializing_if = "Told::is_empty")]
    pub skills: Told,
    /// Only for a review: which state of the design it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    /// Rises by one within a conversation.
    pub sequence: u64,
    /// In milliseconds since 1970.
    pub time: u64,
    #[serde(flatten)]
    pub event: Event,
}

fn no_folder() -> std::io::Error {
    std::io::Error::other("the system names no folder for the user's files")
}

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_millis() as u64
}

pub struct Store {
    /// `None` when the system names no folder for the user.
    dir: Option<PathBuf>,
    /// The logs in use, so that who reads one hears from who writes it.
    logs: Mutex<HashMap<String, Weak<Log>>>,
}

impl Store {
    pub fn of_user() -> Self {
        Self::at(state_dir().map(|d| d.join("agent")))
    }

    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self::at(None)
    }

    pub fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            logs: Mutex::default(),
        }
    }

    /// `None` for an id that is not one of ours, as it comes from outside.
    fn file(&self, id: &str, kind: &str) -> Option<PathBuf> {
        let ours = !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit());
        ours.then(|| Some(self.dir.as_ref()?.join(format!("{id}.{kind}"))))?
    }

    /// Where it keeps everything, for the user only.
    pub fn folder(&self) -> std::io::Result<&Path> {
        let dir = self.dir.as_deref().ok_or_else(no_folder)?;
        create_private_dir(dir)?;
        Ok(dir)
    }

    pub fn get(&self, id: &str) -> Option<Conversation> {
        json::read(&self.file(id, "json")?)
    }

    pub fn put(&self, conversation: &Conversation) -> std::io::Result<()> {
        self.folder()?;
        json::write(
            &self.file(&conversation.id, "json").ok_or_else(no_folder)?,
            conversation,
        )
    }

    /// Those of a project, the last used first.
    pub fn list(&self, project: &Path) -> Vec<Conversation> {
        let mut found: Vec<_> = self.all().filter(|c| c.dir == project).collect();
        found.sort_by_key(|c| std::cmp::Reverse(c.used));
        found
    }

    /// The conversations of all projects. Blocks.
    pub fn all(&self) -> impl Iterator<Item = Conversation> {
        let files = self.dir.as_ref().and_then(|dir| std::fs::read_dir(dir).ok());
        files
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .filter_map(|path| json::read(&path))
    }

    pub fn delete(&self, id: &str) -> std::io::Result<()> {
        if let Some(log) = self.logs.lock().unwrap().remove(id).and_then(|log| log.upgrade()) {
            log.close();
        }
        for kind in ["jsonl", "lock", "json"] {
            match self.file(id, kind).map(std::fs::remove_file) {
                Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Keeps other Tamras from going on with the conversation, until the answer is dropped.
    pub fn hold(&self, id: &str) -> Option<Hold> {
        let file = File::create(self.file(id, "lock")?).ok()?;
        file.try_lock().is_ok().then_some(Hold(file))
    }

    /// The events of a conversation. Reads them from the disk unless they are in use.
    pub fn log(&self, id: &str) -> Arc<Log> {
        let mut logs = self.logs.lock().unwrap();
        logs.retain(|_, log| log.strong_count() > 0);
        if let Some(log) = logs.get(id).and_then(Weak::upgrade) {
            return log;
        }
        let log = Log::read(self.file(id, "jsonl"));
        // A turn without an end is one that Tamra did not survive, unless another Tamra is at it.
        if log.is_in_a_turn() && self.hold(id).is_some() {
            let reason = Some("Tamra ended during this turn.".to_owned());
            log.add(Event::TurnFinished {
                result: Finish::Failed,
                reason,
            });
            log.add(Event::Ended { reason: None });
        }
        let log = Arc::new(log);
        logs.insert(id.to_owned(), Arc::downgrade(&log));
        log
    }
}

pub struct Hold(File);

impl Drop for Hold {
    fn drop(&mut self) {
        // Closing the file is not enough: a program that starts at this moment still has a copy.
        let _ = self.0.unlock();
    }
}

pub struct Log {
    file: Option<PathBuf>,
    inner: Mutex<Inner>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct Inner {
    /// With the length of its line.
    events: VecDeque<(Arc<Stored>, usize)>,
    size: usize,
    /// The sequence number of the newest event.
    last: u64,
    /// Open for adding.
    out: Option<File>,
    /// The conversation was deleted.
    closed: bool,
}

/// What a page missed.
pub struct Missed {
    /// What it has does not go on in `events`, so it must start anew.
    pub reset: bool,
    pub events: Vec<Arc<Stored>>,
}

impl Log {
    fn read(file: Option<PathBuf>) -> Self {
        let mut inner = Inner::default();
        let bytes = file.as_ref().and_then(|f| std::fs::read(f).ok()).unwrap_or_default();
        for line in bytes.split(|b| *b == b'\n') {
            // A crash can leave half a line, and a newer Tamra an event that this one does not know.
            if let Ok(event) = serde_json::from_slice::<Stored>(line) {
                inner.last = event.sequence;
                inner.size += line.len() + 1;
                inner.events.push_back((Arc::new(event), line.len() + 1));
            }
        }
        let log = Self {
            file,
            inner: Mutex::new(inner),
            changed: watch::Sender::new(()),
        };
        if bytes.last().is_some_and(|b| *b != b'\n') {
            log.rewrite(&mut log.inner.lock().unwrap());
        }
        log
    }

    pub fn add(&self, event: Event) {
        let mut inner = self.inner.lock().unwrap();
        if inner.closed {
            return;
        }
        inner.last += 1;
        let event = Stored {
            sequence: inner.last,
            time: now(),
            event,
        };
        let mut line = serde_json::to_vec(&event).expect("an event has only text for its keys");
        line.push(b'\n');
        inner.size += line.len();
        inner.events.push_back((Arc::new(event), line.len()));
        if inner.size > LOG_LIMIT {
            while inner.size > LOG_LIMIT / 2 && inner.events.len() > 1 {
                let (_, size) = inner.events.pop_front().unwrap();
                inner.size -= size;
            }
            self.rewrite(&mut inner);
        } else {
            self.append(&mut inner, &line);
        }
        drop(inner);
        self.changed.send_replace(());
    }

    /// Without the file the conversation still goes on, and is only lost with this Tamra.
    fn append(&self, inner: &mut Inner, line: &[u8]) {
        let Some(file) = &self.file else { return };
        let mut write = || {
            if inner.out.is_none() {
                let mut options = File::options();
                options.create(true).append(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                inner.out = Some(options.open(file)?);
            }
            inner.out.as_mut().unwrap().write_all(line)
        };
        if let Err(error) = write() {
            tracing::warn!(%error, "could not keep an event of a conversation");
        }
    }

    fn rewrite(&self, inner: &mut Inner) {
        let Some(file) = &self.file else { return };
        // Windows replaces no file that is open.
        inner.out = None;
        let write = || {
            let new = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(Path::new(".")))?;
            let mut out = std::io::BufWriter::new(&new);
            for (event, _) in &inner.events {
                serde_json::to_writer(&mut out, event)?;
                out.write_all(b"\n")?;
            }
            out.flush()?;
            drop(out);
            new.persist(file)?;
            Ok::<_, std::io::Error>(())
        };
        if let Err(error) = write() {
            tracing::warn!(%error, "could not shorten a conversation");
        }
    }

    fn close(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.closed = true;
        inner.out = None;
        drop(inner);
        self.changed.send_replace(());
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// What came after an event. `None` once the conversation is deleted.
    pub fn after(&self, sequence: u64) -> Option<Missed> {
        let inner = self.inner.lock().unwrap();
        if inner.closed {
            return None;
        }
        let first = inner.events.front().map_or(inner.last + 1, |(e, _)| e.sequence);
        let reset = sequence + 1 < first || sequence > inner.last;
        let from = if reset { 0 } else { sequence };
        let skipped = inner.events.partition_point(|(e, _)| e.sequence <= from);
        Some(Missed {
            reset,
            events: inner.events.iter().skip(skipped).map(|(e, _)| e.clone()).collect(),
        })
    }

    pub fn has_prompt(&self, wanted: &str) -> bool {
        let inner = self.inner.lock().unwrap();
        let mut events = inner.events.iter().rev();
        events.any(|(e, _)| matches!(&e.event, Event::Prompt { id, .. } if id == wanted))
    }

    pub fn has_prompts(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        let mut events = inner.events.iter();
        events.any(|(e, _)| matches!(e.event, Event::Prompt { .. }))
    }

    /// How many findings a review has.
    pub fn findings(&self) -> usize {
        let inner = self.inner.lock().unwrap();
        let mut events = inner.events.iter().rev();
        let found = events.find_map(|(e, _)| match &e.event {
            Event::Findings(found) => Some(found.findings.len()),
            _ => None,
        });
        found.unwrap_or(0)
    }

    /// How the user went back since the last prompt: the number of turns, and whether they came back.
    pub fn went_back(&self) -> Vec<(usize, bool)> {
        let inner = self.inner.lock().unwrap();
        let events = inner.events.iter().rev().map(|(e, _)| &e.event);
        let since = events.take_while(|e| !matches!(e, Event::Prompt { .. }));
        let mut went: Vec<_> = since
            .filter_map(|e| match e {
                Event::WentBack { turns, again } => Some((*turns, *again)),
                _ => None,
            })
            .collect();
        went.reverse();
        went
    }

    fn is_in_a_turn(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        let mut events = inner.events.iter().rev();
        let last = events.find_map(|(e, _)| match e.event {
            Event::Prompt { .. } => Some(true),
            Event::TurnFinished { .. } | Event::Ended { .. } => Some(false),
            _ => None,
        });
        last.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Event {
        Event::Text {
            message: "m".into(),
            text: text.into(),
        }
    }

    fn prompt(id: &str) -> Event {
        Event::Prompt {
            id: id.into(),
            text: "do".into(),
        }
    }

    fn numbers(missed: &Missed) -> Vec<u64> {
        missed.events.iter().map(|e| e.sequence).collect()
    }

    #[test]
    fn a_page_goes_on_where_it_was_also_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = || Store::at(Some(dir.path().into()));
        let first = store();
        let log = first.log("ab");
        for t in ["a", "b", "c"] {
            log.add(text(t));
        }
        assert!(Arc::ptr_eq(&log, &first.log("ab")), "readers and the writer share it");

        let log = store().log("ab");
        let missed = log.after(1).unwrap();
        assert_eq!((missed.reset, numbers(&missed)), (false, vec![2, 3]));
        assert_eq!(numbers(&log.after(3).unwrap()), [0; 0]);
        let ahead = log.after(9).unwrap();
        assert_eq!((ahead.reset, numbers(&ahead)), (true, vec![1, 2, 3]));
        assert!(!log.has_prompt("p"));
    }

    #[test]
    fn a_crash_leaves_a_finished_turn_and_no_half_line() {
        let dir = tempfile::tempdir().unwrap();
        let store = || Store::at(Some(dir.path().into()));
        store().log("ab").add(prompt("p"));
        let file = dir.path().join("ab.jsonl");
        let mut torn = std::fs::read(&file).unwrap();
        torn.extend(br#"{"sequence":2,"ti"#);
        std::fs::write(&file, torn).unwrap();

        // Another Tamra works on it, so it is not over.
        let busy = store().hold("ab").unwrap();
        assert!(store().hold("ab").is_none());
        assert_eq!(numbers(&store().log("ab").after(0).unwrap()), [1]);
        drop(busy);

        let missed = store().log("ab").after(1).unwrap();
        assert!(matches!(
            &missed.events[0].event,
            Event::TurnFinished {
                result: Finish::Failed,
                ..
            }
        ));
        assert!(matches!(&missed.events[1].event, Event::Ended { .. }));
        assert_eq!(
            numbers(&store().log("ab").after(0).unwrap()),
            [1, 2, 3],
            "once is enough"
        );
    }

    #[test]
    fn a_hold_ends_although_a_program_that_starts_has_a_copy_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(Some(dir.path().into()));
        let hold = store.hold("ab").unwrap();
        let copy = hold.0.try_clone().unwrap();
        drop(hold);
        assert!(store.hold("ab").is_some());
        drop(copy);
    }

    #[test]
    fn a_long_conversation_loses_its_oldest_events() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(Some(dir.path().into()));
        let log = store.log("ab");
        let long = "x".repeat(LOG_LIMIT / 10);
        for _ in 0..12 {
            log.add(text(&long));
        }
        let missed = log.after(1).unwrap();
        assert!(missed.reset);
        assert_eq!(missed.events.last().unwrap().sequence, 12);
        assert!(std::fs::metadata(dir.path().join("ab.jsonl")).unwrap().len() < LOG_LIMIT as u64);
        let kept = numbers(&missed);
        drop((log, missed));
        assert_eq!(numbers(&store.log("ab").after(0).unwrap()), kept);
    }

    #[test]
    fn conversations_belong_to_a_project_and_can_be_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(Some(dir.path().join("agent")));
        let of = |id: &str, project: &str, used| Conversation {
            id: id.into(),
            provider: "fake".into(),
            native: None,
            dir: project.into(),
            title: String::new(),
            access: Access::Ask,
            model: None,
            created: 1,
            used,
            skills: Told::default(),
            reviewed: None,
        };
        for c in [of("a1", "/p", 1), of("a2", "/p", 3), of("a3", "/q", 2)] {
            store.put(&c).unwrap();
        }
        let ids = |project: &str| -> Vec<_> { store.list(Path::new(project)).into_iter().map(|c| c.id).collect() };
        assert_eq!(ids("/p"), ["a2", "a1"]);
        let log = store.log("a2");
        log.add(text("a"));
        store.delete("a2").unwrap();
        assert!(log.after(0).is_none());
        assert_eq!(ids("/p"), ["a1"]);
        assert!(!dir.path().join("agent/a2.jsonl").exists());
        store.delete("a2").unwrap();
        for outside in ["../a1", "", "a1.json", "C:a"] {
            assert!(store.get(outside).is_none());
        }
    }
}
