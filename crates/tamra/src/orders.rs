// SPDX-License-Identifier: GPL-3.0-or-later
//! What the user sent to a fab: the files and the design that they were made from, kept under a
//! name. It tells months later what was ordered, and what has changed since. Tamra sends nothing.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as Named, Query};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tamra_core::history::{Entry, History, Limits};
use tokio::sync::Mutex;

use crate::agent::compared::{Compared, Drawings, Files, Lists};
use crate::agent::past::{kept_in, look};
use crate::agent::Refusal;
use crate::host::{Host, Open};
use crate::render::State;
use crate::server::{drawing, Current};

const LONGEST_NAME: usize = 200;
/// The folder with the manufacturing files.
const FAB: &str = "fab/";

pub struct Orders {
    state: Arc<State>,
    /// `None` when there is no folder to keep it in. Nothing in it goes by itself.
    kept: Option<Arc<History>>,
    /// What was compared last: the order, and the state of the design.
    compared: Mutex<Option<(u64, String, Arc<Compared>)>>,
}

#[derive(Debug, Serialize)]
pub struct Order {
    id: u64,
    /// In milliseconds since 1970.
    at: u64,
    name: String,
    /// The manufacturing files.
    files: Vec<String>,
}

impl From<Entry> for Order {
    fn from(entry: Entry) -> Self {
        let files = entry.before.files.into_keys().filter(|f| f.starts_with(FAB));
        Self {
            id: entry.id,
            at: entry.at,
            files: files.collect(),
            name: entry.conversation,
        }
    }
}

impl Orders {
    /// `kept` is the folder that Tamra keeps files for itself in.
    pub fn new(state: Arc<State>, kept: Option<&Path>) -> Self {
        let limits = Limits {
            entries: usize::MAX,
            bytes: u64::MAX,
        };
        let dir = kept.map(|dir| kept_in(state.project(), dir, "orders"));
        Self {
            kept: dir.map(|dir| Arc::new(History::new(dir, limits))),
            state,
            compared: Mutex::default(),
        }
    }

    async fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&History) -> std::io::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let kept = self
            .kept
            .clone()
            .ok_or("There is no folder in which Tamra could keep it.")?;
        let working = tokio::task::spawn_blocking(move || work(&kept));
        working.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    }

    /// The newest first.
    pub async fn list(&self) -> Vec<Order> {
        let entries = self.with(|kept| Ok(kept.entries())).await.unwrap_or_default();
        entries.into_iter().rev().map(Order::from).collect()
    }

    /// Keeps the design as it is saved, with `files` of its `fab` folder.
    pub async fn add(&self, name: String, files: Vec<String>) -> Result<u64, String> {
        let project = self.state.project().clone();
        self.with(move |kept| {
            let files: Vec<_> = files.iter().map(|f| format!("{FAB}{f}")).collect();
            let files: Vec<_> = files.iter().map(String::as_str).collect();
            kept.begin(&name, &look(&project, &Default::default(), &files)?)
        })
        .await
    }

    pub async fn forget(&self, id: u64) -> Result<(), String> {
        // The next order can get the same number.
        let mut last = self.compared.lock().await;
        *last = None;
        self.with(move |kept| kept.forget(id)).await
    }

    /// One of the manufacturing files, as it was.
    pub async fn file(&self, id: u64, file: String) -> Result<Option<Vec<u8>>, String> {
        self.with(move |kept| {
            let order = kept.entries().into_iter().find(|e| e.id == id);
            let hash = order.and_then(|o| o.before.files.get(&file).filter(|_| file.starts_with(FAB)).cloned());
            hash.map(|hash| kept.content(&hash)).transpose()
        })
        .await
    }

    /// The design that was sent beside the one that is saved now.
    async fn compared(&self, id: u64) -> Result<Option<Arc<Compared>>, String> {
        let mut last = self.compared.lock().await;
        let project = self.state.project().clone();
        let name = project.name.clone();
        let read = self.with(move |kept| {
            let Some(order) = kept.entries().into_iter().find(|e| e.id == id) else {
                return Ok(None);
            };
            let now = look(&project, &Default::default(), &[])?.snapshot;
            let design = order.before.files.iter().filter(|(f, _)| !f.starts_with(FAB));
            let sent: Files = design
                .map(|(f, hash)| Ok((f.clone(), kept.content(hash)?)))
                .collect::<std::io::Result<_>>()?;
            let mut files = BTreeMap::new();
            for (path, _) in now.files() {
                let parts: Vec<_> = path.iter().map(|p| p.to_string_lossy()).collect();
                files.insert(parts.join("/"), std::fs::read(now.dir().join(path))?);
            }
            Ok(Some((now.hash_of_all(), [sent, files])))
        });
        let Some((state, files)) = read.await? else {
            return Ok(None);
        };
        if let Some((_, _, compared)) = last.as_ref().filter(|(order, of, _)| *order == id && *of == state) {
            return Ok(Some(compared.clone()));
        }
        let compared = Arc::new(Compared::new(&name, files, self.state.kicad()).await?);
        *last = Some((id, state, compared.clone()));
        Ok(Some(compared))
    }

    async fn drawings(&self, id: u64) -> Result<Option<Drawings>, String> {
        let install = self
            .state
            .kicad()
            .ok_or("KiCad is needed for the drawings, and was not found.")?;
        match self.compared(id).await? {
            Some(compared) => Ok(Some(compared.drawings(install).await)),
            None => Ok(None),
        }
    }

    /// One of the drawings of what was compared last.
    async fn asset(&self, id: u64, asset: &str) -> Option<std::io::Result<Vec<u8>>> {
        let compared = {
            let last = self.compared.lock().await;
            last.as_ref().filter(|(order, ..)| *order == id)?.2.clone()
        };
        compared.asset(asset).await
    }
}

pub fn routes() -> Router<Arc<Host>> {
    Router::new()
        .route("/", get(list).post(add))
        .route("/{id}", delete(forget))
        .route("/{id}/file", get(file))
        .route("/{id}/changes", get(changes))
        .route("/{id}/drawings", get(drawings))
        .route("/{id}/assets/{asset}", get(asset))
}

fn refusal(code: &'static str, error: impl Into<String>) -> Refusal {
    Refusal {
        code,
        error: error.into(),
    }
}

fn there<T>(found: Result<Option<T>, String>) -> Result<T, Refusal> {
    found
        .map_err(|why| refusal("start-failed", why))?
        .ok_or_else(|| refusal("not-found", "Tamra does not keep this."))
}

async fn list(Current(open): Current) -> Json<Vec<Order>> {
    Json(open.orders.list().await)
}

#[derive(Deserialize)]
struct Sent {
    name: String,
}

async fn add(Current(open): Current, Json(sent): Json<Sent>) -> Result<StatusCode, Refusal> {
    let name = sent.name.trim().to_owned();
    if name.is_empty() || name.len() > LONGEST_NAME {
        return Err(refusal("limit-reached", "The name is empty or too long."));
    }
    // Goes on when the page that asked is gone.
    let adding = tokio::spawn(async move {
        let files = package(&open).await?;
        let failed = |why| refusal("start-failed", why);
        let id = open.orders.add(name, files).await.map_err(failed)?;
        // What was kept is what was looked at only if it still fits.
        if let Err(changed) = package(&open).await {
            open.orders.forget(id).await.map_err(failed)?;
            return Err(changed);
        }
        Ok(StatusCode::CREATED)
    });
    adding
        .await
        .unwrap_or_else(|e| Err(refusal("start-failed", e.to_string())))
}

/// The manufacturing files, if they belong to the design as it is saved.
async fn package(open: &Open) -> Result<Vec<String>, Refusal> {
    let flow = open.flow.clone();
    let package = tokio::task::spawn_blocking(move || flow.package()).await;
    let files = package.unwrap_or_else(|e| Err(e.to_string()));
    files.map_err(|why| refusal("outdated", why))
}

async fn forget(Current(open): Current, Named(id): Named<u64>) -> Result<StatusCode, Refusal> {
    let forgotten = open.orders.forget(id).await;
    forgotten.map_err(|why| refusal("start-failed", why))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Wanted {
    path: String,
}

async fn file(
    Current(open): Current,
    Named(id): Named<u64>,
    Query(wanted): Query<Wanted>,
) -> Result<Response, Refusal> {
    let content = there(open.orders.file(id, wanted.path).await)?;
    // To be kept and not shown, whatever is in it.
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (header::CONTENT_DISPOSITION, "attachment"),
    ];
    Ok((headers, content).into_response())
}

async fn changes(Current(open): Current, Named(id): Named<u64>) -> Result<Json<Lists>, Refusal> {
    Ok(Json(there(open.orders.compared(id).await)?.lists().clone()))
}

async fn drawings(Current(open): Current, Named(id): Named<u64>) -> Result<Json<Drawings>, Refusal> {
    Ok(Json(there(open.orders.drawings(id).await)?))
}

async fn asset(Current(open): Current, Named((id, asset)): Named<(u64, String)>) -> Response {
    drawing(&asset, open.orders.asset(id, &asset).await)
}
