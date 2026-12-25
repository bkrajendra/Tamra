// SPDX-License-Identifier: GPL-3.0-or-later
//! Where design tools such as `kicad-ai-mcp` report their changes. docs/bridge.md is the contract.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Request, State as Shared};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use serde_json::json;
use tamra_core::bridge::{Attach, Detach, Event, ProjectRef, Registration, PROTOCOL};
use tamra_kicad::Project;

use crate::host::{Host, Open};
use crate::live::Accepted;
use crate::server::{new_token, same};

const BODY_LIMIT: usize = 64 * 1024 * 1024;
/// How long to wait for another Tamra's port to answer before taking its file for a leftover.
const PROBE: Duration = Duration::from_millis(300);

/// This Tamra's file in the registration folder, removed when dropped.
#[derive(Debug)]
pub struct Registered {
    file: PathBuf,
}

impl Drop for Registered {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// What a request must know to use the bridge.
#[derive(Debug, Clone)]
pub struct Bridge {
    pub instance_id: String,
    pub credential: String,
}

impl Bridge {
    pub fn new() -> Result<Self, getrandom::Error> {
        Ok(Self {
            instance_id: new_token()?,
            credential: new_token()?,
        })
    }

    /// Lets the user's design tools find this Tamra, and removes what crashed ones left. Blocks.
    pub fn register(&self, dir: &Path, port: u16, project: &Project) -> std::io::Result<Registered> {
        create_private_dir(dir)?;
        remove_leftovers(dir);
        let registration = Registration {
            protocol: PROTOCOL.into(),
            instance_id: self.instance_id.clone(),
            port,
            credential: self.credential.clone(),
            project: ProjectRef {
                dir: project.dir.clone(),
                name: project.name.clone(),
            },
        };
        // Named .json only once it is complete, so nobody reads half of it.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut file, &registration)?;
        file.flush()?;
        let path = dir.join(format!("{}.json", self.instance_id));
        file.persist(&path)?;
        Ok(Registered { file: path })
    }
}

/// Where Tamra keeps files for itself. `None` when the system names no folder for the user.
pub fn state_dir() -> Option<PathBuf> {
    let (base, rest) = if cfg!(windows) {
        ("LOCALAPPDATA", "Tamra")
    } else {
        ("HOME", ".local/state/tamra")
    };
    std::env::var_os(base).map(|b| PathBuf::from(b).join(rest))
}

pub fn registration_dir() -> Option<PathBuf> {
    let chosen = std::env::var_os("TAMRA_VIEWERS_DIR").map(PathBuf::from);
    chosen.or_else(|| state_dir().map(|d| d.join("viewers")))
}

pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn remove_leftovers(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(other) = std::fs::read(&path)
            .ok()
            .and_then(|t| serde_json::from_slice::<Registration>(&t).ok())
        else {
            continue;
        };
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, other.port));
        if TcpStream::connect_timeout(&address, PROBE).is_err() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn routes(host: Arc<Host>) -> Router {
    Router::new()
        .route("/attach", post(attach))
        .route("/events", post(events))
        .route("/detach", post(detach))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(host, authorize))
}

/// Lets in who knows the open project's credential, and hands on that project.
async fn authorize(Shared(host): Shared<Arc<Host>>, mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let given = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok());
    let known = |open: &Arc<Open>| given.is_some_and(|g| same(g, &format!("Bearer {}", open.bridge.credential)));
    let Some(open) = host.current().filter(known) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    request.extensions_mut().insert(open);
    next.run(request).await
}

/// Refuses other versions of the protocol.
fn check_protocol(theirs: &str) -> Result<(), Response> {
    if theirs == PROTOCOL {
        return Ok(());
    }
    let body = json!({ "error": "unsupported protocol", "protocol": PROTOCOL });
    Err((StatusCode::CONFLICT, Json(body)).into_response())
}

async fn attach(Extension(open): Extension<Arc<Open>>, Json(request): Json<Attach>) -> Result<Response, Response> {
    check_protocol(&request.protocol)?;
    let (acknowledged, new) = open.state.with_live(|live| {
        let (acknowledged, new) = live.attach(&request, Instant::now());
        ((acknowledged, new), new)
    });
    if new {
        tracing::info!(
            client = request.client.name,
            version = request.client.version,
            "attached"
        );
    }
    let body = json!({ "instanceId": open.bridge.instance_id, "acknowledged": acknowledged });
    Ok(Json(body).into_response())
}

async fn events(Extension(open): Extension<Arc<Open>>, Json(event): Json<Event>) -> Result<Response, Response> {
    check_protocol(&event.protocol)?;
    let answer = open.state.with_live(|live| {
        let answer = live.accept(event, Instant::now());
        let new = matches!(answer, Some((_, Accepted::New)));
        (answer, new)
    });
    match answer {
        Some((acknowledged, _)) => Ok(Json(json!({ "acknowledged": acknowledged })).into_response()),
        None => Err((StatusCode::NOT_FOUND, Json(json!({ "error": "attach first" }))).into_response()),
    }
}

async fn detach(Extension(open): Extension<Arc<Open>>, Json(request): Json<Detach>) -> Response {
    open.state.with_live(|live| ((), live.detach(&request.publisher_id)));
    Json(json!({})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_privately_and_removes_leftovers() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("viewers");
        let project = Project {
            dir: "/p".into(),
            name: "mixer".into(),
        };
        let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let live = taken.local_addr().unwrap().port();
        let gone = {
            let l = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            l.local_addr().unwrap().port()
        };
        let crashed = Bridge::new().unwrap().register(&dir, gone, &project).unwrap();
        let running = Bridge::new().unwrap().register(&dir, live, &project).unwrap();
        assert!(!crashed.file.exists() && running.file.exists());

        let bridge = Bridge::new().unwrap();
        let ours = bridge.register(&dir, live, &project).unwrap();
        let read: Registration = serde_json::from_slice(&std::fs::read(&ours.file).unwrap()).unwrap();
        assert_eq!((read.credential, read.port), (bridge.credential, live));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&dir), mode(&ours.file)), (0o700, 0o600));
        }
        let path = ours.file.clone();
        drop(ours);
        assert!(!path.exists() && running.file.exists());
    }
}
