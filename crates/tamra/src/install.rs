// SPDX-License-Identifier: GPL-3.0-or-later
//! Installs the tools for the AI assistant when the user asks for it. The work is done by the
//! installer of thingsvu-tools, from the package of its newest release. KiCad is not installed by
//! Tamra; it has its own installer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::fetch::{self, command, download, run, search_path, Say};

const RELEASES: &str = "https://github.com/bkrajendra/thingsvu-tools/releases";
const SUMS: &str = "SHA256SUMS.txt";
const PARTS_SERVICE: &str = "https://pcbparts.dev/mcp";
/// Freerouting can bring a Java runtime along, and a connection can be slow.
const LIMIT: Duration = Duration::from_secs(45 * 60);

/// What can be asked for. Nothing in it reaches a command line.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "tool", rename_all = "camelCase")]
pub enum Wanted {
    KicadAi { clients: Vec<Client> },
    Freerouting,
    Pcbparts,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Client {
    ClaudeCode,
    ClaudeDesktop,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    KicadAi,
    Freerouting,
    Pcbparts,
}

impl Wanted {
    pub fn tool(&self) -> Tool {
        match self {
            Self::KicadAi { .. } => Tool::KicadAi,
            Self::Freerouting => Tool::Freerouting,
            Self::Pcbparts => Tool::Pcbparts,
        }
    }

    /// `replace` gets a newer copy also where one is there.
    fn arguments(&self, replace: bool) -> Vec<String> {
        let options: &[(&str, &str)] = match self {
            Self::KicadAi { .. } => &[("--yes", "-Yes"), ("--no-parts-lookup", "-NoPartsLookup")],
            Self::Freerouting if replace => &[
                ("--freerouting-only", "-FreeroutingOnly"),
                ("--download-freerouting", "-DownloadFreerouting"),
            ],
            Self::Freerouting => &[("--freerouting-only", "-FreeroutingOnly")],
            Self::Pcbparts => &[],
        };
        let mut arguments: Vec<String> = options
            .iter()
            .map(|(unix, windows)| if cfg!(windows) { *windows } else { *unix }.to_owned())
            .collect();
        if let Self::KicadAi { clients } = self {
            let names: Vec<_> = clients
                .iter()
                .map(|client| match (client, cfg!(windows)) {
                    (Client::ClaudeCode, true) => "ClaudeCode",
                    (Client::ClaudeCode, false) => "claude-code",
                    (Client::ClaudeDesktop, true) => "ClaudeDesktop",
                    (Client::ClaudeDesktop, false) => "claude-desktop",
                })
                .collect();
            let (some, none) = if cfg!(windows) {
                ("-Clients", "-SkipClients")
            } else {
                ("--clients", "--skip-clients")
            };
            if names.is_empty() {
                arguments.push(none.to_owned());
            } else {
                arguments.extend([some.to_owned(), names.join(",")]);
            }
        }
        arguments
    }
}

/// Does the work, and tells `say` each line that a program writes meanwhile.
pub async fn install(wanted: &Wanted, replace: bool, say: Say<'_>) -> Result<(), String> {
    let work = async {
        if *wanted == Wanted::Pcbparts {
            return add_parts_service(say).await;
        }
        let dir = tempfile::Builder::new()
            .prefix("tamra-install.")
            .tempdir()
            .map_err(|e| format!("There is no place for the download: {e}"))?;
        let package = fetch_package(dir.path(), say).await?;
        let arguments = wanted.arguments(replace);
        run(installer(&package, &arguments), say).await
    };
    tokio::time::timeout(LIMIT, work)
        .await
        .unwrap_or_else(|_| Err("It took too long and was stopped.".to_owned()))
}

/// Gets the newest package, checks it and unpacks it. Returns the folder with the installer.
async fn fetch_package(dir: &Path, say: Say<'_>) -> Result<PathBuf, String> {
    say("Looking for the newest thingsvu-tools".to_owned());
    let address = format!("{RELEASES}/latest/download/{SUMS}");
    let sums = if fetch::keys().is_empty() {
        let sums = dir.join(SUMS);
        download(&address, &sums, say).await?;
        std::fs::read_to_string(&sums).map_err(|e| e.to_string())?
    } else {
        fetch::signed(&address, dir, say).await?
    };
    let package = Package::in_sums(&sums, platform()).ok_or("The newest release has no package for this computer.")?;

    say(format!("Downloading thingsvu-tools {}", package.version));
    let archive = dir.join(&package.name);
    let address = format!("{RELEASES}/download/v{}/{}", package.version, package.name);
    download(&address, &archive, say).await?;
    fetch::check(&archive, &package.sum).await?;
    say("The checksum is right".to_owned());

    let files = dir.join("files");
    fetch::unpack(&archive, &files, say).await?;
    // The archives for macOS and Linux hold one folder, and the one for Windows may hold the files.
    let inner = std::fs::read_dir(&files)
        .map_err(|e| e.to_string())?
        .filter_map(|e| Some(e.ok()?.path()));
    let mut places = std::iter::once(files.clone()).chain(inner);
    places
        .find(|p| p.join(INSTALLER).is_file())
        .ok_or_else(|| "The package holds no installer.".to_owned())
}

const INSTALLER: &str = if cfg!(windows) { "install.ps1" } else { "install.sh" };

fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64" | "aarch64") => "windows-x64.zip",
        ("macos", _) => "macos-universal.tar.gz",
        ("linux", "x86_64") => "linux-x64.tar.gz",
        ("linux", "aarch64") => "linux-arm64.tar.gz",
        _ => "?",
    }
}

#[derive(Debug, PartialEq)]
struct Package {
    name: String,
    version: String,
    sum: String,
}

impl Package {
    /// The one for `platform` in the list of checksums, which also tells its version.
    fn in_sums(sums: &str, platform: &str) -> Option<Self> {
        sums.lines().find_map(|line| {
            let (sum, name) = line.split_once(char::is_whitespace)?;
            let name = name.trim().trim_start_matches('*');
            let version = name
                .strip_prefix("thingsvu-tools-v")?
                .strip_suffix(platform)?
                .strip_suffix('-')?;
            // Both become part of an address and of a file's name.
            let plain = version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
            (plain && sum.len() == 64).then(|| Self {
                name: name.to_owned(),
                version: version.to_owned(),
                sum: sum.to_ascii_lowercase(),
            })
        })
    }
}

fn installer(package: &Path, arguments: &[String]) -> Command {
    let script = package.join(INSTALLER);
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default();
        let mut shell = command(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        // Not with -File, which would pass a list as one text.
        let script = script.display().to_string().replace('\'', "''");
        shell
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
            ])
            .arg(format!("& '{script}' {}", arguments.join(" ")));
        return shell;
    }
    let mut shell = command("bash");
    shell.arg(script).args(arguments);
    shell
}

async fn add_parts_service(say: Say<'_>) -> Result<(), String> {
    let claude = claude_code().ok_or("Claude Code was not found.")?;
    let mut add = command(claude);
    add.args(["mcp", "add", "--scope", "user", "--transport", "http"])
        .args(["pcbparts", PARTS_SERVICE]);
    run(add, say).await
}

/// Claude Code's own program.
pub fn claude_code() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let found = std::env::split_paths(&search_path())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|p| p.is_file())?;
    // npm puts a script before the program, and stopping that would leave the program running.
    let behind = found.with_file_name("node_modules/@anthropic-ai/claude-code/bin/claude.exe");
    let is_script = found.extension().is_some_and(|e| e == "cmd");
    Some(if is_script && behind.is_file() { behind } else { found })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_package_and_its_version() {
        let sum = "D6".repeat(32);
        let sums = format!(
            "{0}  install.sh\n{0} *thingsvu-tools-v0.24.0-linux-arm64.tar.gz\n{0}  thingsvu-tools-v0.25.0-rc.1-linux-x64.tar.gz\n",
            sum
        );
        let found = Package::in_sums(&sums, "linux-x64.tar.gz").unwrap();
        assert_eq!(found.name, "thingsvu-tools-v0.25.0-rc.1-linux-x64.tar.gz");
        assert_eq!((found.version.as_str(), found.sum), ("0.25.0-rc.1", "d6".repeat(32)));
        assert_eq!(Package::in_sums(&sums, "windows-x64.zip"), None);
        let odd = format!("{sum}  thingsvu-tools-v../../x-linux-x64.tar.gz\n");
        assert_eq!(Package::in_sums(&odd, "linux-x64.tar.gz"), None);
        assert_eq!(
            Package::in_sums("00  thingsvu-tools-v1.0.0-linux-x64.tar.gz", "linux-x64.tar.gz"),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn asks_the_installer_for_what_was_chosen() {
        let arguments = |wanted: Wanted, replace| wanted.arguments(replace).join(" ");
        let both = vec![Client::ClaudeCode, Client::ClaudeDesktop];
        assert_eq!(
            arguments(Wanted::KicadAi { clients: both }, false),
            "--yes --no-parts-lookup --clients claude-code,claude-desktop"
        );
        assert_eq!(
            arguments(Wanted::KicadAi { clients: vec![] }, true),
            "--yes --no-parts-lookup --skip-clients"
        );
        assert_eq!(
            arguments(Wanted::Freerouting, true),
            "--freerouting-only --download-freerouting"
        );
    }
}
