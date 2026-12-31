// SPDX-License-Identifier: GPL-3.0-or-later
//! The choice of the fab that a project is made for, among the profiles of Tamra and of the user.

use std::path::PathBuf;
use std::sync::Arc;

use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use tamra_core::fab::{self, Date, Profile, Profiles};

use crate::bridge;
use crate::host::Host;
use crate::server::{done, refused, Current};

pub fn routes() -> Router<Arc<Host>> {
    Router::new()
        .route("/fabs", get(offered))
        .route("/fab", get(chosen).post(choose))
}

/// Where the user puts own profiles.
fn folder() -> Option<PathBuf> {
    bridge::state_dir().map(|d| d.join("fabs"))
}

/// The profile with this id. Blocks.
pub fn find(id: &str) -> Result<Profile, String> {
    let profiles = Profiles::load(folder().as_deref());
    let found = profiles.get(id).cloned();
    found.ok_or_else(|| format!("There is no fab profile “{id}” any more. Choose another one."))
}

#[derive(Serialize)]
struct Shown {
    #[serde(flatten)]
    profile: Profile,
    /// Its limits were checked so long ago that the fab may have changed them.
    old: bool,
}

impl From<Profile> for Shown {
    fn from(profile: Profile) -> Self {
        let old = profile.is_old(Date::today());
        Self { profile, old }
    }
}

#[derive(Serialize)]
struct Offered {
    profiles: Vec<Shown>,
    problems: Vec<String>,
    /// Where own profiles go.
    folder: Option<PathBuf>,
}

async fn offered() -> Result<Json<Offered>, Response> {
    let reading = tokio::task::spawn_blocking(|| {
        let folder = folder();
        let all = Profiles::load(folder.as_deref());
        Offered {
            profiles: all.shipped.into_iter().chain(all.own).map(Shown::from).collect(),
            problems: all.problems,
            folder,
        }
    });
    reading.await.map(Json).map_err(|e| refused(e.to_string()))
}

/// The copy in the project, which may differ from the profile that is offered now.
async fn chosen(Current(open): Current) -> Result<Json<Option<Shown>>, Response> {
    let reading = tokio::task::spawn_blocking(move || fab::of_project(&open.state.project().dir));
    let kept = reading.await.unwrap_or_else(|e| Err(e.to_string()));
    kept.map(|p| Json(p.map(Shown::from))).map_err(refused)
}

#[derive(Deserialize)]
struct Choice {
    /// None takes the project's copy away.
    id: Option<String>,
}

async fn choose(Current(open): Current, Json(choice): Json<Choice>) -> Response {
    let changing = tokio::task::spawn_blocking(move || {
        let profile = choice.id.as_deref().map(find).transpose()?;
        fab::choose(&open.state.project().dir, profile.as_ref())
    });
    done(changing.await.unwrap_or_else(|e| Err(e.to_string())))
}
