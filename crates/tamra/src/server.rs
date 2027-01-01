// SPDX-License-Identifier: GPL-3.0-or-later
//! The browser's side: the embedded web interface and the API behind it. A design is only changed by an
//! agent, see `agent`. The page settings of its sheets and the fab it is for are changed here.
//!
//! The server listens on loopback, but any page open in the user's browser can send requests there.
//! So the API needs a cookie that only the printed address hands out, and every request must name
//! this server as its host, which stops another site from reaching it through DNS rebinding.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{FromRequestParts, Path, Query, Request, State as Shared};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;

use tamra_core::bridge::Document;
use tamra_kicad::pages::{self, Pages};
use tokio::sync::watch;

use crate::agent;
use crate::bridge;
use crate::fabs;
use crate::flow::{Paper, Text};
use crate::folders::{self, Folder};
use crate::host::{Host, HostView, Open};
use crate::install::Wanted;
use crate::settings::Change;

#[derive(RustEmbed)]
#[folder = "../../frontend/dist"]
struct Web;

/// Diagrams are pictures that the page makes itself, which a `blob:` is.
const PAGE_POLICY: &str =
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; font-src 'self'; \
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
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn new_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn router(host: Arc<Host>, port: u16, token: String) -> Router {
    let access = Arc::new(Access { port, token });
    let tools = bridge::routes(host.clone());
    let api = Router::new()
        .route("/project", get(project))
        .route("/updates", get(updates))
        .route("/assets/{id}", get(asset))
        .route("/details/{id}", get(details))
        .route("/checks/{document}", post(check))
        .route("/scene", post(make_scene))
        .route("/scene/{id}", get(scene))
        .route("/flow/{paper}", get(paper).post(approve))
        .route("/pages", get(page_settings).post(change_pages))
        .route("/pages/sheet", post(change_sheet_page))
        .merge(fabs::routes())
        .route("/open", post(open))
        .route("/projects", post(create))
        .route("/close", post(close))
        .route("/recent", get(recent))
        .route("/folders", get(folder))
        .route("/quit", post(quit))
        .route("/tools/check", post(check_tools))
        .route("/tools/install", post(install))
        .route("/tools/live", post(set_live))
        .route("/settings", post(change_settings))
        .route("/started", post(started))
        .route("/update", post(update))
        .route("/update/check", post(look_for_update))
        .nest("/agent", agent::routes())
        .nest("/skills", crate::skills::routes())
        .nest("/orders", crate::orders::routes())
        .with_state(host)
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(access.clone(), require_cookie));
    Router::new()
        .route("/", get(index))
        .with_state(access.clone())
        .nest("/api/v1", api)
        .nest("/bridge/v1", tools)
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
    // Another port of this machine counts as the same site, so its pages could send the cookie along.
    let headers = request.headers();
    let origin = headers.get(header::ORIGIN).map(|o| o.to_str().unwrap_or_default());
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if origin.is_some_and(|o| o != format!("http://{host}")) {
        return StatusCode::FORBIDDEN.into_response();
    }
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
    let kind = mime_guess::from_path(path).first_or_octet_stream().to_string();
    if let Some(file) = Web::get(path) {
        return ([(header::CONTENT_TYPE, kind)], Body::from(file.data)).into_response();
    }
    // The sample board is kept packed, and every browser can unpack it.
    match Web::get(&format!("{path}.gz")) {
        Some(file) => {
            let headers = [
                (header::CONTENT_TYPE, kind),
                (header::CONTENT_ENCODING, "gzip".to_owned()),
            ];
            (headers, Body::from(file.data)).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The open project, for a request that is about one.
pub struct Current(pub Arc<Open>);

impl FromRequestParts<Arc<Host>> for Current {
    type Rejection = StatusCode;

    async fn from_request_parts(_: &mut Parts, host: &Arc<Host>) -> Result<Self, StatusCode> {
        host.current().map(Self).ok_or(StatusCode::NOT_FOUND)
    }
}

async fn project(Current(open): Current) -> Response {
    Json(open.state.view()).into_response()
}

/// What is open and which tools there are, now and after every change, as server-sent events.
async fn updates(Shared(host): Shared<Arc<Host>>) -> Response {
    let mut opened = host.changes();
    let (tools, settings, news, agent, review) = (
        host.tools().changes(),
        host.settings().changes(),
        host.updates().changes(),
        host.agents().changes(),
        host.agents().review_changes(),
    );
    opened.mark_changed();
    let events = futures_util::stream::unfold(
        (
            host.page(),
            opened,
            tools,
            settings,
            news,
            agent,
            review,
            None::<watch::Receiver<u64>>,
        ),
        |(page, mut opened, mut tools, mut settings, mut news, mut agent, mut review, mut changes)| async move {
            tokio::select! {
                other = opened.changed() => other.ok()?,
                other = tools.changed() => other.ok()?,
                other = settings.changed() => other.ok()?,
                other = news.changed() => other.ok()?,
                other = agent.changed() => other.ok()?,
                other = review.changed() => other.ok()?,
                () = changed(changes.as_mut()) => {}
            }
            tools.mark_unchanged();
            settings.mark_unchanged();
            news.mark_unchanged();
            agent.mark_unchanged();
            review.mark_unchanged();
            let open = opened.borrow_and_update().clone();
            // Marked as seen before the view is made, so that a change in between is sent next.
            changes = open.as_ref().map(|o| o.state.changes());
            let event = SseEvent::default().json_data(HostView::of(&page.host, open.as_deref()));
            Some((event, (page, opened, tools, settings, news, agent, review, changes)))
        },
    );
    Sse::new(events).keep_alive(KeepAlive::default()).into_response()
}

/// Waits for the open project to change: for ever, if there is none or it is being closed.
async fn changed(changes: Option<&mut watch::Receiver<u64>>) {
    if let Some(changes) = changes {
        if changes.changed().await.is_ok() {
            return;
        }
    }
    std::future::pending().await
}

/// A text that the user has to approve.
async fn paper(Current(open): Current, Path(paper): Path<Paper>) -> Result<Json<Text>, Response> {
    let reading = tokio::task::spawn_blocking(move || open.flow.read(paper));
    let text = reading.await.unwrap_or_else(|e| Err(e.to_string()));
    text.map(Json).map_err(refused)
}

/// Which text the user approves. Without one, an approval is taken back.
#[derive(Deserialize)]
struct Approval {
    hash: Option<String>,
}

async fn approve(Current(open): Current, Path(paper): Path<Paper>, Json(given): Json<Approval>) -> Response {
    let state = open.state.clone();
    let approving = tokio::task::spawn_blocking(move || open.flow.approve(paper, given.hash));
    let result = approving.await.unwrap_or_else(|e| Err(e.to_string()));
    state.touch();
    done(result)
}

/// Read from the files each time, since other programs change them too.
async fn page_settings(Current(open): Current) -> Result<Json<Pages>, Response> {
    let reading = tokio::task::spawn_blocking(move || open.state.project().pages());
    let pages = reading.await.unwrap_or_else(|e| Err(e.to_string()));
    pages.map(Json).map_err(refused)
}

async fn change_pages(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Json(wanted): Json<pages::Wanted>,
) -> Response {
    // Goes on when the page that asked is gone.
    let changing = tokio::spawn(async move { host.change_pages(open, |p| p.set_pages(wanted)).await });
    done(changing.await.unwrap_or_else(|e| Err(e.to_string())))
}

async fn change_sheet_page(
    Shared(host): Shared<Arc<Host>>,
    Current(open): Current,
    Json(wanted): Json<pages::WantedSheet>,
) -> Response {
    let changing = tokio::spawn(async move { host.change_pages(open, |p| p.set_sheet_page(wanted)).await });
    done(changing.await.unwrap_or_else(|e| Err(e.to_string())))
}

/// How to end or replace what is open.
#[derive(Deserialize)]
struct Ending {
    /// Also stop an agent that is working or has changes that are not saved.
    #[serde(default)]
    stop: bool,
}

impl Ending {
    /// Refuses to cut an agent's turn short or to lose its changes, unless the user agreed to it.
    fn check(&self, host: &Host) -> Result<(), Response> {
        let unsaved = host.agents().unsaved();
        let (code, error) = match () {
            () if self.stop => return Ok(()),
            () if !unsaved.is_empty() => ("unsaved-work", agent::not_saved(&unsaved)),
            () if host.agents().is_busy() => (
                "turn-running",
                "The agent is still working. Stop it first, or wait until it is done.".to_owned(),
            ),
            () => return Ok(()),
        };
        let body = Json(json!({ "error": error, "code": code }));
        Err((StatusCode::CONFLICT, body).into_response())
    }
}

async fn quit(Shared(host): Shared<Arc<Host>>, Query(ending): Query<Ending>) -> Result<StatusCode, Response> {
    ending.check(&host)?;
    tracing::info!("asked to quit");
    // After the answer is on its way.
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        host.quit();
    });
    Ok(StatusCode::ACCEPTED)
}

/// Looks for the tools again. What is found comes with the updates.
async fn check_tools(Shared(host): Shared<Arc<Host>>) -> StatusCode {
    tokio::spawn(async move { host.tools().check().await });
    StatusCode::ACCEPTED
}

/// Installs one of the tools. How it goes comes with the updates.
async fn install(Shared(host): Shared<Arc<Host>>, Json(wanted): Json<Wanted>) -> StatusCode {
    if !host.tools().begin_install(&wanted) {
        return StatusCode::CONFLICT;
    }
    tokio::spawn(async move { host.tools().finish_install(wanted).await });
    StatusCode::ACCEPTED
}

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

async fn set_live(Shared(host): Shared<Arc<Host>>, Json(switch): Json<Switch>) -> Response {
    done(host.tools().set_live(switch.on).await)
}

async fn change_settings(Shared(host): Shared<Arc<Host>>, Json(change): Json<Change>) -> Response {
    let before = host.settings().now().kicad_cli;
    let result = host.settings().change(change);
    let chosen = host.settings().now().kicad_cli;
    if chosen != before {
        host.tools().choose_kicad(chosen);
        tokio::spawn(async move { host.tools().check().await });
    }
    done(result)
}

/// Puts the newest version in the place of this one. How it goes comes with the updates.
async fn update(Shared(host): Shared<Arc<Host>>) -> Response {
    if host.tools().is_installing() {
        return refused("Wait until the installation is done.".to_owned());
    }
    if host.agents().is_busy() {
        return refused("Wait until the agent is done, or stop it.".to_owned());
    }
    let unsaved = host.agents().unsaved();
    if !unsaved.is_empty() {
        return refused(agent::not_saved(&unsaved));
    }
    tokio::spawn(async move { host.updates().update().await });
    StatusCode::ACCEPTED.into_response()
}

/// The user started Tamra again, which only shows this one.
async fn started(Shared(host): Shared<Arc<Host>>) -> StatusCode {
    host.updates().started();
    StatusCode::ACCEPTED
}

async fn look_for_update(Shared(host): Shared<Arc<Host>>) -> StatusCode {
    tokio::spawn(async move { host.updates().look(true).await });
    StatusCode::ACCEPTED
}

pub fn done(result: Result<(), String>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(message) => refused(message),
    }
}

#[derive(Deserialize)]
struct Place {
    path: PathBuf,
}

/// Opens another project in place of the one that is shown.
async fn open(
    Shared(host): Shared<Arc<Host>>,
    Query(ending): Query<Ending>,
    Json(place): Json<Place>,
) -> Result<Response, Response> {
    ending.check(&host)?;
    // Goes on when the page that asked is gone, so that no project is left half open.
    let opening = tokio::spawn(async move { host.open(&place.path).await.map(drop) });
    Ok(done(opening.await.unwrap_or_else(|e| Err(e.to_string()))))
}

/// In bytes.
const LONGEST_WISHES: usize = 16 * 1024;

#[derive(Deserialize)]
struct Wished {
    name: String,
    /// The folder that gets the project's own folder.
    folder: PathBuf,
    /// What the user wants for it, in Markdown.
    wishes: Option<String>,
    /// The page of its sheets. Without one they are as KiCad makes them.
    page: Option<pages::Wanted>,
    /// The id of the fab profile that it is made for.
    fab: Option<String>,
}

/// Makes a new project and opens it. Answers with the path that the open project then has.
async fn create(
    Shared(host): Shared<Arc<Host>>,
    Query(ending): Query<Ending>,
    Json(wished): Json<Wished>,
) -> Result<Response, Response> {
    ending.check(&host)?;
    if wished.wishes.as_ref().is_some_and(|w| w.len() > LONGEST_WISHES) {
        return Err(refused("The details are too long.".to_owned()));
    }
    let making = tokio::spawn(async move {
        host.create(wished.folder, wished.name, wished.wishes, wished.page, wished.fab)
            .await
    });
    let path = making.await.unwrap_or_else(|e| Err(e.to_string())).map_err(refused)?;
    Ok((StatusCode::CREATED, Json(json!({ "path": path }))).into_response())
}

async fn close(Shared(host): Shared<Arc<Host>>, Query(ending): Query<Ending>) -> Result<StatusCode, Response> {
    ending.check(&host)?;
    let _ = tokio::spawn(async move { host.close().await }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn recent(Shared(host): Shared<Arc<Host>>) -> Json<Vec<String>> {
    Json(host.recent().list())
}

#[derive(Deserialize)]
struct Asked {
    path: Option<PathBuf>,
}

/// The folders and projects in a folder, for choosing one. It names no other files.
async fn folder(Query(asked): Query<Asked>) -> Result<Json<Folder>, Response> {
    tokio::task::spawn_blocking(move || folders::list(asked.path.as_deref()))
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
        .map(Json)
        .map_err(refused)
}

pub fn refused(message: String) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": message }))).into_response()
}

async fn asset(Current(open): Current, Path(id): Path<String>) -> Response {
    drawing(&id, open.state.asset(&id).await)
}

/// The answer to a page that asked for a drawing.
pub fn drawing(id: &str, content: Option<std::io::Result<Vec<u8>>>) -> Response {
    let Some(content) = content else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match content {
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

async fn details(Current(open): Current, Path(id): Path<String>) -> Response {
    match open.state.details(&id) {
        Some(json) => ([(header::CONTENT_TYPE, "application/json")], json.to_string()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Starts making the board in 3D. The result comes with the project's view.
async fn make_scene(Current(open): Current) -> StatusCode {
    if open.state.want_scene() {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CONFLICT
    }
}

async fn scene(Current(open): Current, Path(id): Path<String>) -> Response {
    match open.state.scene_file(&id).await {
        None => StatusCode::NOT_FOUND.into_response(),
        Some(Ok(glb)) => ([(header::CONTENT_TYPE, "model/gltf-binary")], glb).into_response(),
        Some(Err(error)) => {
            tracing::warn!(id, %error, "could not read the board in 3D");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Starts KiCad's check of a document. What it finds comes with the project's view.
async fn check(Current(open): Current, Path(document): Path<Document>) -> StatusCode {
    if open.state.want_check(document) {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CONFLICT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Bridge;
    use crate::render::State;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tamra_core::bridge::PROTOCOL;
    use tower::ServiceExt;

    const PORT: u16 = 4100;
    const HOST: &str = "127.0.0.1:4100";

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixer")
    }

    fn state() -> Arc<State> {
        opened(&fixture())
    }

    fn opened(dir: &std::path::Path) -> Arc<State> {
        let project = tamra_kicad::Project::locate(dir).unwrap();
        let loaded = project.load(&Default::default()).unwrap();
        Arc::new(State::new(project, &loaded))
    }

    #[cfg(unix)]
    async fn draw_with(state: Arc<State>, cli: PathBuf) {
        let found = watch::Sender::new(Some(Arc::new(tamra_kicad::find(&[cli]).await)));
        crate::render::keep_drawn(state, found.subscribe()).await
    }

    fn bridge() -> Bridge {
        Bridge {
            instance_id: "this one".into(),
            credential: "bridge secret".into(),
        }
    }

    async fn get(state: &Arc<State>, path: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
        let mut request = Request::builder().uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let app = router(Host::showing(state.clone(), bridge()), PORT, "secret".into());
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

    async fn post(state: &Arc<State>, path: &str, headers: &[(&str, &str)], body: Value) -> (StatusCode, Value) {
        let mut request = Request::post(path)
            .header("host", HOST)
            .header("content-type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let app = router(Host::showing(state.clone(), bridge()), PORT, "secret".into());
        let request = request.body(Body::from(body.to_string())).unwrap();
        let (parts, body) = app.oneshot(request).await.unwrap().into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        (parts.status, serde_json::from_slice(&body).unwrap_or_default())
    }

    /// Writes a script that can be run at once. The shell writes it, because a file this process has
    /// open for writing passes to whatever another test starts meanwhile, and cannot run until then.
    #[cfg(unix)]
    fn write_script(path: &std::path::Path, text: &str) {
        let done = std::process::Command::new("sh")
            .args(["-c", r#"printf %s "$2" > "$1" && chmod 755 "$1""#, "sh"])
            .arg(path)
            .arg(text)
            .status();
        assert!(done.unwrap().success());
    }

    const TOOL: (&str, &str) = ("authorization", "Bearer bridge secret");

    fn attach() -> Value {
        json!({ "protocol": PROTOCOL, "publisherId": "c1d2e3f4", "client": { "name": "test", "version": "1" } })
    }

    #[tokio::test]
    async fn the_bridge_takes_only_its_own_credential_and_protocol() {
        let s = state();
        let path = "/bridge/v1/attach";
        for refused in [("cookie", "tamra_4100=secret"), ("authorization", "Bearer secret")] {
            assert_eq!(post(&s, path, &[refused], attach()).await.0, StatusCode::UNAUTHORIZED);
        }
        let page = [TOOL, ("origin", "http://127.0.0.1:4100")];
        assert_eq!(post(&s, path, &page, attach()).await.0, StatusCode::FORBIDDEN);

        let example: Value = serde_json::from_str(include_str!("../../../tests/fixtures/bridge/event.json")).unwrap();
        let events = "/bridge/v1/events";
        assert_eq!(
            post(&s, events, &[TOOL], example.clone()).await.0,
            StatusCode::NOT_FOUND
        );
        let mut newer = attach();
        newer["protocol"] = json!("tamra.viewer.bridge/v2");
        let (status, body) = post(&s, path, &[TOOL], newer).await;
        assert_eq!((status, &body["protocol"]), (StatusCode::CONFLICT, &json!(PROTOCOL)));

        let (status, body) = post(&s, path, &[TOOL], attach()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({ "instanceId": "this one", "acknowledged": 0 }));
        assert_eq!(post(&s, events, &[TOOL], example).await.1, json!({ "acknowledged": 7 }));
        let live = serde_json::to_value(s.view().live).unwrap();
        assert_eq!(live["connection"], "connected");
        assert_eq!(live["activity"][0]["kept"], "unsaved");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn draws_the_project_and_leaves_it_untouched() {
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
        write_script(&cli, &script);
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
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        settled(&s).await;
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
        drawing.abort();
    }

    /// Waits until nothing is being drawn.
    #[cfg(unix)]
    async fn settled(state: &State) -> Value {
        let mut changes = state.changes();
        let wait = async {
            loop {
                changes.mark_unchanged();
                let view = serde_json::to_value(state.view()).unwrap();
                let busy = |s: &Value| s["status"]["state"] == "rendering" || s["update"]["state"] == "updating";
                if !busy(&view["schematic"]) && !busy(&view["board"]) {
                    return view;
                }
                changes.changed().await.unwrap();
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), wait)
            .await
            .unwrap()
    }

    /// Stands in for kicad-cli: draws the title of the document it is given, and fails on one it
    /// cannot read.
    #[cfg(unix)]
    const TITLES: &str = r#"#!/bin/sh
for last; do :; done
while [ $# -gt 0 ]; do
  case "$1" in
    version) echo "Version: 11.0.0, release build"; exit 0;;
    netlist) echo '(export (nets (net (name "/IN"))))' > "$5"; exit 0;;
    sch) kind=sch; names="mixer mixer-CH1 mixer-CH2";;
    pcb) kind=pcb; names="mixer-F_Cu mixer-B_Cu";;
    svg) echo $kind >> "${0%/*}/calls";;
    --output) out="$2";;
  esac
  shift
done
grep -q broken "$last" && { echo "cannot load" >&2; exit 3; }
for n in $names; do echo "<svg viewBox='100 80 40 30'><title>made $$</title>$n</svg>" > "$out/$n.svg"; done
case "$names" in *Cu*) grep -o 'title "[^"]*"' "$last" >> "$out/mixer-F_Cu.svg";; esac
exit 0
"#;

    /// A copy of the test project, in a folder of `dir`.
    #[cfg(unix)]
    fn copied(dir: &std::path::Path) -> std::path::PathBuf {
        let project = dir.canonicalize().unwrap().join("project");
        std::fs::create_dir(&project).unwrap();
        for f in std::fs::read_dir(fixture()).unwrap().flatten() {
            std::fs::copy(f.path(), project.join(f.file_name())).unwrap();
        }
        project
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_unsaved_board_is_shown_until_it_is_saved_and_leaves_the_sheets_alone() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        write_script(&cli, TITLES);
        let project = copied(dir.path());
        let file = project.join("mixer.kicad_pcb");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        let titled = |t: &str| on_disk.replacen("(layers", &format!("(title_block (title \"{t}\"))\n(layers"), 1);

        let s = opened(&project);
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        let first = settled(&s).await;
        assert_eq!(first["board"]["unsaved"], false);
        post(&s, "/bridge/v1/attach", &[TOOL], attach()).await;
        let send = async |sequence: u64, state: Value| {
            let event = json!({ "protocol": PROTOCOL, "publisherId": "c1d2e3f4", "sequence": sequence,
                "document": "board", "state": state });
            assert_eq!(post(&s, "/bridge/v1/events", &[TOOL], event).await.0, StatusCode::OK);
            // The drawing starts a moment after the answer.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            settled(&s).await
        };

        let moved = send(1, json!({ "is": "unsaved", "content": titled("moved") })).await;
        assert_eq!(moved["board"]["unsaved"], true);
        let asset = |view: &Value, i: usize| view["board"]["items"][i]["asset"].clone();
        assert_ne!(asset(&first, 0), asset(&moved, 0));
        assert_eq!(asset(&first, 1), asset(&moved, 1), "B.Cu did not change");
        assert_eq!(first["schematic"], moved["schematic"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), on_disk);
        let headers = [("host", HOST), ("cookie", "tamra_4100=secret")];
        let shown = format!("/api/v1/assets/{}", asset(&moved, 0).as_str().unwrap());
        assert!(get(&s, &shown, &headers).await.2.contains("moved"));
        // A page that has not heard of the change yet can still finish loading the old drawing.
        let old = format!("/api/v1/assets/{}", asset(&first, 0).as_str().unwrap());
        assert_eq!(get(&s, &old, &headers).await.0, StatusCode::OK);

        // One that KiCad cannot draw leaves the last good drawing, and says so.
        let broken = send(2, json!({ "is": "unsaved", "content": titled("broken") })).await;
        assert_eq!(broken["board"]["update"]["state"], "stale", "{broken}");
        assert_eq!(asset(&broken, 0), asset(&moved, 0));

        std::fs::write(&file, titled("moved")).unwrap();
        let saved = send(3, json!({ "is": "saved" })).await;
        assert_eq!(saved["board"]["unsaved"], false);
        assert_eq!(saved["board"]["update"]["state"], "current");
        assert_eq!(asset(&saved, 0), asset(&moved, 0));
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert_eq!(
            calls.matches("sch").count(),
            2,
            "the schematic was drawn once without and once with frames"
        );
        assert_eq!(calls.matches("pcb").count(), 3, "saving what is shown draws nothing");
        drawing.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_saved_file_redraws_its_own_view_and_a_half_written_one_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        write_script(&cli, TITLES);
        let project = copied(dir.path());
        let calls = || std::fs::read_to_string(dir.path().join("calls")).unwrap();

        let s = opened(&project);
        let watcher = crate::watch::Watcher::new(&project);
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        let first = settled(&s).await;
        let watched = s.clone();
        let watching = tokio::spawn(watcher.run(move || watched.files_changed()));
        // Waits for the view to become as `expected` says, and returns it.
        let until = async |expected: &dyn Fn(&Value) -> bool| {
            let mut changes = s.changes();
            let wait = async {
                loop {
                    changes.mark_unchanged();
                    let view = serde_json::to_value(s.view()).unwrap();
                    if expected(&view) {
                        return view;
                    }
                    changes.changed().await.unwrap();
                }
            };
            let limit = std::time::Duration::from_secs(20);
            tokio::time::timeout(limit, wait)
                .await
                .expect("the view did not follow")
        };
        let snapshot = |view: &Value| view["board"]["snapshot"].clone();

        let board = project.join("mixer.kicad_pcb");
        let old = std::fs::read_to_string(&board).unwrap();
        let new = old.replacen("(layers", "(title_block (title \"saved\"))\n(layers", 1);
        // KiCad stopped halfway and the file stays like that.
        std::fs::write(&board, &new[..new.len() / 2]).unwrap();
        let half = until(&|v| v["board"]["update"]["state"] == "stale").await;
        assert_eq!(half["board"]["items"], first["board"]["items"]);
        assert_eq!(snapshot(&half), snapshot(&first));
        assert_eq!(half["schematic"], first["schematic"]);

        std::fs::write(&board, &new).unwrap();
        let saved = until(&|v| v["board"]["update"]["state"] == "current" && snapshot(v) != snapshot(&first)).await;
        assert_ne!(saved["board"]["items"][0]["asset"], first["board"]["items"][0]["asset"]);
        assert_eq!(saved["board"]["items"][1]["asset"], first["board"]["items"][1]["asset"]);
        assert_eq!(saved["board"]["unsaved"], false);
        assert_eq!(saved["schematic"], first["schematic"]);
        assert_eq!((calls().matches("sch").count(), calls().matches("pcb").count()), (2, 2));

        let settings = project.join("mixer.kicad_pro");
        let whole = std::fs::read_to_string(&settings).unwrap();
        std::fs::write(&settings, "{ \"board\": {").unwrap();
        let cut = until(&|v| v["board"]["update"]["state"] == "stale").await;
        assert_eq!(cut["schematic"]["update"]["state"], "stale");
        std::fs::write(&settings, whole).unwrap();
        until(&|v| v["board"]["update"]["state"] == "current" && v["schematic"]["update"]["state"] == "current").await;
        assert_eq!(calls().lines().count(), 4, "nothing was drawn from the cut file");
        watching.abort();
        drawing.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn details_come_with_the_drawings() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        write_script(&cli, TITLES);
        let s = opened(&copied(dir.path()));
        assert!(s.view().board.details.is_none());
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        let view = settled(&s).await;
        let read = async |section: &str| -> Value {
            let path = format!("/api/v1/details/{}", view[section]["details"].as_str().unwrap());
            assert_eq!(get(&s, &path, &[("host", HOST)]).await.0, StatusCode::UNAUTHORIZED);
            let (status, _, body) = get(&s, &path, &[("host", HOST), ("cookie", "tamra_4100=secret")]).await;
            assert_eq!(status, StatusCode::OK);
            serde_json::from_str(&body).unwrap()
        };
        assert_eq!(read("board").await["sizeMm"], json!([40.0, 30.0]));
        assert_eq!(view["board"]["items"][0]["viewBox"], json!([100.0, 80.0, 40.0, 30.0]));
        let id = view["schematic"]["items"][1]["id"].as_str().unwrap();
        assert_eq!(read("schematic").await["sheets"][id]["paper"], "A4 landscape");
        assert_eq!(read("schematic").await["nets"], json!([]), "a net without pins is none");
        drawing.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_check_runs_when_asked_and_goes_out_of_date_with_the_design() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        let report = r#"{"coordinate_units":"mm","kicad_version":"11","violations":[{"type":"clearance",
            "severity":"error","description":"Too close","items":[{"description":"Track","pos":{"x":1,"y":2},"uuid":"u"}]}]}"#;
        let arm = "drc) report=1;;\n    netlist)";
        let script = TITLES.replace("netlist)", arm).replace(
            "grep -q broken",
            &format!("[ -z \"$report\" ] || {{ echo '{report}' > \"$out\"; exit 0; }}\ngrep -q broken"),
        );
        write_script(&cli, &script);
        let project = copied(dir.path());
        let s = opened(&project);
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        let checking = tokio::spawn(crate::render::keep_checked(s.clone()));
        let first = settled(&s).await;
        assert_eq!(
            first["board"]["check"]["state"], "notRun",
            "nothing is claimed before a check"
        );

        let path = "/api/v1/checks/board";
        let cookie = ("cookie", "tamra_4100=secret");
        assert_eq!(post(&s, path, &[], json!({})).await.0, StatusCode::UNAUTHORIZED);
        let foreign = [cookie, ("origin", "http://127.0.0.1:9999")];
        assert_eq!(post(&s, path, &foreign, json!({})).await.0, StatusCode::FORBIDDEN);
        assert!(!s.view().board.check.is_running());
        let own = [cookie, ("origin", "http://127.0.0.1:4100")];
        assert_eq!(post(&s, path, &own, json!({})).await.0, StatusCode::ACCEPTED);
        assert_eq!(post(&s, path, &own, json!({})).await.0, StatusCode::CONFLICT);
        let mut changes = s.changes();
        let wait = async {
            while s.view().board.check.is_running() {
                changes.changed().await.unwrap();
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), wait)
            .await
            .unwrap();
        let done = serde_json::to_value(s.view()).unwrap();
        let check = &done["board"]["check"];
        assert_eq!(
            (&check["errors"], &check["current"]),
            (&json!(1), &json!(true)),
            "{check}"
        );
        assert_eq!(done["schematic"]["check"]["state"], "notRun");
        let found = s.details(check["findings"].as_str().unwrap()).unwrap();
        assert!(found.contains("Too close"));

        // A newer board that cannot be read is not the one that was checked.
        let file = project.join("mixer.kicad_pcb");
        let whole = std::fs::read_to_string(&file).unwrap();
        let written = async |text: &str| {
            std::fs::write(&file, text).unwrap();
            s.files_changed();
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            settled(&s).await["board"]["check"]["current"].clone()
        };
        assert_eq!(written(&whole[..whole.len() / 2]).await, false);
        assert_eq!(written(&whole).await, true);

        // DRC compares with the schematic, so a change there counts too.
        let sheet = project.join("channel.kicad_sch");
        let text = std::fs::read_to_string(&sheet).unwrap();
        std::fs::write(&sheet, text.replace("IN", "OUT")).unwrap();
        s.files_changed();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let later = settled(&s).await;
        assert_eq!(later["board"]["check"]["current"], false);
        drawing.abort();
        checking.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_board_is_made_in_3d_when_asked_and_a_failure_keeps_the_last_one() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        let arms = r#"--help) echo "--subst-models"; exit 0;;
    glb) glb=1;;
    netlist)"#;
        let script = TITLES.replace("netlist)", arms).replace(
            "for n in $names",
            r#"[ -z "$glb" ] || { printf 'glTF\002\000\000\000\014\000\000\000' > "$out"; echo "File not found: /x/r.step"; exit 0; }
for n in $names"#,
        );
        write_script(&cli, &script);
        let project = copied(dir.path());
        let s = opened(&project);
        let drawing = tokio::spawn(draw_with(s.clone(), cli.clone()));
        let making = tokio::spawn(crate::render::keep_scene(s.clone()));
        let first = settled(&s).await;
        assert_eq!(
            first["scene"],
            json!({ "making": false, "shown": null, "failed": null })
        );

        let cookie = [("cookie", "tamra_4100=secret")];
        let make = async || {
            assert_eq!(
                post(&s, "/api/v1/scene", &cookie, json!({})).await.0,
                StatusCode::ACCEPTED
            );
            let mut changes = s.changes();
            let wait = async {
                while s.view().scene.making {
                    changes.changed().await.unwrap();
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(20), wait)
                .await
                .unwrap();
            s.view().scene
        };
        assert_eq!(
            post(&s, "/api/v1/scene", &[], json!({})).await.0,
            StatusCode::UNAUTHORIZED
        );
        let shown = make().await.shown.unwrap();
        assert!(shown.current);
        assert_eq!(shown.missing_models, ["/x/r.step"]);
        let path = format!("/api/v1/scene/{}", shown.asset);
        let (status, headers, body) = get(&s, &path, &[("host", HOST), cookie[0]]).await;
        assert_eq!((status, body.len()), (StatusCode::OK, 12));
        assert_eq!(headers["content-type"], "model/gltf-binary");

        write_script(&cli, &script.replace("glb=1", "echo no >&2; exit 4"));
        let file = project.join("mixer.kicad_pcb");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(
            &file,
            text.replacen("(layers", "(title_block (title \"new\"))\n(layers", 1),
        )
        .unwrap();
        s.files_changed();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        settled(&s).await;
        let after = make().await;
        let old = after.shown.unwrap();
        assert_eq!((old.asset, old.current), (shown.asset, false));
        let failed = after.failed.unwrap();
        assert!(failed.current && failed.message.contains("no"), "{failed:?}");

        // A board that changes meanwhile was not tried yet.
        write_script(&cli, &script.replace("glb=1", "sleep 2; exit 4"));
        let made = tokio::spawn({
            let s = s.clone();
            async move {
                let mut changes = s.changes();
                while s.view().scene.making {
                    changes.changed().await.unwrap();
                }
            }
        });
        assert!(s.want_scene());
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        std::fs::write(&file, text).unwrap();
        s.files_changed();
        tokio::time::timeout(std::time::Duration::from_secs(20), made)
            .await
            .unwrap()
            .unwrap();
        settled(&s).await;
        assert!(!s.view().scene.failed.unwrap().current);
        drawing.abort();
        making.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_drawings_do_not_wait_for_the_names_of_nets() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kicad-cli");
        let named = r#"(export (nets (net (name "/IN") (node (ref "R1") (pin "1")))))"#;
        let slow = TITLES
            .replace(
                "netlist) echo",
                "netlist) while [ ! -e \"${0%/*}/go\" ]; do sleep 0.05; done; echo",
            )
            .replace(r#"(export (nets (net (name "/IN"))))"#, named);
        assert!(slow.contains("/go") && slow.contains("R1"));
        write_script(&cli, &slow);
        let s = opened(&copied(dir.path()));
        let drawing = tokio::spawn(draw_with(s.clone(), cli));
        let nets = |view: &Value| {
            let details = s.details(view["schematic"]["details"].as_str().unwrap()).unwrap();
            serde_json::from_str::<Value>(&details).unwrap()["nets"].clone()
        };
        let first = settled(&s).await;
        assert_eq!(nets(&first), json!([]));
        let mut changes = s.changes();
        std::fs::write(dir.path().join("go"), "").unwrap();
        let wait = async {
            while nets(&serde_json::to_value(s.view()).unwrap()) != json!(["/IN"]) {
                changes.changed().await.unwrap();
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), wait)
            .await
            .unwrap();
        let later = serde_json::to_value(s.view()).unwrap();
        assert_eq!(first["schematic"]["items"], later["schematic"]["items"]);
        drawing.abort();
    }

    #[tokio::test]
    async fn opens_another_project_and_keeps_the_open_one_when_it_cannot() {
        let host = Arc::new(Host::new(
            0,
            crate::tools::Tools::nowhere(),
            crate::recent::Recent::nowhere(),
            crate::settings::Kept::nowhere(),
            crate::update::Updates::off(),
            agent::Store::nowhere(),
            crate::skills::registry::Registry::nowhere(),
        ));
        let request = async |method: &str, path: &str, headers: &[(&str, &str)], body: Value| {
            let mut request = Request::builder().method(method).uri(path).header("host", HOST);
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let request = request.header("content-type", "application/json");
            let app = router(host.clone(), PORT, "secret".into());
            let answer = app
                .oneshot(request.body(Body::from(body.to_string())).unwrap())
                .await
                .unwrap();
            let (parts, body) = answer.into_parts();
            let body = body.collect().await.unwrap().to_bytes();
            (parts.status, serde_json::from_slice::<Value>(&body).unwrap_or_default())
        };
        let page = [("cookie", "tamra_4100=secret")];
        let elsewhere = [page[0], ("origin", "http://127.0.0.1:9")];
        let mixer = json!({ "path": fixture() });

        let open = "/api/v1/open";
        assert_eq!(
            request("GET", "/api/v1/project", &page, Value::Null).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            request("POST", open, &[], mixer.clone()).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            request("POST", open, &elsewhere, mixer.clone()).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            request("GET", "/api/v1/folders", &[], Value::Null).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert!(host.current().is_none());

        let mut opened = host.changes();
        assert_eq!(
            request("POST", open, &page, mixer.clone()).await.0,
            StatusCode::NO_CONTENT
        );
        assert!(opened.has_changed().unwrap());
        let first = opened.borrow_and_update().clone().unwrap();
        assert_eq!(
            request("GET", "/api/v1/project", &page, Value::Null).await.1["name"],
            "mixer"
        );

        let (status, answer) = request("POST", open, &page, json!({ "path": "/no/such/project" })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(answer["error"].as_str().unwrap().contains("such"));
        assert!(!opened.has_changed().unwrap());

        // A tool that knew the last project must not report on this one.
        assert_eq!(request("POST", open, &page, mixer).await.0, StatusCode::NO_CONTENT);
        let second = host.current().unwrap();
        assert_ne!(first.bridge.credential, second.bridge.credential);
        for (open, expected) in [(first, StatusCode::UNAUTHORIZED), (second, StatusCode::OK)] {
            let tool = ("authorization", format!("Bearer {}", open.bridge.credential));
            let answer = request("POST", "/bridge/v1/attach", &[(tool.0, &tool.1)], attach()).await;
            assert_eq!(answer.0, expected);
        }
        assert_eq!(
            request("POST", "/api/v1/close", &page, Value::Null).await.0,
            StatusCode::NO_CONTENT
        );
        assert!(host.current().is_none());
    }

    #[tokio::test]
    async fn makes_a_new_project_and_opens_it() {
        let folder = tempfile::tempdir().unwrap();
        let host = Host::showing(state(), bridge());
        let request = async |cookie: &str, name: &str| {
            let body = json!({ "folder": folder.path(), "name": name }).to_string();
            let request = Request::post("/api/v1/projects")
                .header("host", HOST)
                .header("cookie", cookie)
                .header("content-type", "application/json");
            let answer = router(host.clone(), PORT, "secret".into())
                .oneshot(request.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            let status = answer.status();
            let body = answer.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&body).unwrap_or_default())
        };
        let page = "tamra_4100=secret";
        assert_eq!(request("tamra_4100=guess", "lamp").await.0, StatusCode::UNAUTHORIZED);
        assert!(!folder.path().join("lamp").exists());

        let (status, made) = request(page, " lamp ").await;
        assert_eq!(status, StatusCode::CREATED);
        let open = host.current().unwrap();
        assert_eq!(made["path"], open.path());
        assert!(open.path().ends_with("lamp.kicad_pro"));

        for (name, reason) in [("lamp", "exists already"), ("../lamp", "/")] {
            let (status, answer) = request(page, name).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(answer["error"].as_str().unwrap().contains(reason));
        }
        assert!(Arc::ptr_eq(&open, &host.current().unwrap()));
        host.close().await;
    }

    #[tokio::test]
    async fn changes_the_page_of_the_open_project() {
        let dir = tempfile::tempdir().unwrap();
        for file in std::fs::read_dir(fixture()).unwrap().flatten() {
            std::fs::copy(file.path(), dir.path().join(file.file_name())).unwrap();
        }
        let s = opened(dir.path());
        let page = ("cookie", "tamra_4100=secret");
        let settings = json!({ "paper": { "size": "A3" }, "title": "Mixer" });
        let wanted = json!({ "settings": settings, "template": "compact" });
        let path = "/api/v1/pages";
        assert_eq!(post(&s, path, &[], wanted.clone()).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(post(&s, path, &[page], wanted).await.0, StatusCode::NO_CONTENT);
        let sheet = json!({ "file": "channel.kicad_sch", "settings": { "paper": { "size": "A5" } }, "own": ["paper"] });
        assert_eq!(
            post(&s, "/api/v1/pages/sheet", &[page], sheet).await.0,
            StatusCode::NO_CONTENT
        );
        let (status, _, body) = get(&s, path, &[("host", HOST), page]).await;
        assert_eq!(status, StatusCode::OK);
        let pages: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(pages["template"], "compact");
        assert_eq!(pages["sheets"]["mixer.kicad_sch"]["settings"]["paper"]["size"], "A3");
        let channel = &pages["sheets"]["channel.kicad_sch"];
        assert_eq!(
            (&channel["settings"]["paper"]["size"], &channel["settings"]["title"]),
            (&json!("A5"), &json!("Mixer"))
        );
        assert_eq!(channel["own"], json!(["paper"]));

        let wrong = json!({ "settings": { "paper": { "size": "A9" } }, "template": "compact" });
        let (status, answer) = post(&s, path, &[page], wrong).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(answer["error"].as_str().unwrap().contains("A9"));
    }

    #[tokio::test]
    async fn keeps_the_fab_that_was_chosen() {
        let folder = tempfile::tempdir().unwrap();
        let host = Host::showing(state(), bridge());
        let request = async |method: &str, path: &str, body: Value| {
            let request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("host", HOST)
                .header("cookie", "tamra_4100=secret")
                .header("content-type", "application/json");
            let answer = router(host.clone(), PORT, "secret".into())
                .oneshot(request.body(Body::from(body.to_string())).unwrap())
                .await
                .unwrap();
            let status = answer.status();
            let body = answer.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&body).unwrap_or_default())
        };
        let (_, fabs) = request("GET", "fabs", Value::Null).await;
        assert!(fabs["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "pcb-power-2-layer"));

        let project = |name: &str, fab: &str| json!({ "folder": folder.path(), "name": name, "fab": fab });
        let (status, _) = request("POST", "projects", project("none", "no-such-fab")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(!folder.path().join("none").exists());
        let (status, _) = request("POST", "projects", project("lamp", "jlcpcb-2-layer")).await;
        assert_eq!(status, StatusCode::CREATED);
        let kept = folder.path().join("lamp").join(tamra_core::fab::KEPT);
        assert!(kept.is_file());
        assert_eq!(request("GET", "fab", Value::Null).await.1["id"], "jlcpcb-2-layer");

        for (id, status) in [
            ("jlcpcb-4-layer", StatusCode::NO_CONTENT),
            ("gone", StatusCode::UNPROCESSABLE_ENTITY),
        ] {
            assert_eq!(request("POST", "fab", json!({ "id": id })).await.0, status);
            assert_eq!(request("GET", "fab", Value::Null).await.1["id"], "jlcpcb-4-layer");
        }
        assert_eq!(
            request("POST", "fab", json!({ "id": null })).await.0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(request("GET", "fab", Value::Null).await, (StatusCode::OK, Value::Null));
        assert!(!kept.exists());
        host.close().await;
    }

    #[tokio::test]
    async fn updates_follow_the_project_that_is_open() {
        let host = Host::showing(state(), bridge());
        let request = Request::get("/api/v1/updates")
            .header("host", HOST)
            .header("cookie", "tamra_4100=secret");
        let app = router(host.clone(), PORT, "secret".into());
        let mut body = app
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .into_body();
        let mut next = async || {
            let frame = tokio::time::timeout(std::time::Duration::from_secs(5), body.frame()).await;
            let data = frame.expect("no update").unwrap().unwrap().into_data().unwrap();
            let text = String::from_utf8(data.to_vec()).unwrap();
            serde_json::from_str::<Value>(text.trim().strip_prefix("data:").unwrap()).unwrap()
        };
        assert_eq!(next().await["open"]["project"]["name"], "mixer");
        host.current().unwrap().state.want_check(Document::Board);
        assert_eq!(next().await["open"]["project"]["board"]["check"]["state"], "running");
        host.close().await;
        assert_eq!(next().await["open"], Value::Null);
    }
}
