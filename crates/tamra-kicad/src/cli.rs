// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding `kicad-cli`. `thingsvu-tools` knows where to look; this keeps the reason each candidate
//! was passed over, so a missing KiCad can be explained.

use std::path::PathBuf;

use kicad_cli_runner::install::{identify, DiscoveryEnv};
use kicad_cli_runner::{CliError, KicadInstall};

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

/// The first `kicad-cli` that answers, `configured` ones first.
pub async fn find(configured: &[PathBuf]) -> Search {
    find_in(&DiscoveryEnv::from_process(), configured).await
}

async fn find_in(env: &DiscoveryEnv, configured: &[PathBuf]) -> Search {
    let mut search = Search::default();
    for path in configured.iter().filter(|p| !p.is_file()) {
        search.rejected.push((path.clone(), "there is no such file".into()));
    }
    for (cli, source) in env.candidates(configured) {
        let mut answer = identify(&cli, source).await;
        // On macOS the first run can sit behind a permission prompt until the time limit. Once the
        // prompt is answered, the next run is quick.
        if matches!(answer, Err(CliError::Timeout(_))) {
            tracing::warn!(cli = %cli.display(), "kicad-cli timed out; trying once more");
            answer = identify(&cli, source).await;
        }
        match answer {
            Ok(install) => {
                search.install = Some(install);
                return search;
            }
            Err(error) => {
                tracing::warn!(cli = %cli.display(), %error, "kicad-cli passed over");
                let mut why = error.to_string();
                if cfg!(target_os = "macos") && matches!(error, CliError::Timeout(_)) {
                    why.push_str(" (check for a macOS permission prompt, then start Tamra again)");
                }
                search.rejected.push((cli, why));
            }
        }
    }
    search
}

#[cfg(test)]
mod tests {
    use super::*;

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
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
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
}
