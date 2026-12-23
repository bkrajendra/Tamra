// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding `kicad-cli`. `thingsvu-tools` knows where to look; this keeps the reason each candidate
//! was passed over, so a missing KiCad can be explained.

use std::path::{Path, PathBuf};

use kicad_cli_runner::install::{identify, DiscoveryEnv};
use kicad_cli_runner::{CliError, InstallSource, KicadInstall};

#[derive(Debug, Default)]
pub struct Search {
    pub install: Option<KicadInstall>,
    /// Candidates that exist but did not answer, and why.
    pub rejected: Vec<(PathBuf, String)>,
}

impl Search {
    /// Why there is no install, for people to read.
    pub fn explanation(&self) -> String {
        if self.rejected.is_empty() {
            return "KiCad was not found. Install KiCad 10 or newer, or pass --kicad-cli <path>.".into();
        }
        let reasons: Vec<String> = self
            .rejected
            .iter()
            .map(|(cli, why)| format!("{}: {why}", cli.display()))
            .collect();
        format!("KiCad was found but did not answer. {}", reasons.join("; "))
    }
}

/// The `kicad-cli` to use: the first of `configured` that answers, else the newest one installed.
/// A machine can hold several KiCads, and an older one cannot read files a newer one saved, so
/// `KICAD_HOME` and `PATH` say where to look and not which to take.
pub async fn find(configured: &[PathBuf]) -> Search {
    find_in(&DiscoveryEnv::from_process(), configured).await
}

async fn find_in(env: &DiscoveryEnv, configured: &[PathBuf]) -> Search {
    let mut search = Search::default();
    for path in configured.iter().filter(|p| !p.is_file()) {
        search.rejected.push((path.clone(), "there is no such file".into()));
    }
    let asked: Vec<_> = env
        .candidates(configured)
        .into_iter()
        .map(|(cli, source)| (cli.clone(), tokio::spawn(async move { ask(&cli, source).await })))
        .collect();
    let mut found = Vec::new();
    for (cli, answer) in asked {
        match answer.await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(install) => found.push(install),
            Err(why) => {
                tracing::warn!(cli = %cli.display(), why, "kicad-cli passed over");
                search.rejected.push((cli, why));
            }
        }
    }
    let configured = found.iter().position(|i| i.source == InstallSource::Configured);
    search.install = match configured {
        Some(first) => Some(found.swap_remove(first)),
        None => newest(found),
    };
    search
}

/// The first of the newest, so that equal versions stay in the order they were found.
fn newest(found: Vec<KicadInstall>) -> Option<KicadInstall> {
    let version = |i: &KicadInstall| (i.version.major, i.version.minor, i.version.patch);
    found.into_iter().rev().max_by_key(version)
}

async fn ask(cli: &Path, source: InstallSource) -> Result<KicadInstall, String> {
    let mut answer = identify(cli, source).await;
    // On macOS the first run can sit behind a permission prompt until the time limit. Once the
    // prompt is answered, the next run is quick.
    if matches!(answer, Err(CliError::Timeout(_))) {
        tracing::warn!(cli = %cli.display(), "kicad-cli timed out; trying once more");
        answer = identify(cli, source).await;
    }
    answer.map_err(|error| {
        let mut why = error.to_string();
        if cfg!(target_os = "macos") && matches!(error, CliError::Timeout(_)) {
            why.push_str(" (check for a macOS permission prompt, then start Tamra again)");
        }
        why
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kicad_cli_runner::KicadVersion;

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

    #[tokio::test]
    async fn explains_a_configured_path_that_is_not_there() {
        let search = find_in(&DiscoveryEnv::default(), &["/nowhere/kicad-cli".into()]).await;
        assert!(search.install.is_none());
        assert!(search
            .explanation()
            .contains("/nowhere/kicad-cli: there is no such file"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn passes_over_a_broken_cli_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            write_script(&path, &format!("#!/bin/sh\n{body}\n"));
            path
        };
        let broken = script("broken", "echo nonsense");
        let good = script("good", "echo 'Version: 11.0.0-rc1-389-g9ab32ac040, release build'");
        let search = find_in(&DiscoveryEnv::default(), &[broken.clone(), good.clone()]).await;
        let install = search.install.unwrap();
        assert_eq!((install.cli, install.version.series()), (good, 11));
        assert_eq!(search.rejected[0].0, broken);
        assert!(search.rejected[0].1.contains("no version"));
    }

    #[test]
    fn takes_the_newest_install_whatever_order_they_are_found_in() {
        let install = |cli: &str, version: &str, source| KicadInstall {
            cli: cli.into(),
            version: KicadVersion::parse(version).unwrap(),
            source,
        };
        let found = vec![
            install("nightly", "10.99.0-5896-gd033635628", InstallSource::KicadHome),
            install("release", "11.0.0-rc1-260", InstallSource::StandardLocation),
            install("copy", "11.0.0-rc1-260", InstallSource::StandardLocation),
            install("old", "10.0.7", InstallSource::StandardLocation),
        ];
        assert_eq!(newest(found).unwrap().cli, PathBuf::from("release"));
        assert!(newest(vec![]).is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_configured_cli_wins_over_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, version: &str| {
            let path = dir.path().join(name).join("bin").join("kicad-cli");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            write_script(&path, &format!("#!/bin/sh\necho 'Version: {version}'\n"));
            path
        };
        let old = script("10.99", "10.99.0");
        let new = script("11.0", "11.0.0");
        let env = DiscoveryEnv {
            kicad_home: Some(dir.path().join("10.99")),
            fixed_locations: vec![new.clone()],
            ..DiscoveryEnv::default()
        };
        assert_eq!(find_in(&env, &[]).await.install.unwrap().cli, new);
        assert_eq!(
            find_in(&env, std::slice::from_ref(&old)).await.install.unwrap().cli,
            old
        );
    }
}
