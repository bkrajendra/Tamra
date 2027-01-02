// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps what the open project held before and after each turn, outside of the project.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tamra_core::back::{active, differing, BackError, Recovered, Went};
use tamra_core::history::{Entry, History, Limits, Seen};
use tamra_core::Snapshot;
use tamra_kicad::{Project, Unsaved};
use tokio::sync::Mutex;

use super::compared::{files_of, Compared, Drawings};
use super::findings::Names;
use crate::datasheets;
use crate::flow::BRING_UP;
use crate::render::{short_hash, State};

/// The files that make up the state of the design that a review is about.
pub const DESIGN: &[&str] = &["kicad_sch", "kicad_pcb", "kicad_pro", "kicad_dru"];

/// Besides the files that KiCad knows.
const PAPERS: &[&str] = &[
    "docs/brief.md",
    "docs/parts.md",
    "docs/preferences.md",
    "docs/decisions.md",
    BRING_UP,
    ".tamra/fab.json",
];

pub struct Past {
    state: Arc<State>,
    /// `None` when there is no folder to keep it in.
    history: Option<Arc<History>>,
    /// The entry that was looked at last.
    compared: Mutex<Option<(u64, Arc<Compared>)>>,
}

impl Past {
    /// `kept` is the folder that Tamra keeps files for itself in.
    pub fn new(state: Arc<State>, kept: Option<&Path>) -> Self {
        let history = history_of(state.project(), kept).map(Arc::new);
        Self {
            state,
            history,
            compared: Mutex::default(),
        }
    }

    /// Notes the project as it is before the first change of a turn. `again` is the entry of this
    /// turn, if there is one already. `more` is what the design tools do not tell.
    pub async fn begin(&self, conversation: &str, again: Option<u64>, more: Vec<String>) -> Result<u64, String> {
        let conversation = conversation.to_owned();
        self.with_seen(more, move |history, seen| match again {
            Some(id) => history.begin_again(id, seen).map(|()| id),
            None => history.begin(&conversation, seen),
        })
        .await
    }

    /// Notes the project as it is after the turn. `None` if nothing is different.
    pub async fn finish(&self, id: u64, more: Vec<String>) -> Result<Option<Entry>, String> {
        self.with_seen(more, move |history, seen| history.finish(id, seen))
            .await
    }

    pub async fn forget(&self, id: u64) {
        let Some(history) = self.history.clone() else { return };
        let forgotten = tokio::task::spawn_blocking(move || history.forget(id)).await;
        if let Ok(Err(error)) = forgotten {
            tracing::warn!(%error, "could not let go of a turn that changed nothing");
        }
    }

    async fn with_seen<T: Send + 'static>(
        &self,
        more: Vec<String>,
        work: impl FnOnce(&History, &Seen) -> io::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let history = self.history.clone().ok_or(NOWHERE)?;
        let project = self.state.project().clone();
        let (unsaved, gaps) = self.state.unsaved();
        let working = tokio::task::spawn_blocking(move || {
            let mut seen = look(&project, &unsaved, &[])?;
            seen.gaps.extend(gaps.into_iter().chain(more));
            work(&history, &seen)
        });
        let worked = working.await.map_err(|e| e.to_string())?;
        worked.map_err(|e| e.to_string())
    }

    /// A copy of the design as it is saved, with its papers, and what is missing in it.
    pub async fn copy(&self) -> Result<(Snapshot, Vec<String>), String> {
        let project = self.state.project().clone();
        let copying = tokio::task::spawn_blocking(move || {
            let (sheets, gap) = match datasheets::files(&project.dir) {
                Ok(sheets) => (sheets, None),
                Err(e) => (vec![], Some(format!("the datasheets ({e})"))),
            };
            let sheets: Vec<&str> = sheets.iter().map(String::as_str).collect();
            let mut seen = look(&project, &Unsaved::default(), &sheets)?;
            seen.gaps.extend(gap);
            Ok::<_, io::Error>(seen)
        });
        let seen = copying.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        Ok((seen.snapshot, seen.gaps))
    }

    /// Names the state of the design, as it is saved.
    pub async fn design(&self) -> Result<String, String> {
        Ok(self.copy().await?.0.hash(DESIGN))
    }

    /// The names of the parts, pins and nets in a copy of the project.
    pub async fn names(&self, copy: &Path) -> Result<Names, String> {
        let project = Project {
            dir: copy.canonicalize().map_err(|e| e.to_string())?,
            name: self.state.project().name.clone(),
        };
        let (_, loaded) = State::of_the_past(project, self.state.kicad()).await?;
        Ok(Names::of(&loaded))
    }

    /// Puts the files back to what they were before an entry. Nothing may work on the project.
    pub async fn go_back(&self, id: u64, anyway: bool) -> Result<Went, BackError> {
        let history = self.history.clone().ok_or(BackError::Gone)?;
        let project = self.state.project().clone();
        let working = tokio::task::spawn_blocking(move || {
            let look = || look(&project, &Unsaved::default(), &[]);
            history.go_back(id, &project.dir, &look, anyway)
        });
        working.await.unwrap_or_else(|e| Err(io::Error::other(e).into()))
    }

    /// Finishes a way back that a crash cut short. Has to come before the project is read. Blocks.
    pub fn recover(project: &Project, kept: Option<&Path>) -> Option<Recovered> {
        let history = history_of(project, kept)?;
        let recovered = history.recover(&project.dir, &|| look(project, &Unsaved::default(), &[]));
        recovered.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not finish going back");
            None
        })
    }

    /// Lets go of everything. No turn may run.
    pub async fn clear(&self) -> Result<(), String> {
        let Some(history) = self.history.clone() else {
            return Ok(());
        };
        *self.compared.lock().await = None;
        let clearing = tokio::task::spawn_blocking(move || history.clear());
        let cleared = clearing.await.map_err(|e| e.to_string())?;
        cleared.map_err(|e| e.to_string())
    }

    /// The project before and after an entry. `None` if there is no such entry, or its turn still runs.
    pub async fn compared(&self, id: u64) -> Result<Option<Arc<Compared>>, String> {
        let Some(history) = self.history.clone() else {
            return Ok(None);
        };
        // Held meanwhile, so that a second question waits for the same answer.
        let mut last = self.compared.lock().await;
        if let Some((_, compared)) = last.as_ref().filter(|(known, _)| *known == id) {
            return Ok(Some(compared.clone()));
        }
        let reading = tokio::task::spawn_blocking(move || {
            let entry = history.entries().into_iter().find(|e| e.id == id);
            entry.map_or(Ok(None), |e| files_of(&e, |hash| history.content(hash)))
        });
        let files = reading.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let Some(files) = files else { return Ok(None) };
        let name = &self.state.project().name;
        let compared = Arc::new(Compared::new(name, files, self.state.kicad()).await?);
        *last = Some((id, compared.clone()));
        Ok(Some(compared))
    }

    /// Has KiCad draw the project before and after an entry.
    pub async fn drawings(&self, id: u64) -> Result<Option<Drawings>, String> {
        let install = self
            .state
            .kicad()
            .ok_or("KiCad is needed for the drawings, and was not found.")?;
        match self.compared(id).await? {
            Some(compared) => Ok(Some(compared.drawings(install).await)),
            None => Ok(None),
        }
    }

    /// One of the drawings of the entry that was looked at last.
    pub async fn asset(&self, id: u64, asset: &str) -> Option<io::Result<Vec<u8>>> {
        let compared = {
            let last = self.compared.lock().await;
            last.as_ref().filter(|(known, _)| *known == id)?.1.clone()
        };
        compared.asset(asset).await
    }

    /// What there is to go back to.
    pub async fn view(&self) -> PastView {
        let Some(history) = self.history.clone() else {
            return PastView::default();
        };
        let reading = tokio::task::spawn_blocking(move || {
            let entries = history.entries();
            let active = active(&entries);
            let view = |entry: Entry| EntryView {
                active: active.contains(&entry.id),
                files: changed_files(&entry),
                id: entry.id,
                at: entry.at,
                conversation: entry.conversation,
                takes_back: entry.takes_back,
            };
            PastView {
                entries: entries.into_iter().map(view).collect(),
                bytes: history.size(),
            }
        });
        reading.await.unwrap_or_default()
    }
}

const NOWHERE: &str = "There is no folder in which Tamra could keep it.";

/// The project's history, for a page.
#[derive(Debug, Default, Serialize)]
pub struct PastView {
    /// The oldest first.
    entries: Vec<EntryView>,
    bytes: u64,
}

/// An entry of the project's history, for a page.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryView {
    id: u64,
    at: u64,
    conversation: String,
    files: Vec<String>,
    /// It was not taken back.
    active: bool,
    /// Not empty if the user went back with it. Going back to before it is "redo".
    takes_back: Vec<u64>,
}

/// The folder of a project in one of those that Tamra keeps for itself.
pub fn kept_in(project: &Project, kept: &Path, what: &str) -> PathBuf {
    let id = short_hash(&[
        project.dir.as_os_str().as_encoded_bytes(),
        b"\0",
        project.name.as_bytes(),
    ]);
    kept.join(what).join(id)
}

fn history_of(project: &Project, kept: Option<&Path>) -> Option<History> {
    kept.map(|dir| History::new(kept_in(project, dir, "history"), Limits::default()))
}

/// Copies the project, with its papers and the files that are named in `also`.
pub fn look(project: &Project, unsaved: &Unsaved, also: &[&str]) -> io::Result<Seen> {
    let kept = project.kept_files(unsaved, &[PAPERS, also].concat());
    Ok(Seen {
        snapshot: Snapshot::capture(&kept.files).map_err(io::Error::other)?,
        gaps: kept.gaps,
        others: kept.others,
    })
}

/// The files that differ between the two states of an entry.
pub fn changed_files(entry: &Entry) -> Vec<String> {
    entry
        .after
        .as_ref()
        .map_or_else(Vec::new, |after| differing(&entry.before, after))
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
