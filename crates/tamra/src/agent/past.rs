// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps what the open project held before and after each turn, outside of the project.

use std::path::Path;
use std::sync::Arc;

use tamra_core::history::{Entry, History, Limits};
use tamra_core::Snapshot;

use crate::render::{short_hash, State};

/// Besides the files that KiCad knows.
const PAPERS: &[&str] = &[
    "docs/brief.md",
    "docs/parts.md",
    "docs/preferences.md",
    "docs/decisions.md",
    ".tamra/fab.json",
];

pub struct Past {
    state: Arc<State>,
    /// `None` when there is no folder to keep it in.
    history: Option<Arc<History>>,
}

impl Past {
    /// `kept` is the folder that Tamra keeps files for itself in.
    pub fn new(state: Arc<State>, kept: Option<&Path>) -> Self {
        let project = state.project();
        let id = short_hash(&[
            project.dir.as_os_str().as_encoded_bytes(),
            b"\0",
            project.name.as_bytes(),
        ]);
        let history = kept.map(|dir| Arc::new(History::new(dir.join("history").join(id), Limits::default())));
        Self { state, history }
    }

    /// Notes the project as it is before the first change of a turn. `again` is the entry of this
    /// turn, if there is one already. `more` is what the design tools do not tell.
    pub async fn begin(&self, conversation: &str, again: Option<u64>, more: Vec<String>) -> Result<u64, String> {
        let conversation = conversation.to_owned();
        self.with_snapshot(more, move |history, snapshot, gaps| match again {
            Some(id) => history.begin_again(id, snapshot, gaps).map(|()| id),
            None => history.begin(&conversation, snapshot, gaps),
        })
        .await
    }

    /// Notes the project as it is after the turn. `None` if nothing is different.
    pub async fn finish(&self, id: u64, more: Vec<String>) -> Result<Option<Entry>, String> {
        self.with_snapshot(more, move |history, snapshot, gaps| history.finish(id, snapshot, gaps))
            .await
    }

    pub async fn forget(&self, id: u64) {
        let Some(history) = self.history.clone() else { return };
        let forgotten = tokio::task::spawn_blocking(move || history.forget(id)).await;
        if let Ok(Err(error)) = forgotten {
            tracing::warn!(%error, "could not let go of a turn that changed nothing");
        }
    }

    async fn with_snapshot<T: Send + 'static>(
        &self,
        more: Vec<String>,
        work: impl FnOnce(&History, &Snapshot, Vec<String>) -> std::io::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let history = self
            .history
            .clone()
            .ok_or("There is no folder in which Tamra could keep it.")?;
        let project = self.state.project().clone();
        let (unsaved, mut gaps) = self.state.unsaved();
        gaps.extend(more);
        let working = tokio::task::spawn_blocking(move || {
            let kept = project.kept_files(&unsaved, PAPERS);
            gaps.extend(kept.gaps);
            let snapshot = Snapshot::capture(&kept.files).map_err(|e| e.to_string())?;
            work(&history, &snapshot, gaps).map_err(|e| e.to_string())
        });
        working.await.unwrap_or_else(|e| Err(e.to_string()))
    }
}

/// The files that differ between the two states of an entry.
pub fn changed_files(entry: &Entry) -> Vec<String> {
    let (before, after) = (&entry.before.files, entry.after.as_ref().map(|s| &s.files));
    let mut names: Vec<_> = before.keys().chain(after.into_iter().flat_map(|f| f.keys())).collect();
    names.sort();
    names.dedup();
    let differs = |name: &&String| before.get(*name) != after.and_then(|f| f.get(*name));
    names.into_iter().filter(differs).cloned().collect()
}

#[cfg(test)]
impl Past {
    pub fn count(&self) -> usize {
        self.history.as_ref().unwrap().entries().len()
    }

    /// What a file held before and after a turn.
    pub fn held(&self, entry: u64, file: &str) -> [String; 2] {
        let history = self.history.as_ref().unwrap();
        let entry = history.entries().into_iter().find(|e| e.id == entry).unwrap();
        [entry.before, entry.after.unwrap()]
            .map(|state| String::from_utf8(history.content(&state.files[file]).unwrap()).unwrap())
    }
}
