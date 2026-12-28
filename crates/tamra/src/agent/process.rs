// SPDX-License-Identifier: GPL-3.0-or-later
//! A program that is spoken to over its standard input and output, line by line, and stopped with
//! all that it started.

use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// The longest line that is taken. A tool can answer with a whole file.
const LONGEST: usize = 16 * 1024 * 1024;
/// How many lines may wait to be handled. After that the program has to wait.
const WAITING: usize = 64;
/// How much of what it writes for people is kept, to tell why it failed.
const TAIL: usize = 20;
/// How long it may take to accept a message.
const SEND_LIMIT: Duration = Duration::from_secs(10);
/// How long its output is still read once it is gone. Something it started can keep that open.
const LAST_WORDS: Duration = Duration::from_millis(500);
/// How long it gets to end by itself, for each way of asking.
const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq)]
pub enum Line {
    Text(String),
    TooLong,
}

pub struct Program {
    child: Child,
    input: Option<ChildStdin>,
    lines: mpsc::Receiver<Line>,
    tail: Arc<Mutex<VecDeque<String>>>,
    complaining: JoinHandle<()>,
    gone: bool,
    group: Group,
}

impl Program {
    pub fn start(mut command: Command) -> std::io::Result<Self> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Of its own, so that Ctrl+C in Tamra's terminal reaches Tamra first.
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.spawn()?;
        let group = Group::of(&child)?;
        let (to, lines) = mpsc::channel(WAITING);
        if let Some(out) = child.stdout.take() {
            tokio::spawn(async move { read(out, &to).await });
        }
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let (err, kept) = (child.stderr.take(), tail.clone());
        let complaining = tokio::spawn(async move {
            if let Some(err) = err {
                keep_tail(err, &kept).await;
            }
        });
        Ok(Self {
            input: child.stdin.take(),
            child,
            lines,
            tail,
            complaining,
            gone: false,
            group,
        })
    }

    /// Sends one message as a line.
    pub async fn send(&mut self, message: &serde_json::Value) -> std::io::Result<()> {
        let input = self.input.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let line = format!("{message}\n");
        let write = async {
            input.write_all(line.as_bytes()).await?;
            input.flush().await
        };
        tokio::time::timeout(SEND_LIMIT, write).await?
    }

    /// The next line, or `None` once the program is gone. Can be given up and called again.
    pub async fn next(&mut self) -> Option<Line> {
        if !self.gone {
            tokio::select! {
                biased;
                line = self.lines.recv() => return line,
                _ = self.child.wait() => self.gone = true,
            }
        }
        tokio::time::timeout(LAST_WORDS, self.lines.recv()).await.ok().flatten()
    }

    /// What it wrote last for people. For a program that is gone.
    pub async fn complaint(&mut self) -> Option<String> {
        // It may have ended before all of that was read.
        let _ = tokio::time::timeout(LAST_WORDS, &mut self.complaining).await;
        let tail = self.tail.lock().unwrap();
        let text = tail.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
        (!text.is_empty()).then_some(text)
    }

    /// Asks it to end, then ends it, and whatever it leaves behind.
    pub async fn stop(mut self) {
        // While it runs: afterwards nothing tells what it started.
        let mut family = self.group.family().await;
        drop(self.input.take());
        // Its output is not read any more, and must not hold it up.
        self.lines.close();
        if !self.ends().await && self.group.ask() {
            family.extend(self.group.family().await);
            self.ends().await;
        }
        self.group.kill(family).await;
        let _ = self.child.kill().await;
    }

    async fn ends(&mut self) -> bool {
        tokio::time::timeout(PATIENCE, self.child.wait()).await.is_ok()
    }
}

async fn read(from: impl AsyncRead + Unpin, to: &mpsc::Sender<Line>) {
    let mut from = BufReader::with_capacity(64 * 1024, from);
    let mut line = Vec::new();
    loop {
        let (taken, whole) = match from.fill_buf().await {
            Ok(chunk) if !chunk.is_empty() => {
                let end = chunk.iter().position(|b| *b == b'\n');
                let taken = end.map_or(chunk.len(), |at| at + 1);
                line.extend_from_slice(&chunk[..taken]);
                (taken, end.is_some())
            }
            _ => return,
        };
        from.consume(taken);
        if line.len() > LONGEST {
            let _ = to.send(Line::TooLong).await;
            return;
        }
        if whole {
            let text = String::from_utf8_lossy(&line).trim().to_owned();
            line.clear();
            if !text.is_empty() && to.send(Line::Text(text)).await.is_err() {
                return;
            }
        }
    }
}

async fn keep_tail(from: impl AsyncRead + Unpin, tail: &Mutex<VecDeque<String>>) {
    let (to, mut lines) = mpsc::channel(WAITING);
    let keep = async {
        while let Some(line) = lines.recv().await {
            let Line::Text(mut line) = line else { return };
            // On a boundary, which `truncate` insists on.
            let end = (0..=500.min(line.len())).rev().find(|i| line.is_char_boundary(*i));
            line.truncate(end.unwrap_or_default());
            let mut tail = tail.lock().unwrap();
            if tail.len() == TAIL {
                tail.pop_front();
            }
            tail.push_back(line);
        }
    };
    let reading = async move { read(from, &to).await };
    tokio::join!(reading, keep);
}

/// The program and what it started.
#[cfg(unix)]
struct Group(i32);

/// A process, and when it was started, which tells it from a later one with the same number.
#[cfg(unix)]
type Member = (i32, String);

#[cfg(unix)]
impl Group {
    fn of(child: &Child) -> std::io::Result<Self> {
        let id = child.id().and_then(|id| i32::try_from(id).ok());
        id.map(Self).ok_or_else(|| std::io::Error::other("it ended at once"))
    }

    /// Everything that descends from the program. Agents give the commands that they run a group of
    /// their own, so the group alone does not hold them.
    async fn family(&self) -> Vec<Member> {
        let all = processes().await;
        let mut found = vec![self.0];
        let mut at = 0;
        while at < found.len() {
            let parent = found[at];
            found.extend(all.iter().filter(|p| p.parent == parent).map(|p| p.id));
            at += 1;
        }
        let is_found = |p: &Process| p.id != self.0 && found.contains(&p.id);
        all.into_iter().filter(is_found).map(|p| (p.id, p.started)).collect()
    }

    /// Whether there is a way to ask the program to end.
    fn ask(&self) -> bool {
        signal(self.0, libc::SIGTERM);
        true
    }

    async fn kill(&self, family: Vec<Member>) {
        // The whole group.
        signal(-self.0, libc::SIGKILL);
        if family.is_empty() {
            return;
        }
        for process in processes().await {
            if family.contains(&(process.id, process.started)) {
                signal(process.id, libc::SIGKILL);
            }
        }
    }
}

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        signal(-self.0, libc::SIGKILL);
    }
}

#[cfg(unix)]
fn signal(to: i32, signal: i32) {
    // SAFETY: `kill` takes plain numbers and touches no memory of this process.
    unsafe { libc::kill(to, signal) };
}

#[cfg(unix)]
struct Process {
    id: i32,
    parent: i32,
    started: String,
}

/// All processes of the machine, or none if `ps` is not there.
#[cfg(unix)]
async fn processes() -> Vec<Process> {
    let mut ps = crate::fetch::system("ps");
    // One option each: in a list, all after the first `=` would be a heading.
    ps.args(["-A", "-o", "pid=", "-o", "ppid=", "-o", "lstart="])
        .env("LC_ALL", "C");
    let listed = tokio::time::timeout(PATIENCE, ps.kill_on_drop(true).output()).await;
    let Ok(Ok(listed)) = listed else {
        tracing::warn!("the running programs could not be listed");
        return vec![];
    };
    let of_line = |line: &str| {
        let mut parts = line.split_whitespace();
        Some(Process {
            id: parts.next()?.parse().ok()?,
            parent: parts.next()?.parse().ok()?,
            started: parts.collect::<Vec<_>>().join(" "),
        })
    };
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(of_line)
        .collect()
}

/// The program and what it started, held together by a job. Windows ends all of them with the job,
/// also when Tamra crashes.
#[cfg(windows)]
struct Group(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Group {
    fn of(child: &Child) -> std::io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        let process = child
            .raw_handle()
            .ok_or_else(|| std::io::Error::other("it ended at once"))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: a job without name and rights of its own takes null for both, the new handle is
        // owned from here on, and `limits` outlives the call that reads it with its true size.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let set = SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            // What the program started before this line stays outside, but it had no time for that.
            if set == 0 || AssignProcessToJobObject(job.as_raw_handle(), process) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self(job))
        }
    }

    async fn family(&self) -> Vec<()> {
        vec![]
    }

    /// Windows has no request to end that a program without a window would get.
    fn ask(&self) -> bool {
        false
    }

    async fn kill(&self, _: Vec<()>) {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: the handle is a job that is open as long as `self`.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn takes_lines_in_pieces_and_stops_at_one_that_is_too_long() {
        let (to, mut lines) = mpsc::channel(8);
        let text = std::io::Cursor::new(b"one\r\n\n  tw".to_vec());
        read(tokio::io::AsyncReadExt::chain(text, &b"o\nhalf"[..]), &to).await;
        assert_eq!(lines.recv().await, Some(Line::Text("one".into())));
        assert_eq!(lines.recv().await, Some(Line::Text("two".into())));
        assert!(lines.try_recv().is_err(), "a line without its end is none");

        let long = vec![b'x'; LONGEST + 2];
        read(&long[..], &to).await;
        assert_eq!(lines.recv().await, Some(Line::TooLong));
    }
}
