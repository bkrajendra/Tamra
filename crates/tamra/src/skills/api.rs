// SPDX-License-Identifier: GPL-3.0-or-later
//! What pages can ask about skills, below `/api/v1/skills`. The cookie was checked before. A page
//! names skills, and never a file to read.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State as Shared};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::offer::{Attached, Wanted};
use super::registry::{Skill, State};
use super::resolver::stage_name;
use super::{Id, Source};
use crate::agent::{refuse, Refusal};
use crate::folders::shown;
use crate::host::Host;
use crate::server::Current;

/// The longest message that skills are chosen for, in bytes. A longer one is cut.
const LONGEST: usize = 64 * 1024;

pub fn routes() -> Router<Arc<Host>> {
    Router::new()
        .route("/", get(list))
        .route("/suggest", post(suggest))
        .route("/folders", post(folders))
        .route("/choose", post(choose))
        .route("/copies/{digest}", get(copy))
        .route("/{source}/{name}", get(texts).post(change))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListView {
    skills: Vec<SkillView>,
    notices: Vec<String>,
    /// What the open project asks for.
    wants: Vec<Id>,
    suggest: bool,
    folders: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillView {
    id: Id,
    state: State,
    reasons: Vec<String>,
    warnings: Vec<String>,
    description: Option<String>,
    version: Option<String>,
    license: Option<String>,
    digest: Option<String>,
    folder: Option<String>,
}

impl From<Skill> for SkillView {
    fn from(skill: Skill) -> Self {
        let folder = skill.folder.as_deref().map(shown);
        let (id, state, reasons) = (skill.id, skill.state, skill.reasons);
        let package = skill.package;
        Self {
            id,
            state,
            reasons,
            folder,
            warnings: package.as_ref().map(|p| p.warnings.clone()).unwrap_or_default(),
            description: package.as_ref().map(|p| p.description.clone()),
            version: package.as_ref().and_then(|p| p.version.clone()),
            license: package.as_ref().and_then(|p| p.license.clone()),
            digest: package.map(|p| p.digest),
        }
    }
}

async fn list(Shared(host): Shared<Arc<Host>>) -> Json<ListView> {
    let found = host.skills().await;
    let settings = host.settings().now().skills;
    Json(ListView {
        skills: found.skills.into_iter().map(SkillView::from).collect(),
        notices: found.notices,
        wants: found.wishes.wants.into_iter().collect(),
        suggest: settings.suggest,
        folders: settings.folders.iter().map(|folder| shown(folder)).collect(),
    })
}

#[derive(Serialize)]
struct Text {
    file: String,
    text: String,
}

fn view(texts: Vec<(String, String)>) -> Json<Vec<Text>> {
    let texts = texts.into_iter().map(|(file, text)| Text { file, text });
    Json(texts.collect())
}

fn known(source: Source, name: String) -> Id {
    Id { source, name }
}

async fn texts(
    Shared(host): Shared<Arc<Host>>,
    Path((source, name)): Path<(Source, String)>,
) -> Result<Json<Vec<Text>>, Refusal> {
    host.skill_texts(known(source, name)).await.map(view)
}

/// The exact text that a turn was given, also when the skill has changed since.
async fn copy(Shared(host): Shared<Arc<Host>>, Path(digest): Path<String>) -> Result<Json<Vec<Text>>, Refusal> {
    host.skill_copy(digest).await.map(view)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Change {
    On(bool),
    /// The text with this digest, of a project's skill. `None` takes it back.
    Allow(Option<String>),
}

async fn change(
    Shared(host): Shared<Arc<Host>>,
    Path((source, name)): Path<(Source, String)>,
    Json(change): Json<Change>,
) -> Result<StatusCode, Refusal> {
    let id = known(source, name);
    match change {
        Change::On(on) => {
            let exists = host.skills().await.get(&id).is_some();
            // One that is gone can still be forgotten.
            if !on && !exists {
                return refuse("not-found", "There is no such skill.");
            }
            keep(&host, |skills| match on {
                true => drop(skills.off.remove(&id)),
                false => drop(skills.off.insert(id)),
            })?;
        }
        Change::Allow(_) if source != Source::Project => {
            return refuse("not-found", "Only the skills of a project have to be allowed.");
        }
        Change::Allow(digest) => host.allow_skill(id.name, digest).await?,
    }
    Ok(StatusCode::NO_CONTENT)
}

fn keep(host: &Host, change: impl FnOnce(&mut crate::settings::Skills)) -> Result<(), Refusal> {
    let kept = host.settings().change_skills(change);
    kept.or_else(|why| refuse("start-failed", why))
}

#[derive(Deserialize)]
struct Suggest {
    on: bool,
}

async fn suggest(Shared(host): Shared<Arc<Host>>, Json(wanted): Json<Suggest>) -> Result<StatusCode, Refusal> {
    keep(&host, |skills| skills.suggest = wanted.on)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Folder {
    path: PathBuf,
    /// Look there from now on, or not any more.
    look: bool,
}

async fn folders(Shared(host): Shared<Arc<Host>>, Json(folder): Json<Folder>) -> Result<StatusCode, Refusal> {
    let Folder { path, look } = folder;
    if look && !(path.is_absolute() && path.is_dir()) {
        return refuse("not-found", format!("There is no folder {}.", shown(&path)));
    }
    keep(&host, |skills| {
        // As the page got it from the list.
        skills.folders.retain(|other| shown(other) != shown(&path));
        if look {
            skills.folders.push(path);
        }
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Draft {
    text: String,
    conversation: Option<String>,
    #[serde(default)]
    skills: Wanted,
}

#[derive(Serialize)]
struct Preview {
    stage: Option<&'static str>,
    /// `None` if there is nothing to offer, or the conversation has all of it.
    attached: Option<Attached>,
    /// All that fit, new or not.
    offered: Vec<Id>,
}

/// What would go with a message, for the user to see before it is sent.
async fn choose(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Json(mut draft): Json<Draft>,
) -> Json<Preview> {
    let end = (0..=LONGEST.min(draft.text.len()))
        .rev()
        .find(|i| draft.text.is_char_boundary(*i));
    draft.text.truncate(end.unwrap_or_default());
    let offer = host.offer(&open, draft.text, draft.skills).await;
    let mut told = draft
        .conversation
        .and_then(|id| host.agents().told(open.state.dir(), &id))
        .unwrap_or_default();
    Json(Preview {
        stage: offer.stage.map(stage_name),
        attached: offer.attach(&mut told),
        offered: offer.choice.offered.into_iter().map(|entry| entry.id).collect(),
    })
}
