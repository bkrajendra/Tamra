// SPDX-License-Identifier: GPL-3.0-or-later
//! Tamra's own updates. The newest release names its files in a list that the publisher signed. The
//! new program is put in the place of this one, which then ends and starts it. This one waits until
//! the new one answers, and otherwise puts itself back.
//!
//! It works the same for an installed copy and an unpacked one, as long as the user may write
//! to the folder it is in.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::{watch, Mutex, Notify};

use crate::app::{self, Address};
use crate::bridge::{create_private_dir, state_dir};
use crate::fetch::{self, Say};
use crate::json;
use crate::settings::Settings;

const RELEASES: &str = "https://github.com/bkrajendra/Tamra/releases";
const LIST: &str = "latest.json";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Between two looks, also when the last one failed.
const PAUSE: Duration = Duration::from_secs(60 * 60);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How long a new version may take until it answers.
const START_LIMIT: Duration = Duration::from_secs(20);
/// By then it is settled whether this version stays.
const SETTLED: Duration = Duration::from_secs(60);

pub struct Updates {
    /// What is replaced. `None` if this copy does not update itself.
    unit: Option<Unit>,
    view: watch::Sender<View>,
    working: Mutex<()>,
    swapped: std::sync::Mutex<Option<Swapped>>,
    ready: Notify,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum View {
    /// This copy was built from source, or for a test.
    Off,
    Unknown,
    Checking,
    /// There was none at the last look.
    Newest,
    Available {
        version: String,
    },
    Working {
        version: String,
        step: String,
    },
    Failed {
        message: String,
    },
    /// This is the first start after an update.
    Updated {
        version: String,
    },
}

/// What a release has, as the publisher signed it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Release {
    version: String,
    files: std::collections::BTreeMap<String, Published>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Published {
    name: String,
    sha256: String,
}

fn is_newer(version: &str) -> bool {
    let test = std::env::var("TAMRA_TEST_VERSION")
        .ok()
        .filter(|_| cfg!(debug_assertions));
    numbers(version) > numbers(test.as_deref().unwrap_or(env!("CARGO_PKG_VERSION")))
}

/// Only for plain versions: others are not offered as updates.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let parts: Option<Vec<u64>> = version.split('.').map(|n| n.parse().ok()).collect();
    parts?.try_into().ok()
}

/// What an update puts another in the place of: the program, or the whole app on macOS, where the
/// signature covers all of it.
#[derive(Debug, Clone, PartialEq)]
struct Unit {
    place: PathBuf,
    /// Where the program is in it. Empty if it is the program.
    inner: PathBuf,
}

impl Unit {
    fn of(program: &Path) -> Self {
        let app = program
            .ancestors()
            .nth(3)
            .filter(|p| p.extension().is_some_and(|e| e == "app"));
        match app {
            Some(app) => Self {
                place: app.to_owned(),
                inner: program.strip_prefix(app).unwrap_or(program).to_owned(),
            },
            None => Self {
                place: program.to_owned(),
                inner: PathBuf::new(),
            },
        }
    }

    fn program(&self) -> PathBuf {
        self.program_in(&self.place)
    }

    fn program_in(&self, place: &Path) -> PathBuf {
        if self.inner.as_os_str().is_empty() {
            place.to_owned()
        } else {
            place.join(&self.inner)
        }
    }

    /// The version before, which stays until the new one has proved itself.
    fn before(&self) -> PathBuf {
        let mut name = OsString::from(".");
        name.push(self.name());
        name.push(".old");
        self.place.with_file_name(name)
    }

    fn name(&self) -> OsString {
        self.place.file_name().unwrap_or_default().to_owned()
    }

    fn swap_for(&self, new: &Path) -> std::io::Result<()> {
        remove(&self.before())?;
        // Windows lets a running program be renamed, but not replaced.
        std::fs::rename(&self.place, self.before())?;
        std::fs::rename(new, &self.place).inspect_err(|_| {
            let _ = std::fs::rename(self.before(), &self.place);
        })
    }

    fn swap_back(&self) -> std::io::Result<()> {
        remove(&self.place)?;
        std::fs::rename(self.before(), &self.place)
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    let result = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The new version is in its place, and has to be started once this one has let go of everything.
#[derive(Debug)]
pub struct Swapped {
    unit: Unit,
    version: String,
}

/// What the next Tamra goes on with, so that the pages that are open find it.
#[derive(Debug, Serialize, Deserialize)]
pub struct Resume {
    pub address: Address,
    pub project: Option<PathBuf>,
    pub kicad_cli: Option<PathBuf>,
    /// The version that this follows, or that did not start.
    note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Note {
    Updated,
    DidNotStart { version: String },
}

impl Resume {
    pub fn new(address: Address, project: Option<PathBuf>, kicad_cli: Option<PathBuf>) -> Self {
        Self {
            address,
            project,
            kicad_cli,
            note: Note::Updated,
        }
    }

    /// Reads it once, so that a later start is an ordinary one.
    pub fn take() -> Option<Self> {
        let file = resume_file()?;
        let resume = json::read(&file);
        let _ = std::fs::remove_file(file);
        resume
    }

    fn start(&self, program: &Path) -> std::io::Result<Child> {
        let file = resume_file().ok_or_else(|| std::io::Error::other("no folder for the user's files"))?;
        json::write(&file, self)?;
        app::start(program, true)
    }
}

fn resume_file() -> Option<PathBuf> {
    Some(state_dir()?.join("resume.json"))
}

/// Starts the new version and waits for it. If it does not answer, the one before is started again.
/// Blocks. Nothing of this Tamra may be left: the next one takes over its port and its place.
pub fn hand_over(swapped: Swapped, mut resume: Resume) -> Result<(), String> {
    let Swapped { unit, version } = swapped;
    let program = unit.program();
    match resume.start(&program) {
        Ok(mut child) => {
            let mut alive = || child.try_wait().is_ok_and(|s| s.is_none());
            if app::wait_for(&resume.address, START_LIMIT, &mut alive) {
                return Ok(());
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        Err(error) => tracing::error!(%error, "the new version could not be started"),
    }
    tracing::error!(version, "the new version did not answer; going back");
    unit.swap_back()
        .map_err(|e| format!("Tamra {version} does not start, and the version before could not be put back: {e}"))?;
    resume.note = Note::DidNotStart { version };
    resume.start(&program).map(drop).map_err(|e| e.to_string())
}

impl Updates {
    /// `before` is what an update left for this Tamra.
    pub fn new(before: Option<&Resume>) -> Self {
        let made_for_it = cfg!(debug_assertions) || option_env!("TAMRA_UPDATES").is_some();
        let unit = (made_for_it && !fetch::keys().is_empty())
            .then(|| std::env::current_exe().and_then(|p| p.canonicalize()).ok())
            .flatten()
            .map(|program| Unit::of(&plain(program)));
        let view = match (before.map(|b| b.note.clone()), &unit) {
            (_, None) => View::Off,
            (None, _) => View::Unknown,
            (Some(Note::Updated), _) => View::Updated {
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            (Some(Note::DidNotStart { version }), _) => View::Failed {
                message: format!("Tamra {version} did not start, so this version was put back."),
            },
        };
        Self {
            unit,
            view: watch::Sender::new(view),
            working: Mutex::new(()),
            swapped: Default::default(),
            ready: Notify::new(),
        }
    }

    #[cfg(test)]
    pub fn off() -> Self {
        Self {
            unit: None,
            view: watch::Sender::new(View::Off),
            working: Mutex::new(()),
            swapped: Default::default(),
            ready: Notify::new(),
        }
    }

    pub fn view(&self) -> View {
        self.view.borrow().clone()
    }

    pub fn is_working(&self) -> bool {
        matches!(self.view(), View::Working { .. })
    }

    pub fn changes(&self) -> watch::Receiver<View> {
        self.view.subscribe()
    }

    /// Looks for a new version once a day while the settings say so. Runs until dropped.
    pub async fn keep_looking(&self, mut settings: watch::Receiver<Settings>) {
        let Some(unit) = &self.unit else { return };
        let tidy = async {
            #[cfg(windows)]
            if matches!(self.view(), View::Updated { .. }) {
                name_version_in_windows(unit).await;
            }
            tokio::time::sleep(SETTLED).await;
            if let Err(error) = remove(&unit.before()) {
                tracing::info!(%error, "the version before is still there");
            }
        };
        let look = async {
            if settings.borrow().check_updates {
                self.recall();
            }
            while settings.wait_for(|s| s.check_updates).await.is_ok() {
                let wait = DAY.saturating_sub(last_look().unwrap_or(DAY));
                tokio::select! {
                    () = tokio::time::sleep(wait) => {
                        self.look(false).await;
                        tokio::time::sleep(PAUSE).await;
                    }
                    _ = settings.changed() => {}
                }
            }
        };
        tokio::join!(tidy, look);
    }

    /// Offers what the last look found, also after a new start.
    fn recall(&self) {
        let found = look_file().and_then(|f| std::fs::read_to_string(f).ok());
        let found = found.map(|f| f.trim().to_owned()).filter(|v| is_newer(v));
        self.view.send_if_modified(|view| {
            let new = *view == View::Unknown && found.is_some();
            if let (true, Some(version)) = (new, found) {
                *view = View::Available { version };
            }
            new
        });
    }

    /// Looks for a new version now. Without `asked`, nothing is said about a failure.
    pub async fn look(&self, asked: bool) {
        let Ok(_alone) = self.working.try_lock() else { return };
        if self.unit.is_none() {
            return;
        }
        let before = self.view();
        if asked {
            self.view.send_replace(View::Checking);
        }
        let next = match newest().await {
            Ok(Release { version, .. }) => {
                note_look(&version);
                if is_newer(&version) {
                    View::Available { version }
                } else {
                    View::Newest
                }
            }
            Err(message) => {
                tracing::warn!(message, "could not look for a new version");
                if asked {
                    View::Failed { message }
                } else {
                    before
                }
            }
        };
        self.view.send_replace(next);
    }

    /// Puts the newest version in the place of this one. Then [`Self::swapped`] returns.
    pub async fn update(&self) {
        // The daily look may be under way.
        let _alone = self.working.lock().await;
        if matches!(self.view(), View::Working { .. }) {
            return;
        }
        let Some(unit) = &self.unit else { return };
        let step = |step: &str, version: &str| {
            self.view.send_replace(View::Working {
                version: version.to_owned(),
                step: step.to_owned(),
            });
        };
        let work = tokio::time::timeout(DOWNLOAD_LIMIT, replace(unit, &step));
        let result = work
            .await
            .unwrap_or_else(|_| Err("It took too long and was stopped.".to_owned()));
        match result {
            Ok(swapped) => {
                step("Starting again", &swapped.version);
                *self.swapped.lock().unwrap() = Some(swapped);
                self.ready.notify_one();
            }
            Err(message) => {
                tracing::warn!(message, "the update failed");
                self.view.send_replace(View::Failed { message });
            }
        }
    }

    /// Waits until a new version is in the place of this one.
    pub async fn swapped(&self) -> Swapped {
        loop {
            self.ready.notified().await;
            if let Some(swapped) = self.swapped.lock().unwrap().take() {
                return swapped;
            }
        }
    }
}

/// The list of installed apps in Windows names the version that the installer brought. Changes nothing
/// if this copy was not installed.
#[cfg(windows)]
async fn name_version_in_windows(unit: &Unit) {
    const ENTRY: &str =
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7E0B6D52-3C1B-4B0E-9C55-6B1F0E6C5A41}_is1";
    let entry = fetch::system("reg")
        .args(["query", ENTRY, "/v", "InstallLocation"])
        .output()
        .await;
    let Ok(entry) = entry else { return };
    let folder = unit
        .place
        .parent()
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .to_lowercase();
    let known = String::from_utf8_lossy(&entry.stdout).to_lowercase();
    if !entry.status.success() || !known.contains(&folder) {
        return;
    }
    for (name, value) in [
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_owned()),
        ("DisplayName", format!("Tamra {}", env!("CARGO_PKG_VERSION"))),
    ] {
        let mut set = fetch::system("reg");
        set.args(["add", ENTRY, "/v", name, "/d", &value, "/f"]);
        if let Err(error) = fetch::run(set, QUIET).await {
            tracing::warn!(error, "could not note the new version in Windows");
        }
    }
}

/// Windows writes the full form of a path with a prefix that not every program understands.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

fn releases() -> String {
    let test = std::env::var("TAMRA_TEST_RELEASES")
        .ok()
        .filter(|_| cfg!(debug_assertions));
    test.unwrap_or_else(|| RELEASES.to_owned())
}

const QUIET: Say<'static> = &|line| tracing::debug!(line, "updating");

async fn newest() -> Result<Release, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let address = format!("{}/latest/download/{LIST}", releases());
    let text = fetch::signed(&address, dir.path(), QUIET).await?;
    serde_json::from_str(&text).map_err(|e| format!("The list of the release cannot be read: {e}"))
}

async fn replace(unit: &Unit, step: &(dyn Fn(&str, &str) + Sync)) -> Result<Swapped, String> {
    step("Looking for the newest version", "");
    let release = newest().await?;
    let version = &release.version;
    // The new version need not look again at once, which would hide that it is new.
    note_look(version);
    if !is_newer(version) {
        return Err("There is no newer version.".to_owned());
    }
    if app::another_is_running() {
        return Err("Another Tamra is running in the background. Quit that one first.".to_owned());
    }
    let file = release
        .files
        .get(platform())
        .filter(|f| Path::new(&f.name).file_name() == Some(f.name.as_ref()))
        .ok_or_else(|| format!("Tamra {version} is not published for this computer."))?;

    // Beside the program, because only within one disk can it be moved in one step.
    let parent = unit.place.parent().unwrap_or(Path::new("."));
    let dir = tempfile::Builder::new()
        .prefix(".tamra-update.")
        .tempdir_in(parent)
        .map_err(|e| format!("Tamra may not write to {} ({e}). Download the new version from the releases page, or move Tamra to a folder of yours.", parent.display()))?;
    step("Downloading", version);
    let archive = dir.path().join(&file.name);
    let address = format!("{}/download/v{version}/{}", releases(), file.name);
    fetch::download(&address, &archive, QUIET).await?;
    step("Checking the download", version);
    fetch::check(&archive, &file.sha256).await?;
    let files = dir.path().join("files");
    fetch::unpack(&archive, &files, QUIET).await?;
    let name = if unit.inner.as_os_str().is_empty() {
        format!("tamra{}", std::env::consts::EXE_SUFFIX).into()
    } else {
        OsString::from("Tamra.app")
    };
    let new = find(&files, &name).ok_or("The download holds no Tamra for this kind of copy.")?;

    // Finds out whether it runs here at all, before anything is replaced.
    let answer = fetch::command(unit.program_in(&new))
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output();
    let answer = tokio::time::timeout(START_LIMIT, answer).await;
    let answer = answer.map_err(|_| "Tamra did not answer.".to_owned());
    let answer = answer.and_then(|a| a.map_err(|e| e.to_string()));
    match answer {
        Ok(out) if String::from_utf8_lossy(&out.stdout).trim() == format!("tamra {version}") => {}
        Ok(out) => {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(format!("Tamra {version} does not run on this computer. {why}"));
        }
        Err(why) => return Err(format!("Tamra {version} does not run on this computer: {why}")),
    }

    unit.swap_for(&new)
        .map_err(|e| format!("Tamra could not be replaced: {e}. Close every Tamra and try again."))?;
    tracing::info!(version, "the new version is in place");
    Ok(Swapped {
        unit: unit.clone(),
        version: version.clone(),
    })
}

/// The files are in the archive's top folder or right in it.
fn find(files: &Path, name: &OsString) -> Option<PathBuf> {
    let inner = std::fs::read_dir(files).ok()?.filter_map(|e| Some(e.ok()?.path()));
    std::iter::once(files.to_owned())
        .chain(inner)
        .map(|dir| dir.join(name))
        .find(|p| p.exists())
}

/// As the archives are named.
fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", _) => "windows-x64",
        ("macos", _) => "macos-universal",
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        _ => "?",
    }
}

/// Holds the version found last. Its time tells when that was.
fn look_file() -> Option<PathBuf> {
    Some(state_dir()?.join("looked-for-updates"))
}

fn last_look() -> Option<Duration> {
    let at = std::fs::metadata(look_file()?).ok()?.modified().ok()?;
    // A time that is still to come says nothing.
    SystemTime::now().duration_since(at).ok()
}

fn note_look(version: &str) {
    if let Some(file) = look_file() {
        if let Err(error) = note_in(&file, version) {
            tracing::warn!(file = %file.display(), %error, "could not note the time");
        }
    }
}

/// At the first start, the folder is not there yet.
fn note_in(file: &Path, version: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        create_private_dir(dir)?;
    }
    std::fs::write(file, version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_newer_plain_versions() {
        assert!(is_newer("999.0.0"));
        assert!(!is_newer(env!("CARGO_PKG_VERSION")));
        assert!(!is_newer("0.0.9") && !is_newer("999.0.0-rc.1") && !is_newer("999.0") && !is_newer(""));
        assert!(numbers("0.10.0") > numbers("0.9.9"));
    }

    #[test]
    fn notes_the_time_at_the_first_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/tamra/looked-for-updates");
        note_in(&file, "0.1.0").unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "0.1.0");
    }

    #[test]
    fn swaps_and_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let place = |name: &str| dir.path().join(name);
        let unit = Unit::of(&place("tamra"));
        assert_eq!(unit.program(), place("tamra"));
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        for (version, before) in [("two", "one"), ("three", "two")] {
            std::fs::write(place("tamra"), before).unwrap();
            std::fs::write(place("new"), version).unwrap();
            unit.swap_for(&place("new")).unwrap();
            assert_eq!(
                (read(place("tamra")), read(unit.before())),
                (version.into(), before.into())
            );
        }
        unit.swap_back().unwrap();
        assert_eq!(read(place("tamra")), "two");
        assert!(unit.swap_for(&place("none")).is_err());
        assert_eq!(read(place("tamra")), "two");
    }

    #[test]
    fn replaces_the_whole_app_on_macos() {
        let unit = Unit::of(Path::new("/Applications/Tamra.app/Contents/MacOS/tamra"));
        assert_eq!(unit.place, Path::new("/Applications/Tamra.app"));
        assert_eq!(
            unit.program(),
            Path::new("/Applications/Tamra.app/Contents/MacOS/tamra")
        );
        assert_eq!(unit.before(), Path::new("/Applications/.Tamra.app.old"));
        assert_eq!(Unit::of(Path::new("/opt/x/tamra")).place, Path::new("/opt/x/tamra"));
    }
}
