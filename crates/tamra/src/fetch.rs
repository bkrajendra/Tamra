// SPDX-License-Identifier: GPL-3.0-or-later
//! Getting files from a release, and running the programs that this and an installation take.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;

/// Gets each line that a program writes.
pub type Say<'a> = &'a (dyn Fn(String) + Sync);

/// Who may sign a release: the key in use, and a spare for the day that one is lost. Without any,
/// Tamra does not update itself.
const KEYS: &[&str] = &[
    "U0yuTi9jvmbkM8+PyZWBFa/N8Wvpl/3HBanU5AvY0gFXZrItyXEV5nyl",
    "U0w08wK9Y8CV9VHOCWVMlVQ6OUsyUyU5uygId5kIOXP10DE0IxTwUmsA",
];

pub fn keys() -> Vec<String> {
    // For trying out updates, and not in a program that people get.
    if cfg!(debug_assertions) {
        if let Ok(key) = std::env::var("TAMRA_TEST_KEY") {
            return vec![key];
        }
    }
    KEYS.iter().map(|&k| k.to_owned()).collect()
}

/// Gets a text and the signature beside it, and gives the text only if one of the keys made that.
pub async fn signed(address: &str, dir: &Path, say: Say<'_>) -> Result<String, String> {
    let (text, signature) = (dir.join("signed"), dir.join("signed.minisig"));
    let of_signature = format!("{address}.minisig");
    download(address, &text, say).await?;
    download(&of_signature, &signature, say).await?;
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| e.to_string());
    let text = read(&text)?;
    verify(&text, &read(&signature)?, &keys())?;
    Ok(text)
}

fn verify(text: &str, signature: &str, keys: &[String]) -> Result<(), String> {
    let signature = Signature::decode(signature).map_err(|e| format!("The signature cannot be read: {e}"))?;
    let by = |key: &String| {
        let key = PublicKey::from_base64(key);
        key.is_ok_and(|key| key.verify(text.as_bytes(), &signature, false).is_ok())
    };
    if keys.iter().any(by) {
        Ok(())
    } else {
        Err("The list of the release is not signed by its publisher, so it was not used.".to_owned())
    }
}

/// Whether a file is the one that was published.
pub async fn check(file: &Path, sum: &str) -> Result<(), String> {
    let file = file.to_owned();
    let found = tokio::task::spawn_blocking(move || sha256(&file))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if found == sum {
        Ok(())
    } else {
        Err("The download does not match its published checksum, so it was not used.".to_owned())
    }
}

/// Unpacks a zip or a tar archive into a new folder.
pub async fn unpack(archive: &Path, to: &Path, say: Say<'_>) -> Result<(), String> {
    std::fs::create_dir(to).map_err(|e| e.to_string())?;
    let mut tar = system("tar");
    tar.arg("-xf").arg(archive).arg("-C").arg(to);
    run(tar, say).await
}

fn sha256(file: &Path) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(file)?, &mut hash)?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `curl` and `tar` come with Windows 10, macOS and nearly every Linux.
pub async fn download(address: &str, to: &Path, say: Say<'_>) -> Result<(), String> {
    let mut curl = system("curl");
    let here = cfg!(debug_assertions) && address.starts_with("http://127.0.0.1:");
    let only = if here { "=http" } else { "=https" };
    curl.args(["-fsSL", "--proto", only, "--proto-redir", only])
        .args(["--retry", "2", "--connect-timeout", "20", "-o"])
        .arg(to)
        .arg(address);
    run(curl, say).await.map_err(|e| format!("The download failed. {e}"))
}

/// Gets a document from the web, of at most `most` bytes.
pub async fn document(address: &str, to: &Path, most: u64) -> Result<(), String> {
    let mut curl = system("curl");
    curl.args(["-fsSL", "--globoff", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20", "--max-time", "120", "--max-filesize"])
        .arg(most.to_string())
        .arg("-o")
        .arg(to)
        .arg(address);
    run(curl, &|_| ())
        .await
        .map_err(|e| format!("The download failed. {e}"))
}

/// A program of the system. On Windows, others with the same name often come first, such as Git's
/// `tar`, which cannot read a zip file.
pub fn system(name: &str) -> Command {
    let root = std::env::var_os("SystemRoot").filter(|_| cfg!(windows));
    command(match root {
        Some(root) => PathBuf::from(root).join("System32").join(name).with_extension("exe"),
        None => PathBuf::from(name),
    })
}

pub fn command(program: impl AsRef<Path>) -> Command {
    let mut command = tamra_kicad::command(program.as_ref());
    command.env("PATH", search_path());
    command
}

/// The places to look for programs in. A program that is started from an icon on macOS or Linux does
/// not get the ones that the user's shell adds.
pub fn search_path() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let own = [".local/bin", ".claude/local", ".npm-global/bin"];
    let own = home.iter().flat_map(|home| own.iter().map(move |p| home.join(p)));
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"];
    let shared = shared.iter().filter(|_| cfg!(unix)).map(PathBuf::from);
    let all: Vec<_> = std::env::split_paths(&path).chain(own).chain(shared).collect();
    std::env::join_paths(all).unwrap_or(path)
}

/// The first program of one of these names in the places to look in.
pub fn find(names: &[&str]) -> Option<PathBuf> {
    std::env::split_paths(&search_path())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|p| p.is_file())
}

/// Runs a program to its end. What it wrote last tells why it failed.
pub async fn run(mut command: Command, say: Say<'_>) -> Result<(), String> {
    let name = command.as_std().get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{name} could not be started: {e}"))?;
    let last = std::sync::Mutex::new(String::new());
    let tell = |line: String| {
        last.lock().unwrap().clone_from(&line);
        say(line);
    };
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (_, _, status) = tokio::join!(lines(out, &tell), lines(err, &tell), child.wait());
    let status = status.map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let last = last.into_inner().unwrap();
    let last = last.trim_start_matches("ERROR: ");
    Err(if last.is_empty() {
        format!("{name} ended with {status}.")
    } else {
        last.to_owned()
    })
}

async fn lines(from: Option<impl AsyncRead + Unpin>, tell: Say<'_>) {
    let Some(from) = from else { return };
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    // Not as text at once: Windows programs may write in another encoding.
    while from.read_until(b'\n', &mut line).await.is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line).trim().to_owned();
        line.clear();
        if !text.is_empty() {
            tell(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_what_one_of_the_keys_signed() {
        const SIGNATURE: &str = "untrusted comment: signature from minisign secret key\n\
             RUSWD0xRa5ET4giTjspK9qY0/Qa27RU/F5PXdO+iHIU1bzVzG3JpDL8K50CB2OZ9ydhcVTLjVMXPD0bVtEmuqMpHb7GfJaRoEAM=\n\
             trusted comment: x\n\
             Z3d2dzliardgDE6gYVdLytP7QMv6GbcYmoUo+285VkE+BhDJEzQvvYyXL4nuRnmIXJjSTCh/NMF10bYv6xTUAg==";
        let good = "RWSWD0xRa5ET4mEbw9u7LVLMQMHqVQ5R+SvFuMX/Z+uieNVGPVV8ztDE".to_owned();
        let other = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3".to_owned();
        assert_eq!(verify("hi\n", SIGNATURE, &[other.clone(), good.clone()]), Ok(()));
        assert!(verify("ho\n", SIGNATURE, std::slice::from_ref(&good)).is_err());
        assert!(verify("hi\n", SIGNATURE, &[other]).is_err());
        assert!(verify("hi\n", SIGNATURE, &[]).is_err());
        assert!(verify("hi\n", "", &[good]).is_err());
    }

    #[test]
    fn can_read_its_own_keys() {
        for key in KEYS {
            assert!(PublicKey::from_base64(key).is_ok(), "{key}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn tells_what_a_program_wrote_and_why_it_failed() {
        let told = std::sync::Mutex::new(vec![]);
        let say = |line| told.lock().unwrap().push(line);
        let shell = |script: &str| {
            let mut shell = command("sh");
            shell.args(["-c", script]);
            shell
        };
        run(shell("echo one; echo; echo two"), &say).await.unwrap();
        assert_eq!(*told.lock().unwrap(), ["one", "two"]);
        let failed = run(shell("echo 'ERROR: no room' >&2; exit 3"), &say).await;
        assert_eq!(failed.unwrap_err(), "no room");
        assert!(run(shell("exit 3"), &say).await.unwrap_err().contains('3'));
        assert!(run(command("/no/such"), &say).await.is_err());
    }
}
