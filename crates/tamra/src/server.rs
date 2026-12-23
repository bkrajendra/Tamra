// SPDX-License-Identifier: GPL-3.0-or-later
//! The browser's side: the embedded web interface and the read-only API behind it.
//!
//! The server listens on loopback, but any page open in the user's browser can send requests there.
//! So the API needs a cookie that only the printed address hands out, and every request must name
//! this server as its host, which stops another site from reaching it through DNS rebinding.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State as Shared};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::Deserialize;

use crate::render::State;

#[derive(RustEmbed)]
#[folder = "../../frontend/dist"]
struct Web;

const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
     connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// For drawings: they come from project files, so nothing in them may run or load.
const DRAWING_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

struct Access {
    port: u16,
    token: String,
}

impl Access {
    /// Cookies are shared between ports, so the name holds this server's.
    fn cookie(&self) -> String {
        format!("tamra_{}", self.port)
    }

    fn host_allowed(&self, headers: &HeaderMap) -> bool {
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        host.is_some_and(|h| h == format!("127.0.0.1:{}", self.port) || h == format!("localhost:{}", self.port))
    }

    fn signed_in(&self, headers: &HeaderMap) -> bool {
        let expected = format!("{}={}", self.cookie(), self.token);
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|c| c.to_str().ok())
            .flat_map(|c| c.split(';'))
            .any(|c| same(c.trim(), &expected))
    }
}

/// Compares without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn new_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn router(state: Arc<State>, port: u16, token: String) -> Router {
    let access = Arc::new(Access { port, token });
    let api = Router::new()
        .route("/project", get(project))
        .route("/assets/{id}", get(asset))
        .with_state(state)
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(access.clone(), require_cookie));
    Router::new()
        .route("/", get(index))
        .with_state(access.clone())
        .nest("/api/v1", api)
        .fallback(get(web))
        .layer(middleware::from_fn_with_state(access, guard))
}

/// Refuses other host names, and sets the headers every response carries.
async fn guard(Shared(access): Shared<Arc<Access>>, request: Request, next: Next) -> Response {
    if !access.host_allowed(request.headers()) {
        return StatusCode::MISDIRECTED_REQUEST.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(PAGE_POLICY));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    response
}

async fn require_cookie(Shared(access): Shared<Arc<Access>>, request: Request, next: Next) -> Response {
    if access.signed_in(request.headers()) {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

#[derive(Deserialize)]
struct Entry {
    token: Option<String>,
}

/// Trades the token in the printed address for the cookie, and drops it from the address bar.
async fn index(Shared(access): Shared<Arc<Access>>, Query(entry): Query<Entry>) -> Response {
    match entry.token {
        Some(token) if same(&token, &access.token) => {
            let cookie = format!("{}={token}; Path=/; HttpOnly; SameSite=Strict", access.cookie());
            ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
        }
        Some(_) => StatusCode::UNAUTHORIZED.into_response(),
        None => embedded("index.html"),
    }
}

async fn web(uri: Uri) -> Response {
    embedded(uri.path().trim_start_matches('/'))
}

fn embedded(path: &str) -> Response {
    match Web::get(path) {
        Some(file) => {
            let kind = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, kind.to_string())], Body::from(file.data)).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn project(Shared(state): Shared<Arc<State>>) -> Response {
    Json(state.view()).into_response()
}

async fn asset(Shared(state): Shared<Arc<State>>, Path(id): Path<String>) -> Response {
    let Some(path) = state.asset(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(&path).await {
        Ok(svg) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CONTENT_SECURITY_POLICY, DRAWING_POLICY),
            ],
            svg,
        )
            .into_response(),
        Err(error) => {
            tracing::warn!(id, %error, "could not read a drawing");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    const PORT: u16 = 4100;
    const HOST: &str = "127.0.0.1:4100";

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer")
    }

    fn state() -> Arc<State> {
        let loaded = tamra_kicad::Project::locate(&fixture()).unwrap().load().unwrap();
        Arc::new(State::new(loaded).unwrap())
    }

    async fn get(state: &Arc<State>, path: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
        let mut request = Request::builder().uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let app = router(state.clone(), PORT, "secret".into());
        let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        (parts.status, parts.headers, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn the_api_needs_the_cookie_and_the_right_host() {
        let s = state();
        let path = "/api/v1/project";
        let cookie = ("cookie", "other=1; tamra_4100=secret");
        assert_eq!(get(&s, path, &[("host", HOST)]).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(
            get(&s, path, &[("host", HOST), ("cookie", "tamra_4100=wrong!")])
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            get(&s, path, &[("host", "evil.example:4100"), cookie]).await.0,
            StatusCode::MISDIRECTED_REQUEST
        );
        let (status, _, body) = get(&s, path, &[("host", HOST), cookie]).await;
        assert_eq!(status, StatusCode::OK);
        let view: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(view["name"], "mixer");
        assert_eq!(view["schematic"]["status"]["state"], "rendering");
    }

    #[tokio::test]
    async fn the_address_hands_out_the_cookie_once_the_token_is_right() {
        let s = state();
        let (status, headers, _) = get(&s, "/?token=secret", &[("host", HOST)]).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers["location"], "/");
        let cookie = headers["set-cookie"].to_str().unwrap();
        assert!(cookie.starts_with("tamra_4100=secret;") && cookie.contains("HttpOnly; SameSite=Strict"));
        assert_eq!(
            get(&s, "/?token=nope", &[("host", HOST)]).await.0,
            StatusCode::UNAUTHORIZED
        );
        let (status, headers, _) = get(&s, "/", &[("host", HOST)]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-security-policy"], PAGE_POLICY);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn draws_the_project_and_leaves_it_untouched() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        // Stands in for kicad-cli: writes the files KiCad would, and refuses to work on the source.
        let script = format!(
            r#"#!/bin/sh
case "$*" in *"{source}"*) echo "given the source project" >&2; exit 9;; esac
while [ $# -gt 0 ]; do
  case "$1" in
    version) echo "Version: 11.0.0-rc1-389-g9ab32ac040, release build"; exit 0;;
    sch) names="mixer mixer-CH1 mixer-CH2";;
    pcb) names="mixer-F_Cu mixer-B_Cu mixer-F_Silkscreen mixer-Edge_Cuts";;
    --output) out="$2";;
  esac
  shift
done
for n in $names; do echo "<svg xmlns='http://www.w3.org/2000/svg'><title>$n</title></svg>" > "$out/$n.svg"; done
"#,
            source = fixture().canonicalize().unwrap().display()
        );
        std::fs::write(&cli, script).unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let contents = || {
            let mut files: Vec<_> = std::fs::read_dir(fixture())
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            files.sort();
            files
                .into_iter()
                .map(|p| (std::fs::read(&p).unwrap(), p))
                .collect::<Vec<_>>()
        };
        let before = contents();

        let s = state();
        crate::render::draw(s.clone(), vec![cli]).await;
        let view = serde_json::to_value(s.view()).unwrap();
        assert_eq!(view["exporter"]["version"], "11.0.0-rc1-389-g9ab32ac040");
        assert_eq!(view["schematic"]["status"]["state"], "ready", "{view}");
        assert_eq!(view["board"]["status"]["state"], "ready", "{view}");
        // KiCad drew no bottom silkscreen here, which must show as missing.
        let layers = view["board"]["items"].as_array().unwrap();
        let of = |id: &str| layers.iter().find(|l| l["id"] == id).unwrap()["asset"].clone();
        assert!(of("F.SilkS").is_string() && of("B.SilkS").is_null());

        let id = view["schematic"]["items"][2]["asset"].as_str().unwrap();
        let headers = [("host", HOST), ("cookie", "tamra_4100=secret")];
        let (status, headers_out, svg) = get(&s, &format!("/api/v1/assets/{id}"), &headers).await;
        assert_eq!(
            (status, headers_out["content-type"].to_str().unwrap()),
            (StatusCode::OK, "image/svg+xml")
        );
        assert_eq!(headers_out["content-security-policy"], DRAWING_POLICY);
        assert!(svg.contains("mixer-CH2"));
        let outside = "/api/v1/assets/..%2F..%2Fetc%2Fpasswd";
        assert_eq!(get(&s, outside, &headers).await.0, StatusCode::NOT_FOUND);
        assert_eq!(before, contents());
    }
}
