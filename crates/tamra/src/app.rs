// SPDX-License-Identifier: GPL-3.0-or-later
//! Running without a terminal, as when Tamra is started from an icon.
//!
//! The program that was started leaves the work to a copy of itself in the background, opens the
//! browser and ends. So the icon can be used again, and then shows the copy that is running.

use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::bridge::{create_private_dir, state_dir};

/// How long Tamra stays when no page shows it and no agent works.
pub const IDLE_LIMIT: Duration = Duration::from_secs(10 * 60);
const START_LIMIT: Duration = Duration::from_secs(20);
const PROBE_LIMIT: Duration = Duration::from_secs(2);

/// How to reach the Tamra in the background. Only the user can read the file it is kept in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Address {
    pub port: u16,
    pub token: String,
}

impl Address {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?token={}", self.port, self.token)
    }

    /// Whether a Tamra with this key answers.
    fn answers(&self) -> bool {
        self.ask("GET", "recent").is_ok_and(|status| status == 200)
    }

    /// Gives the status of the answer.
    fn ask(&self, method: &str, what: &str) -> std::io::Result<u16> {
        let mut stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), PROBE_LIMIT)?;
        stream.set_read_timeout(Some(PROBE_LIMIT))?;
        write!(
            stream,
            "{method} /api/v1/{what} HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\nCookie: tamra_{0}={1}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            self.port, self.token
        )?;
        let mut status = [0; 12];
        stream.read_exact(&mut status)?;
        let code = status
            .strip_prefix(b"HTTP/1.1 ")
            .and_then(|c| std::str::from_utf8(c).ok());
        code.and_then(|c| c.parse().ok())
            .ok_or_else(|| std::io::Error::other("this is no answer of Tamra"))
    }
}

fn folder() -> std::io::Result<PathBuf> {
    state_dir().ok_or_else(|| std::io::Error::other("the system names no folder for the user's files"))
}

fn address_file(dir: &Path) -> PathBuf {
    dir.join("app.json")
}

fn running(dir: &Path) -> Option<Address> {
    let address: Address = serde_json::from_slice(&std::fs::read(address_file(dir)).ok()?).ok()?;
    address.answers().then_some(address)
}

/// Whether the Tamra in the background was started before `program` was built.
fn is_older_than(dir: &Path, program: &Path) -> bool {
    let time = |file: &Path| std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let older = time(&address_file(dir))
        .zip(time(program))
        .is_some_and(|(started, built)| started < built);
    older && running(dir).is_some()
}

/// Shows the Tamra in the background, after starting it if there is none. Blocks.
pub fn show() -> std::io::Result<()> {
    let dir = folder()?;
    if cfg!(debug_assertions) && is_older_than(&dir, &std::env::current_exe()?) {
        // It would serve the new page, which a debug build reads from the disk, without what the page needs.
        eprintln!("An older build of Tamra still runs. It is stopped first.");
        quit()?;
    }
    let address = match running(&dir) {
        Some(address) => {
            if let Err(error) = address.ask("POST", "started") {
                eprintln!("tamra: the running Tamra was not told of this start: {error}");
            }
            address
        }
        None => {
            start(&std::env::current_exe()?, false)?;
            let started = Instant::now();
            loop {
                if let Some(address) = running(&dir) {
                    break address;
                }
                if started.elapsed() > START_LIMIT {
                    let log = log_file(&dir);
                    return Err(std::io::Error::other(format!(
                        "it did not start; see {}",
                        log.display()
                    )));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    eprintln!("Tamra runs in the background. To stop it, choose Quit Tamra in its File menu.");
    if let Err(error) = opener::open_browser(address.url()) {
        eprintln!("tamra: could not start a browser ({error}); open {}", address.url());
    }
    Ok(())
}

/// Stops the Tamra in the background, if there is one, and waits until it is gone. Blocks.
pub fn quit() -> std::io::Result<()> {
    let dir = folder()?;
    let Some(address) = running(&dir) else {
        eprintln!("No Tamra runs in the background.");
        return Ok(());
    };
    if address.ask("POST", "quit")? == 409 {
        return Err(std::io::Error::other(
            "an agent is still working or has changes that are not saved; see to it in Tamra first",
        ));
    }
    let started = Instant::now();
    while Place::take_in(dir.clone())?.is_none() {
        if started.elapsed() > START_LIMIT {
            return Err(std::io::Error::other("it does not end"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Starts a Tamra in the background. With `resume` it goes on where one ended for an update.
pub fn start(program: &Path, resume: bool) -> std::io::Result<Child> {
    let mut command = Command::new(program);
    command
        .arg("background")
        .args(resume.then_some("--resume"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
    command.spawn()
}

/// Whether a Tamra answers there before the time is over, or `alive` tells that it ended.
pub fn wait_for(address: &Address, limit: Duration, alive: &mut dyn FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit && alive() {
        if address.answers() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Whether this process has the [`Place`].
static HERE: AtomicBool = AtomicBool::new(false);

pub fn another_is_running() -> bool {
    let taken = || Place::take().is_ok_and(|place| place.is_none());
    !HERE.load(Ordering::Relaxed) && taken()
}

/// The place of the one Tamra in the background. It is given up when dropped.
pub struct Place {
    dir: PathBuf,
    /// Locked as long as it is open, so that a crash leaves nothing behind.
    lock: File,
}

impl Place {
    /// `None` if another Tamra has it.
    pub fn take() -> std::io::Result<Option<Self>> {
        Self::take_in(folder()?)
    }

    fn take_in(dir: PathBuf) -> std::io::Result<Option<Self>> {
        create_private_dir(&dir)?;
        let lock = File::create(dir.join("app.lock"))?;
        match lock.try_lock() {
            Ok(()) => {
                HERE.store(true, Ordering::Relaxed);
                Ok(Some(Self { dir, lock }))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    pub fn log(&self) -> std::io::Result<File> {
        File::create(log_file(&self.dir))
    }

    /// Lets [`show`] find this Tamra.
    pub fn announce(&self, address: &Address) -> std::io::Result<()> {
        // Readable by the user only, and complete once it has its name.
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut file, address)?;
        file.persist(address_file(&self.dir))?;
        Ok(())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        HERE.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_file(address_file(&self.dir));
        // Closing the file is not enough while a program that is being started still has it too.
        let _ = self.lock.unlock();
    }
}

fn log_file(dir: &Path) -> PathBuf {
    dir.join("tamra.log")
}

/// Returns once there was no page, and no agent at work, for as long as `limit`.
pub async fn unused(mut uses: watch::Receiver<usize>, limit: Duration) {
    loop {
        if uses.wait_for(|n| *n == 0).await.is_err() {
            return;
        }
        tokio::select! {
            () = tokio::time::sleep(limit) => return,
            _ = uses.wait_for(|n| *n > 0) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_has_the_place_and_it_is_free_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place::take_in(dir.path().into()).unwrap().unwrap();
        assert!(Place::take_in(dir.path().into()).unwrap().is_none());
        // A port that was free a moment ago: nobody answers there.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let token = "key".to_owned();
        place.announce(&Address { port, token }).unwrap();
        assert_eq!(running(dir.path()), None);
        // As a program has it for a moment when it is started just then.
        let _inherited = place.lock.try_clone().unwrap();
        drop(place);
        assert!(!address_file(dir.path()).exists());
        assert!(Place::take_in(dir.path().into()).unwrap().is_some());
    }

    #[test]
    fn a_tamra_that_does_not_answer_is_not_an_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tamra");
        std::fs::write(&program, "").unwrap();
        assert!(!is_older_than(dir.path(), &program));
        let place = Place::take_in(dir.path().into()).unwrap().unwrap();
        let token = "key".to_owned();
        place.announce(&Address { port: 1, token }).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        File::options()
            .write(true)
            .open(&program)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(!is_older_than(dir.path(), &program));
    }

    #[tokio::test(start_paused = true)]
    async fn is_unused_only_after_the_whole_time_without_a_page() {
        let limit = Duration::from_secs(60);
        let pages = watch::Sender::new(0);
        let started = tokio::time::Instant::now();
        let waiting = tokio::spawn(unused(pages.subscribe(), limit));
        tokio::time::sleep(Duration::from_secs(50)).await;
        pages.send_replace(1);
        tokio::time::sleep(Duration::from_secs(500)).await;
        assert!(!waiting.is_finished());
        pages.send_replace(0);
        waiting.await.unwrap();
        assert_eq!(started.elapsed().as_secs(), 610);
    }
}
