// SPDX-License-Identifier: GPL-3.0-or-later
//! Which of the programs that Tamra works with are on this machine. Only KiCad is needed; the others
//! serve an AI assistant that edits the design while Tamra shows it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tamra_kicad::{Freerouting, KicadInstall, Search};
use tokio::sync::{watch, Mutex};

use crate::agent::{At, Server, KICAD, PARTS};
use crate::install::{self, Tool, Wanted};
use crate::json;

const PARTS_ADDRESS: &str = "https://pcbparts.dev/mcp";
const ANSWER_LIMIT: Duration = Duration::from_secs(20);
/// How much of what an installer writes is kept.
const LOG_LINES: usize = 200;

pub struct Tools {
    configured: Vec<PathBuf>,
    /// The user's choice in the settings.
    chosen: std::sync::Mutex<Option<PathBuf>>,
    places: Places,
    view: watch::Sender<ToolsView>,
    /// `None` until KiCad has been looked for.
    kicad: watch::Sender<Option<Arc<Search>>>,
    checking: Mutex<()>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsView {
    checking: bool,
    kicad: Found,
    kicad_ai: Found,
    freerouting: Found,
    /// An online service, so this is about whether Claude Code has its address.
    pcbparts: Found,
    assistants: Assistants,
    /// Whether `kicad-ai-mcp` reports its changes to Tamra.
    live: bool,
    /// The last one since Tamra started.
    install: Option<Installing>,
}

/// The AI assistants on this machine that an installer can set up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Assistants {
    claude_code: bool,
    claude_desktop: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Installing {
    tool: Tool,
    #[serde(flatten)]
    outcome: Outcome,
    log: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum Outcome {
    Running,
    Done,
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Found {
    Searching,
    Missing {
        /// Why, where there is more to say than that it is not there.
        message: Option<String>,
    },
    Ready {
        version: Option<String>,
        path: Option<String>,
        /// Older than what Tamra is made for, so not everything works.
        partial: bool,
    },
}

impl Found {
    fn missing() -> Self {
        Self::Missing { message: None }
    }

    fn at(path: &Path, version: Option<String>) -> Self {
        Self::Ready {
            version,
            path: Some(path.display().to_string()),
            partial: false,
        }
    }
}

/// Where `kicad-ai-mcp` and Claude Code keep their files.
#[derive(Debug, Clone, Default)]
struct Places {
    kicad_ai: Vec<PathBuf>,
    kicad_ai_config: Option<PathBuf>,
    claude_config: Option<PathBuf>,
    claude_desktop: Option<PathBuf>,
}

impl Places {
    /// The same places that the installer and the server of thingsvu-tools use.
    fn of_user() -> Self {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let state = if cfg!(windows) {
            var("LOCALAPPDATA")
        } else {
            var("XDG_STATE_HOME").or_else(|| home.as_ref().map(|h| h.join(".local/state")))
        };
        let data = state.map(|s| s.join("thingsvu").join("kicad-ai"));
        let program = format!("kicad-ai-mcp{}", std::env::consts::EXE_SUFFIX);
        let installed = data.as_ref().map(|d| d.join("bin").join(&program));
        let path = std::env::var_os("PATH").unwrap_or_default();
        Self {
            kicad_ai: installed
                .into_iter()
                .chain(std::env::split_paths(&path).map(|dir| dir.join(&program)))
                .collect(),
            kicad_ai_config: var("THINGSVU_CONFIG").or_else(|| data.map(|d| d.join("config.json"))),
            claude_desktop: if cfg!(windows) {
                var("APPDATA")
            } else if cfg!(target_os = "macos") {
                home.as_ref().map(|h| h.join("Library/Application Support"))
            } else {
                var("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|h| h.join(".config")))
            }
            .map(|d| d.join("Claude")),
            claude_config: var("CLAUDE_CONFIG_DIR").or(home).map(|d| d.join(".claude.json")),
        }
    }
}

impl Tools {
    /// `configured` are the `kicad-cli` to prefer.
    pub fn new(configured: Vec<PathBuf>) -> Self {
        Self::looking_in(configured, Places::of_user())
    }

    /// Knows of no place to look in, apart from KiCad's.
    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self::looking_in(vec![], Places::default())
    }

    fn looking_in(configured: Vec<PathBuf>, places: Places) -> Self {
        Self {
            configured,
            chosen: Default::default(),
            places,
            view: watch::Sender::new(ToolsView {
                checking: false,
                kicad: Found::Searching,
                kicad_ai: Found::Searching,
                freerouting: Found::Searching,
                pcbparts: Found::Searching,
                assistants: Assistants::default(),
                live: false,
                install: None,
            }),
            kicad: watch::Sender::new(None),
            checking: Mutex::new(()),
        }
    }

    pub fn view(&self) -> ToolsView {
        self.view.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<ToolsView> {
        self.view.subscribe()
    }

    /// The KiCad to use, now and after every check.
    pub fn kicad(&self) -> watch::Receiver<Option<Arc<Search>>> {
        self.kicad.subscribe()
    }

    /// What an agent that Tamra runs gets to work with.
    pub fn servers(&self) -> Vec<Server> {
        let view = self.view.borrow();
        let mut servers = vec![];
        if let Found::Ready {
            path: Some(path),
            version,
            ..
        } = &view.kicad_ai
        {
            let has_groups = version.as_deref().is_some_and(|v| is_since(v, [0, 26, 0]));
            servers.push(Server {
                name: KICAD,
                at: At::Program {
                    path: path.into(),
                    args: vec![],
                    // A smaller set, so a reviewer has less to read and nothing to try in vain.
                    reading: match has_groups {
                        true => vec!["--tools".into(), "review".into()],
                        false => vec!["--read-only".into()],
                    },
                    // Its changes are to be seen here, whatever the user chose for other assistants.
                    env: &[("THINGSVU_VIEWER", "on")],
                },
            });
        }
        // Only where the user chose it, because it gets to know what the agent looks for.
        if matches!(view.pcbparts, Found::Ready { .. }) {
            servers.push(Server {
                name: PARTS,
                at: At::Address(PARTS_ADDRESS.to_owned()),
            });
        }
        servers
    }

    /// Looks for all of them. Each is known as soon as it has answered; until then, what was known
    /// before stays.
    pub async fn check(&self) {
        let _one_at_a_time = self.checking.lock().await;
        self.view.send_modify(|v| v.checking = true);
        tokio::join!(
            async {
                let chosen = self.chosen.lock().unwrap().clone();
                let preferred: Vec<_> = self.configured.iter().cloned().chain(chosen).collect();
                let search = tamra_kicad::find(&preferred).await;
                let found = kicad(&search);
                self.view.send_modify(|v| v.kicad = found);
                self.kicad.send_replace(Some(Arc::new(search)));
            },
            async {
                let found = kicad_ai(&self.places.kicad_ai).await;
                self.view.send_modify(|v| v.kicad_ai = found);
            },
            async {
                let (freerouting, pcbparts, live, assistants) = self.read_settings().await;
                self.view.send_modify(|v| {
                    v.freerouting = freerouting;
                    v.pcbparts = pcbparts;
                    v.live = live;
                    v.assistants = assistants;
                });
            }
        );
        self.view.send_modify(|v| v.checking = false);
    }

    /// The `kicad-cli` to try before searching, from the next check on.
    pub fn choose_kicad(&self, cli: Option<PathBuf>) {
        *self.chosen.lock().unwrap() = cli;
    }

    pub fn is_installing(&self) -> bool {
        let view = self.view.borrow();
        view.install.as_ref().is_some_and(|i| i.outcome == Outcome::Running)
    }

    /// Begins an installation. `false` if one is running.
    pub fn begin_install(&self, wanted: &Wanted) -> bool {
        self.view.send_if_modified(|v| {
            let running = v.install.as_ref().is_some_and(|i| i.outcome == Outcome::Running);
            if !running {
                v.install = Some(Installing {
                    tool: wanted.tool(),
                    outcome: Outcome::Running,
                    log: vec![],
                });
            }
            !running
        })
    }

    /// Does what was begun, and looks for the tools again.
    pub async fn finish_install(&self, wanted: Wanted) {
        let replace = matches!(self.view.borrow().freerouting, Found::Ready { .. });
        let say = |line: String| {
            tracing::info!(line, "installing");
            self.change_install(|i| {
                if i.log.len() == LOG_LINES {
                    i.log.remove(0);
                }
                i.log.push(line);
            });
        };
        let mut result = install::install(&wanted, replace, &say).await;
        if result.is_ok() && wanted.tool() == Tool::KicadAi {
            result = self.report_unless_chosen().await;
        }
        self.check().await;
        self.change_install(|i| {
            i.outcome = match result {
                Ok(()) => Outcome::Done,
                Err(message) => {
                    tracing::warn!(message, "the installation failed");
                    Outcome::Failed { message }
                }
            }
        });
    }

    fn change_install(&self, change: impl FnOnce(&mut Installing)) {
        self.view.send_modify(|v| {
            if let Some(install) = &mut v.install {
                change(install);
            }
        });
    }

    /// A new installation reports its changes to Tamra, unless the user decided about that before.
    async fn report_unless_chosen(&self) -> Result<(), String> {
        let config = self.places.kicad_ai_config.as_deref().and_then(json::read::<Value>);
        if config.is_some_and(|c| c.get("viewer").is_some()) {
            return Ok(());
        }
        self.set_live(true).await
    }

    /// Sets whether `kicad-ai-mcp` reports its changes to Tamra. It reads that when it starts.
    pub async fn set_live(&self, on: bool) -> Result<(), String> {
        let file = self
            .places
            .kicad_ai_config
            .clone()
            .ok_or("There is no place for its settings.")?;
        let write = move || {
            let mut config = match json::read(&file) {
                Some(Value::Object(config)) => config,
                None if !file.exists() => Default::default(),
                _ => return Err(format!("{} could not be read, so it was not changed.", file.display())),
            };
            config.insert("viewer".to_owned(), on.into());
            json::write(&file, &config).map_err(|e| format!("{} could not be written: {e}", file.display()))
        };
        tokio::task::spawn_blocking(write).await.map_err(|e| e.to_string())??;
        self.view.send_modify(|v| v.live = on);
        Ok(())
    }

    async fn read_settings(&self) -> (Found, Found, bool, Assistants) {
        let places = self.places.clone();
        let read = move || {
            (
                freerouting(places.kicad_ai_config.as_deref()),
                pcbparts(places.claude_config.as_deref()),
                reports(places.kicad_ai_config.as_deref()),
                Assistants {
                    claude_code: install::claude_code().is_some(),
                    claude_desktop: places.claude_desktop.is_some_and(|d| d.is_dir()),
                },
            )
        };
        tokio::task::spawn_blocking(read)
            .await
            .unwrap_or_else(|_| (Found::missing(), Found::missing(), false, Assistants::default()))
    }
}

fn kicad(search: &Search) -> Found {
    match &search.install {
        Some(install) => Found::Ready {
            version: Some(install.version.full.clone()),
            path: Some(install.cli.display().to_string()),
            partial: is_partial(install),
        },
        None => Found::Missing {
            message: Some(search.explanation()),
        },
    }
}

/// KiCad 11 is what Tamra is made for, and 10.99 its nightly builds.
fn is_partial(install: &KicadInstall) -> bool {
    (install.version.major, install.version.minor) < (10, 99)
}

async fn kicad_ai(candidates: &[PathBuf]) -> Found {
    let Some(program) = candidates.iter().find(|p| p.is_file()) else {
        return Found::missing();
    };
    match version_of(program).await {
        Ok(version) => Found::at(program, Some(version)),
        Err(why) => {
            tracing::warn!(program = %program.display(), why, "kicad-ai-mcp did not answer");
            Found::Missing {
                message: Some(format!("{} is there but did not answer: {why}", program.display())),
            }
        }
    }
}

/// Asks with `--version`, which answers "name version" on either stream.
pub async fn version_of(program: &Path) -> Result<String, String> {
    let mut command = tamra_kicad::command(program);
    command.arg("--version").stdin(Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(ANSWER_LIMIT, command.output())
        .await
        .map_err(|_| "no answer in time".to_owned())?
        .map_err(|e| e.to_string())?;
    let text = [out.stdout, out.stderr].concat();
    let text = String::from_utf8_lossy(&text);
    let version = text.split_whitespace().find(|word| is_version(word));
    version
        .map(str::to_owned)
        .ok_or_else(|| "it named no version".to_owned())
}

/// Whether a version is at least another one. What follows the numbers does not count.
fn is_since(version: &str, other: [u32; 3]) -> bool {
    let numbers = version.split(['.', '-', '+']).map_while(|n| n.parse().ok());
    numbers.take(3).collect::<Vec<u32>>() >= other.to_vec()
}

fn is_version(word: &str) -> bool {
    let core = word.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<_> = core.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The one that `kicad-ai-mcp` is set up to use.
fn freerouting(config: Option<&Path>) -> Found {
    let Some(router) = Freerouting::configured(None, None, config) else {
        return Found::missing();
    };
    let noted = config
        .and_then(json::read::<Value>)
        .and_then(|c| Some(c.get("freeroutingVersion")?.as_str()?.to_owned()));
    let version = noted.or_else(|| version_in_path(&router.program));
    Found::at(&router.program, version)
}

fn reports(config: Option<&Path>) -> bool {
    let config: Option<Value> = config.and_then(json::read);
    config.is_some_and(|c| c.get("viewer") == Some(&Value::Bool(true)))
}

/// As in `freerouting-2.6.0.jar`, or a folder named like that.
fn version_in_path(path: &Path) -> Option<String> {
    let names = path.iter().rev().filter_map(|n| n.to_str());
    let named = names.filter(|n| n.to_ascii_lowercase().contains("freerouting"));
    named
        .flat_map(|n| n.trim_end_matches(".jar").trim_end_matches(".exe").split(['-', '_']))
        .map(|word| word.trim_start_matches('v'))
        .find(|word| is_version(word))
        .map(str::to_owned)
}

/// Whether Claude Code has the service, for every project or for one.
fn pcbparts(claude: Option<&Path>) -> Found {
    let config = claude.and_then(json::read::<Value>).unwrap_or_default();
    let has = |of: &Value| {
        let servers = of.get("mcpServers").and_then(Value::as_object);
        let mut addresses = servers
            .into_iter()
            .flat_map(|s| s.values())
            .filter_map(|s| s.get("url")?.as_str());
        addresses.any(|url| url.starts_with("https://pcbparts.dev/"))
    };
    let mut projects = config
        .get("projects")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|p| p.values());
    if has(&config) || projects.any(has) {
        Found::Ready {
            version: None,
            path: None,
            partial: false,
        }
    } else {
        Found::missing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_versions_from_names() {
        let of = |path: &str| version_in_path(Path::new(path));
        assert_eq!(of("/x/freerouting/freerouting-2.5.0.jar").as_deref(), Some("2.5.0"));
        assert_eq!(
            of("/x/freerouting/freerouting-cli-2.6.0-linux-x64/freerouting").as_deref(),
            Some("2.6.0")
        );
        assert_eq!(of("/home/me/1.2.3/freerouting/bin/freerouting"), None);
        assert!(is_version("0.24.0") && is_version("0.2.0-rc.1"));
        let has = |version| is_since(version, [0, 26, 0]);
        assert!(has("0.26.0") && has("0.100.1") && has("1.0.0") && has("0.26.0-rc.1"));
        assert!(!has("0.25.1") && !has("0.9.30"));
        assert!(!is_version("kicad-ai-mcp") && !is_version("1.2") && !is_version("1..2"));
    }

    #[test]
    fn finds_what_the_installer_set_up() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let program = file("router", "");
        let config = json(&[
            ("freerouting", program.to_str().unwrap()),
            ("freeroutingVersion", "2.6.0"),
        ]);
        let config = file("config.json", &format!("\u{feff}{config}"));
        assert_eq!(
            freerouting(Some(&config)),
            Found::at(&program, Some("2.6.0".to_owned()))
        );
        std::fs::remove_file(&program).unwrap();
        assert_eq!(freerouting(Some(&config)), Found::missing());

        assert_eq!(pcbparts(Some(&dir.path().join("none"))), Found::missing());
        let other = r#"{"mcpServers":{"pcbparts":{"url":"https://example.com/mcp"}}}"#;
        assert_eq!(pcbparts(Some(&file("a.json", other))), Found::missing());
        let project =
            r#"{"projects":{"/x":{"mcpServers":{"parts":{"type":"http","url":"https://pcbparts.dev/mcp"}}}}}"#;
        assert!(matches!(pcbparts(Some(&file("b.json", project))), Found::Ready { .. }));
    }

    #[tokio::test]
    async fn changes_only_whether_changes_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.json");
        let places = Places {
            kicad_ai_config: Some(file.clone()),
            ..Default::default()
        };
        let tools = Tools::looking_in(vec![], places);
        std::fs::write(&file, r#"{"freerouting":"/x","viewer":false}"#).unwrap();
        tools.report_unless_chosen().await.unwrap();
        assert!(!reports(Some(&file)));
        tools.set_live(true).await.unwrap();
        assert!(reports(Some(&file)) && tools.view().live);
        assert_eq!(json::read::<Value>(&file).unwrap()["freerouting"], "/x");
        std::fs::write(&file, "{ not json").unwrap();
        assert!(tools.set_live(false).await.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        std::fs::remove_file(&file).unwrap();
        tools.report_unless_chosen().await.unwrap();
        assert!(reports(Some(&file)));
    }

    #[test]
    fn installs_one_at_a_time() {
        let tools = Tools::nowhere();
        assert!(tools.begin_install(&Wanted::Freerouting));
        assert!(!tools.begin_install(&Wanted::Pcbparts));
        let view = serde_json::to_value(tools.view()).unwrap();
        assert_eq!(view["install"]["tool"], "freerouting");
        assert_eq!(view["install"]["state"], "running");
        tools.change_install(|i| i.outcome = Outcome::Done);
        assert!(tools.begin_install(&Wanted::Pcbparts));
    }

    fn json(fields: &[(&str, &str)]) -> Value {
        fields.iter().map(|(k, v)| ((*k).to_owned(), Value::from(*v))).collect()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn asks_kicad_ai_for_its_version() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, body: &str| {
            let path = dir.path().join(name);
            // The shell writes it: a file this process has open for writing could not run yet.
            let done = std::process::Command::new("sh")
                .args(["-c", r#"printf '#!/bin/sh\n%s\n' "$2" > "$1" && chmod 755 "$1""#, "sh"])
                .args([path.as_os_str(), body.as_ref()])
                .status();
            assert!(done.unwrap().success());
            path
        };
        let good = write("good", "echo kicad-ai-mcp 0.24.0 >&2");
        let nothing = dir.path().join("nothing");
        assert_eq!(
            kicad_ai(&[nothing.clone(), good.clone()]).await,
            Found::at(&good, Some("0.24.0".to_owned()))
        );
        assert_eq!(kicad_ai(&[nothing]).await, Found::missing());
        let Found::Missing { message } = kicad_ai(&[write("bad", "exit 1")]).await else {
            panic!("a broken one counts as missing");
        };
        assert!(message.unwrap().contains("named no version"));
    }
}
