// SPDX-License-Identifier: GPL-3.0-or-later
//! What the connected design tools have told Tamra: their unsaved documents and what they did.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tamra_core::bridge::{Attach, Document, DocumentState, Event, Operation};
use tamra_core::model::{Activity, Connection, Kept, LiveView};
use tamra_kicad::Unsaved;

/// A publisher that has been silent for longer than this is taken for lost.
const SILENCE: Duration = Duration::from_secs(30);
const ACTIVITY_KEPT: usize = 100;
const TEXT_KEPT: usize = 300;
const OBJECTS_KEPT: usize = 50;

#[derive(Debug, Default)]
pub struct Live {
    publishers: BTreeMap<String, Publisher>,
    /// By document. Only the publisher that supplied one can end it.
    unsaved: [Option<Overlay>; 2],
    activity: VecDeque<(String, Activity)>,
    next_id: u64,
}

#[derive(Debug)]
struct Publisher {
    acknowledged: u64,
    seen: Instant,
    lost: bool,
}

#[derive(Debug)]
struct Overlay {
    publisher: String,
    /// The document, or why it cannot be had.
    content: Result<Arc<str>, String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accepted {
    New,
    /// Already seen, so nothing was changed.
    Repeated,
}

fn shortened(text: &str) -> String {
    text.chars().take(TEXT_KEPT).collect()
}

impl Live {
    /// Attaches a publisher, or notes that it is still there. Returns the last event accepted from
    /// it, and whether anything changed.
    pub fn attach(&mut self, request: &Attach, now: Instant) -> (u64, bool) {
        let known = self.publishers.get(&request.publisher_id).is_some_and(|p| !p.lost);
        if !known {
            // A tool that comes back does so as another publisher. What the lost one had open and
            // unsaved went with it, or is supplied again.
            let lost: Vec<String> = self
                .publishers
                .iter()
                .filter(|(id, p)| p.lost && **id != request.publisher_id)
                .map(|(id, _)| id.clone())
                .collect();
            for id in lost {
                self.detach(&id);
            }
        }
        let publisher = self
            .publishers
            .entry(request.publisher_id.clone())
            .or_insert(Publisher {
                acknowledged: 0,
                seen: now,
                lost: false,
            });
        publisher.seen = now;
        publisher.lost = false;
        (publisher.acknowledged, !known)
    }

    /// Takes in an event. `None` if the publisher is not attached.
    pub fn accept(&mut self, event: Event, now: Instant) -> Option<(u64, Accepted)> {
        let id = event.publisher_id;
        let publisher = self.publishers.get_mut(&id)?;
        publisher.seen = now;
        publisher.lost = false;
        if event.sequence <= publisher.acknowledged {
            return Some((publisher.acknowledged, Accepted::Repeated));
        }
        publisher.acknowledged = event.sequence;

        for operation in event.operations {
            self.record(&id, event.document, operation);
        }
        if event.missed > 0 {
            tracing::warn!(missed = event.missed, "the design tool left out operations");
        }
        let content = match event.state {
            DocumentState::Unsaved { content } => Some(Ok(content)),
            DocumentState::Unavailable { message } => Some(Err(shortened(&message))),
            DocumentState::Saved => {
                self.settle(&id, event.document, Kept::Saved);
                None
            }
            DocumentState::Reverted => {
                self.settle(&id, event.document, Kept::Discarded);
                None
            }
        };
        let slot = &mut self.unsaved[event.document as usize];
        match content {
            Some(content) => *slot = Some(Overlay { publisher: id, content }),
            None if slot.as_ref().is_some_and(|o| o.publisher == id) => *slot = None,
            None => {}
        }
        Some((event.sequence, Accepted::New))
    }

    pub fn detach(&mut self, id: &str) -> bool {
        for document in [Document::Schematic, Document::Board] {
            self.settle(id, document, Kept::Discarded);
            let slot = &mut self.unsaved[document as usize];
            if slot.as_ref().is_some_and(|o| o.publisher == id) {
                *slot = None;
            }
        }
        self.publishers.remove(id).is_some()
    }

    /// Marks silent publishers as lost. Returns whether any newly is.
    pub fn check(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for p in self.publishers.values_mut() {
            if !p.lost && now.duration_since(p.seen) > SILENCE {
                p.lost = true;
                changed = true;
            }
        }
        changed
    }

    fn record(&mut self, publisher: &str, document: Document, operation: Operation) {
        self.next_id += 1;
        let activity = Activity {
            id: self.next_id,
            document,
            tool: shortened(&operation.tool),
            summary: shortened(&operation.summary),
            status: operation.status,
            objects: operation
                .objects
                .iter()
                .take(OBJECTS_KEPT)
                .map(|o| shortened(o))
                .collect(),
            at: shortened(&operation.at),
            kept: Kept::Unsaved,
        };
        self.activity.push_front((publisher.to_owned(), activity));
        self.activity.truncate(ACTIVITY_KEPT);
    }

    /// Records what became of a publisher's unsaved changes to a document.
    fn settle(&mut self, publisher: &str, document: Document, kept: Kept) {
        for (from, activity) in &mut self.activity {
            if from == publisher && activity.document == document && activity.kept == Kept::Unsaved {
                activity.kept = kept;
            }
        }
    }

    pub fn unsaved(&self) -> Unsaved {
        let of = |document: Document| self.unsaved[document as usize].as_ref()?.content.clone().ok();
        Unsaved {
            schematic: of(Document::Schematic),
            board: of(Document::Board),
        }
    }

    /// Why the unsaved changes of some documents are not known.
    pub fn unknown(&self) -> Vec<String> {
        let unsaved = self.unsaved.iter().flatten();
        let whys = unsaved.filter_map(|o| o.content.as_ref().err());
        whys.map(|why| format!("Unsaved changes are missing: {why}")).collect()
    }

    /// Why a document's drawing may be out of date, however recently it was made.
    pub fn doubt(&self, document: Document) -> Option<String> {
        let overlay = self.unsaved[document as usize].as_ref()?;
        if let Err(why) = &overlay.content {
            return Some(format!("There are unsaved changes that cannot be shown: {why}"));
        }
        self.publishers
            .get(&overlay.publisher)
            .is_none_or(|p| p.lost)
            .then(|| "The AI session stopped answering, so these unsaved changes may be out of date.".to_owned())
    }

    pub fn view(&self) -> LiveView {
        let mut publishers = self.publishers.values();
        LiveView {
            connection: if self.publishers.is_empty() {
                Connection::None
            } else if publishers.any(|p| !p.lost) {
                Connection::Connected
            } else {
                Connection::Lost
            },
            activity: self.activity.iter().map(|(_, a)| a.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamra_core::bridge::PROTOCOL;

    fn attach(live: &mut Live, id: &str, now: Instant) -> (u64, bool) {
        let request = serde_json::json!({
            "protocol": PROTOCOL, "publisherId": id, "client": { "name": "test", "version": "1" }
        });
        live.attach(&serde_json::from_value(request).unwrap(), now)
    }

    fn event(id: &str, sequence: u64, state: serde_json::Value, tool: Option<&str>) -> Event {
        let operations: Vec<_> = tool
            .iter()
            .map(|t| serde_json::json!({ "tool": t, "status": "verified", "at": "2026-12-23T19:40:00Z" }))
            .collect();
        serde_json::from_value(serde_json::json!({
            "protocol": PROTOCOL, "publisherId": id, "sequence": sequence, "document": "board",
            "state": state, "operations": operations
        }))
        .unwrap()
    }

    fn unsaved(content: &str) -> serde_json::Value {
        serde_json::json!({ "is": "unsaved", "content": content })
    }

    fn is(state: &str) -> serde_json::Value {
        serde_json::json!({ "is": state })
    }

    fn board(live: &Live) -> Option<String> {
        live.unsaved().board.map(|c| c.to_string())
    }

    #[test]
    fn a_change_is_unsaved_until_the_document_is_saved() {
        let (mut live, now) = (Live::default(), Instant::now());
        assert!(live.accept(event("a", 1, unsaved("1"), None), now).is_none());
        attach(&mut live, "a", now);
        live.accept(event("a", 1, unsaved("1"), Some("move")), now);
        assert_eq!(board(&live).as_deref(), Some("1"));
        assert_eq!(live.view().activity[0].kept, Kept::Unsaved);
        live.accept(event("a", 2, is("saved"), Some("save")), now);
        assert_eq!(board(&live), None);
        assert!(live.view().activity.iter().all(|a| a.kept == Kept::Saved));
        live.accept(event("a", 3, unsaved("2"), Some("move")), now);
        live.accept(event("a", 4, is("reverted"), None), now);
        let kept: Vec<_> = live.view().activity.iter().map(|a| a.kept).collect();
        assert_eq!(kept, [Kept::Discarded, Kept::Saved, Kept::Saved]);
    }

    #[test]
    fn a_repeated_event_is_acknowledged_and_ignored() {
        let (mut live, now) = (Live::default(), Instant::now());
        attach(&mut live, "a", now);
        live.accept(event("a", 5, unsaved("new"), Some("move")), now);
        for sequence in [5, 4] {
            let answer = live.accept(event("a", sequence, unsaved("old"), Some("move")), now);
            assert_eq!(answer, Some((5, Accepted::Repeated)));
        }
        assert_eq!(board(&live).as_deref(), Some("new"));
        assert_eq!(live.view().activity.len(), 1);
        assert_eq!(attach(&mut live, "a", now), (5, false));
    }

    #[test]
    fn one_publisher_cannot_end_the_unsaved_changes_of_another() {
        let (mut live, now) = (Live::default(), Instant::now());
        attach(&mut live, "a", now);
        attach(&mut live, "b", now);
        live.accept(event("a", 1, unsaved("a's"), None), now);
        live.accept(event("b", 1, is("saved"), None), now);
        live.detach("b");
        assert_eq!(board(&live).as_deref(), Some("a's"));
        live.detach("a");
        assert_eq!(board(&live), None);
    }

    #[test]
    fn a_lost_publisher_keeps_its_drawing_until_a_new_one_attaches() {
        let (mut live, now) = (Live::default(), Instant::now());
        attach(&mut live, "a", now);
        live.accept(event("a", 1, unsaved("a's"), None), now);
        assert!(!live.check(now + SILENCE) && live.doubt(Document::Board).is_none());
        let later = now + SILENCE + Duration::from_secs(1);
        assert!(live.check(later) && !live.check(later));
        assert_eq!(live.view().connection, Connection::Lost);
        assert!(live.doubt(Document::Board).is_some());
        assert_eq!(board(&live).as_deref(), Some("a's"));
        attach(&mut live, "b", later);
        assert_eq!((board(&live), live.view().connection), (None, Connection::Connected));
    }

    #[test]
    fn changes_that_cannot_be_had_are_admitted() {
        let (mut live, now) = (Live::default(), Instant::now());
        attach(&mut live, "a", now);
        let state = serde_json::json!({ "is": "unavailable", "message": "KiCad was busy" });
        live.accept(event("a", 1, state, None), now);
        assert_eq!(board(&live), None);
        assert!(live.doubt(Document::Board).unwrap().contains("KiCad was busy"));
    }
}
