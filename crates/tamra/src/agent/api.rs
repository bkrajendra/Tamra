// SPDX-License-Identifier: GPL-3.0-or-later
//! What pages can ask of the agents, below `/api/v1/agent`. The cookie was checked before.

use std::collections::VecDeque;
use std::sync::Arc;

use axum::extract::{Path, Query, State as Shared};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::compared::{Drawings, Lists};
use super::manager::{refuse, Change, ConversationView, Prompt, ProviderView, Refusal};
use super::past::PastView;
use super::store::Log;
use super::{Access, Answer, Model};
use crate::host::Host;
use crate::server::{drawing, Current};
use crate::skills::offer;

/// The longest prompt, in bytes.
const LONGEST_PROMPT: usize = 256 * 1024;
const LONGEST_NAME: usize = 200;
/// Why a finding is no problem, in bytes.
const LONGEST_REASON: usize = 2000;

pub fn routes() -> Router<Arc<Host>> {
    Router::new()
        .route("/providers", get(providers))
        .route("/providers/{id}/sign-in", post(sign_in))
        .route("/providers/{id}/models", get(models))
        .route("/conversations", get(list).post(create))
        .route("/conversations/{id}", delete(remove).patch(change))
        .route("/conversations/{id}/prompts", post(prompt))
        .route("/conversations/{id}/interrupt", post(interrupt))
        .route("/conversations/{id}/approvals/{request}", post(answer))
        .route("/conversations/{id}/events", get(events))
        .route("/reviews", get(reviews).post(review))
        .route("/reviews/{id}/findings/{finding}", put(judge))
        .route("/history", get(history).delete(clear_history))
        .route("/history/{id}/back", post(go_back))
        .route("/history/{id}/changes", get(changes))
        .route("/history/{id}/drawings", get(drawings))
        .route("/history/{id}/assets/{asset}", get(past_asset))
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let status = match self.code {
            "not-found" => StatusCode::NOT_FOUND,
            "start-failed" | "limit-reached" => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::CONFLICT,
        };
        (status, Json(self)).into_response()
    }
}

async fn providers(Shared(host): Shared<Arc<Host>>) -> Json<Vec<ProviderView>> {
    Json(host.agents().providers().await)
}

async fn sign_in(Shared(host): Shared<Arc<Host>>, Path(id): Path<String>) -> Result<StatusCode, Refusal> {
    host.agents().sign_in(&id)?;
    Ok(StatusCode::ACCEPTED)
}

async fn models(Shared(host): Shared<Arc<Host>>, Path(id): Path<String>) -> Result<Json<Vec<Model>>, Refusal> {
    Ok(Json(host.agents().models(&id).await?))
}

async fn list(Shared(host): Shared<Arc<Host>>, Current(open): Current) -> Json<Vec<ConversationView>> {
    Json(host.agents().list(open.state.dir()))
}

#[derive(Deserialize)]
struct Wanted {
    provider: String,
    #[serde(default)]
    access: Access,
    model: Option<String>,
}

async fn create(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Json(wanted): Json<Wanted>,
) -> Result<Response, Refusal> {
    check_model(wanted.model.as_deref())?;
    let made = host
        .agents()
        .create(open.state.dir(), &wanted.provider, wanted.access, wanted.model)?;
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

fn check_model(model: Option<&str>) -> Result<(), Refusal> {
    // It becomes an argument, so it must not look like an option.
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.:/[]@".contains(c);
    match model {
        Some(m) if m.starts_with('-') || m.is_empty() || m.len() > LONGEST_NAME || !m.chars().all(fits) => {
            Err(Refusal {
                code: "start-failed",
                error: "This is no name of a model.".to_owned(),
            })
        }
        _ => Ok(()),
    }
}

fn check_update(host: &Host) -> Result<(), Refusal> {
    match host.updates().is_working() {
        true => refuse("turn-running", "Tamra is being updated. Ask again in a moment."),
        false => Ok(()),
    }
}

/// Gives a conversation another access level or model, also while it runs.
async fn change(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<String>,
    Json(change): Json<Change>,
) -> Result<Json<ConversationView>, Refusal> {
    check_model(change.model.as_deref())?;
    whole(async move { host.agents().change(open.state.dir(), &id, change).await })
        .await
        .map(Json)
}

/// Whether the user agreed to lose what is not saved.
#[derive(Deserialize)]
struct Losing {
    #[serde(default)]
    discard: bool,
}

async fn remove(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<String>,
    Query(losing): Query<Losing>,
) -> Result<StatusCode, Refusal> {
    whole(async move { host.agents().delete(open.state.dir(), &id, losing.discard).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Asked {
    id: String,
    text: String,
    #[serde(default)]
    skills: offer::Wanted,
    /// Go on without skills that were asked for and cannot be had.
    #[serde(default)]
    anyway: bool,
}

async fn prompt(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<String>,
    Query(losing): Query<Losing>,
    Json(asked): Json<Asked>,
) -> Result<StatusCode, Refusal> {
    if asked.text.len() > LONGEST_PROMPT || asked.text.trim().is_empty() || asked.id.len() > LONGEST_NAME {
        return Err(Refusal {
            code: "limit-reached",
            error: "The prompt is empty or too long.".to_owned(),
        });
    }
    check_update(&host)?;
    whole(async move {
        let prompt = Prompt {
            skills: Arc::new(host.offer(&open, asked.text.clone(), asked.skills).await),
            id: asked.id,
            text: asked.text,
            anyway: asked.anyway,
        };
        let servers = host.tools().servers();
        let project = open.state.dir();
        host.agents()
            .prompt(project, &id, prompt, servers, open.past.clone(), losing.discard)
            .await
    })
    .await?;
    Ok(StatusCode::ACCEPTED)
}

async fn interrupt(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<String>,
) -> Result<StatusCode, Refusal> {
    host.agents().interrupt(open.state.dir(), &id).await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct Given {
    allow: bool,
    /// For the agent, when it is not allowed.
    reason: Option<String>,
}

async fn answer(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path((id, request)): Path<(String, String)>,
    Json(given): Json<Given>,
) -> Result<StatusCode, Refusal> {
    let reason = given
        .reason
        .filter(|r| !r.trim().is_empty() && r.len() <= LONGEST_PROMPT);
    let answer = if given.allow {
        Answer::Allow
    } else {
        Answer::Deny(reason.unwrap_or("The user did not allow this.".to_owned()))
    };
    host.agents().answer(open.state.dir(), &id, request, answer).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct ReviewView {
    #[serde(flatten)]
    review: ConversationView,
    /// The design is not what was reviewed any more. Also when that is not known.
    outdated: bool,
}

async fn reviews(Shared(host): Shared<Arc<Host>>, Current(open): Current) -> Json<Vec<ReviewView>> {
    let reviews = host.agents().reviews(open.state.dir());
    if reviews.is_empty() {
        return Json(vec![]);
    }
    let design = open.past.design().await.ok();
    let view = |review: ConversationView| ReviewView {
        outdated: design.is_none() || review.conversation.reviewed != design,
        review,
    };
    Json(reviews.into_iter().map(view).collect())
}

#[derive(Deserialize)]
struct Judgement {
    /// Why the finding is no problem. Without one it may be one after all.
    reason: Option<String>,
}

async fn judge(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path((id, finding)): Path<(String, usize)>,
    Json(Judgement { reason }): Json<Judgement>,
) -> Result<StatusCode, Refusal> {
    let reason = reason.map(|r| r.trim().to_owned());
    if reason
        .as_ref()
        .is_some_and(|r| r.is_empty() || r.len() > LONGEST_REASON)
    {
        return Err(Refusal {
            code: "limit-reached",
            error: "The reason is empty or too long.".to_owned(),
        });
    }
    whole(async move { host.agents().judge(open.state.dir(), &id, finding, reason) }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Reviewer {
    provider: String,
    model: Option<String>,
}

/// Starts a review. It is followed, stopped and deleted like a conversation.
async fn review(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Json(reviewer): Json<Reviewer>,
) -> Result<Response, Refusal> {
    check_model(reviewer.model.as_deref())?;
    check_update(&host)?;
    let made = whole(async move { host.review(open, &reviewer.provider, reviewer.model).await }).await?;
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

/// What there is to go back to.
async fn history(Current(open): Current) -> Json<PastView> {
    Json(open.past.view().await)
}

async fn clear_history(Shared(host): Shared<Arc<Host>>, Current(open): Current) -> Result<StatusCode, Refusal> {
    whole(async move { host.clear_history(open).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What the user agreed to lose.
#[derive(Deserialize)]
struct Agreed {
    /// Changes of the agent that are not saved.
    #[serde(default)]
    discard: bool,
    /// Go back although files have changed since the last turn.
    #[serde(default)]
    anyway: bool,
}

async fn go_back(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<u64>,
    Json(agreed): Json<Agreed>,
) -> Result<StatusCode, Refusal> {
    whole(async move { host.go_back(open, id, agreed.discard, agreed.anyway).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn changes(Current(open): Current, Path(id): Path<u64>) -> Result<Json<Lists>, Refusal> {
    let compared = open.past.compared(id).await;
    Ok(Json(there(compared)?.lists().clone()))
}

async fn drawings(Current(open): Current, Path(id): Path<u64>) -> Result<Json<Drawings>, Refusal> {
    Ok(Json(there(open.past.drawings(id).await)?))
}

async fn past_asset(Current(open): Current, Path((id, asset)): Path<(u64, String)>) -> Response {
    drawing(&asset, open.past.asset(id, &asset).await)
}

fn there<T>(found: Result<Option<T>, String>) -> Result<T, Refusal> {
    let refusal = |code, error: String| Refusal { code, error };
    found
        .map_err(|why| refusal("start-failed", why))?
        .ok_or_else(|| refusal("not-found", "Tamra does not keep this change any more.".into()))
}

/// Goes on when the page that asked is gone, so that nothing is left half done.
async fn whole<T: Send + 'static>(
    work: impl std::future::Future<Output = Result<T, Refusal>> + Send + 'static,
) -> Result<T, Refusal> {
    tokio::spawn(work).await.unwrap_or_else(|e| {
        Err(Refusal {
            code: "start-failed",
            error: e.to_string(),
        })
    })
}

#[derive(Deserialize)]
struct From {
    /// The sequence number of the last event that the page has.
    #[serde(default)]
    after: u64,
}

/// What happened in a conversation, then what happens, as server-sent events.
async fn events(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Path(id): Path<String>,
    Query(from): Query<From>,
) -> Result<Response, Refusal> {
    let reading = move || host.agents().log(open.state.dir(), &id);
    let log = tokio::task::spawn_blocking(reading).await.map_err(|e| Refusal {
        code: "start-failed",
        error: e.to_string(),
    })??;
    Ok(Sse::new(follow(log, from.after))
        .keep_alive(KeepAlive::default())
        .into_response())
}

fn follow(log: Arc<Log>, after: u64) -> impl futures_util::Stream<Item = Result<SseEvent, axum::Error>> {
    let mut changes = log.changes();
    changes.mark_changed();
    let state = (log, changes, after, VecDeque::new());
    futures_util::stream::unfold(state, |(log, mut changes, mut after, mut ready)| async move {
        while ready.is_empty() {
            changes.changed().await.ok()?;
            let missed = log.after(after)?;
            if missed.reset {
                ready.push_back(SseEvent::default().json_data(json!({ "type": "reset" })));
            }
            after = missed.events.last().map_or(after, |e| e.sequence);
            ready.extend(missed.events.iter().map(|e| SseEvent::default().json_data(&**e)));
        }
        let event = ready.pop_front()?;
        Some((event, (log, changes, after, ready)))
    })
}
