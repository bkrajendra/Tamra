// SPDX-License-Identifier: GPL-3.0-or-later
//! Notices when the project's files are saved.
//!
//! The system's notices only say when to look. What changed is read from the files, so a notice that
//! is doubled, late, or lost does no harm.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use tamra_kicad::watch::{matters, scan, Files};
use tokio::sync::Notify;
use tokio::time::Instant;

/// How long the files must stay as they are before they are read.
const SETTLE: Duration = Duration::from_millis(300);
/// Files that never settle are read after this long all the same.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look without a notice, and where the system sends none.
const RECHECK: Duration = Duration::from_secs(10);
const RECHECK_ALONE: Duration = Duration::from_secs(2);

pub struct Watcher {
    dir: PathBuf,
    /// The files as last reported.
    seen: Files,
    noticed: Arc<Notify>,
    /// `None` where the system cannot watch the folder.
    system: Option<RecommendedWatcher>,
}

impl Watcher {
    /// Changes from here on are reported by [`Watcher::run`].
    pub fn new(dir: &Path) -> Self {
        let noticed = Arc::new(Notify::new());
        let system = watch(dir, noticed.clone())
            .inspect_err(|error| tracing::warn!(%error, "looking for saved changes every 2 s instead"))
            .ok();
        Self {
            dir: dir.to_owned(),
            seen: scan(dir),
            noticed,
            system,
        }
    }

    /// Calls `changed` each time files were saved and have settled. Runs until dropped.
    pub async fn run(mut self, changed: impl Fn()) {
        let recheck = if self.system.is_some() { RECHECK } else { RECHECK_ALONE };
        loop {
            let _ = tokio::time::timeout(recheck, self.noticed.notified()).await;
            let mut files = self.scan().await;
            if files == self.seen {
                continue;
            }
            let started = Instant::now();
            loop {
                tokio::time::sleep(SETTLE).await;
                let later = self.scan().await;
                let settled = later == files;
                files = later;
                if settled || started.elapsed() > PATIENCE {
                    break;
                }
            }
            if files != self.seen {
                tracing::debug!("the project's files changed");
                self.seen = files;
                changed();
            }
        }
    }

    async fn scan(&self) -> Files {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || scan(&dir))
            .await
            .unwrap_or_default()
    }
}

fn watch(dir: &Path, noticed: Arc<Notify>) -> notify::Result<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Reading a file is an event too on some systems, and Tamra reads them all.
        let worth_a_look = match &event {
            Ok(event) => {
                !event.kind.is_access()
                    && (event.need_rescan()
                        || event.paths.is_empty()
                        || event.paths.iter().any(|p| matters(p) || p.extension().is_none()))
            }
            Err(_) => true,
        };
        if worth_a_look {
            noticed.notify_one();
        }
    })?;
    watcher.watch(dir, RecursiveMode::Recursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn reports_a_save_once_and_only_when_it_is_finished() {
        let dir = tempfile::tempdir().unwrap();
        // The system names files by their real path.
        let root = dir.path().canonicalize().unwrap();
        let board = root.join("a.kicad_pcb");
        std::fs::write(&board, "(kicad_pcb)").unwrap();
        let reports = Arc::new(AtomicUsize::new(0));
        let watcher = Watcher::new(&root);
        let counted = reports.clone();
        let running = tokio::spawn(watcher.run(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        let reported = || reports.load(Ordering::SeqCst);
        let wait = async |n: usize| {
            let long = tokio::time::timeout(Duration::from_secs(20), async {
                while reported() < n {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            });
            assert!(long.await.is_ok(), "no report {n}");
        };

        // Written piece by piece, as a slow save is.
        let mut text = String::new();
        for _ in 0..16 {
            text.push_str("(segment)");
            std::fs::write(&board, &text).unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(reported(), 0, "read while it was being written");
        }
        wait(1).await;

        // Written beside the file and moved over it, as KiCad does.
        let beside = root.join("a.kicad_pcb.tmp");
        std::fs::write(&beside, "(kicad_pcb (version 1))").unwrap();
        std::fs::rename(&beside, &board).unwrap();
        wait(2).await;

        std::fs::write(root.join("a.kicad_prl"), "{}").unwrap();
        std::fs::read(&board).unwrap();
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert_eq!(reported(), 2);
        running.abort();
    }
}
