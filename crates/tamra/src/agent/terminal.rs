// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens a terminal window with a provider's own sign-in. What happens in it is between the user and
//! that program: Tamra reads nothing of it.

use std::path::Path;

/// Runs a program in a window of its own. `dir` is a place for a script, where one is needed.
#[cfg(windows)]
pub fn open(program: &Path, arguments: &[&str], _dir: &Path) -> Result<(), String> {
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let mut command = crate::fetch::system("cmd");
    command
        .env("TAMRA_PROGRAM", program)
        .env_remove("CLAUDECODE")
        // CON is the new window, also when Tamra itself runs in a terminal. The program's path comes
        // from the environment, so that nothing in it is taken for a part of the command.
        .raw_arg(format!(
            r#"/d /s /c "("%TAMRA_PROGRAM%" {} & pause) <CON >CON 2>CON""#,
            arguments.join(" ")
        ))
        .creation_flags(CREATE_NEW_CONSOLE);
    let started = command.spawn();
    started
        .map(drop)
        .map_err(|e| format!("The window could not be opened: {e}"))
}

#[cfg(unix)]
pub fn open(program: &Path, arguments: &[&str], dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let file = dir.join("sign-in.command");
    let write = || {
        std::fs::write(&file, script(program, arguments))?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700))
    };
    write().map_err(|e: std::io::Error| format!("{} could not be written: {e}", file.display()))?;
    let terminals: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("/usr/bin/open", &["-a", "Terminal"])]
    } else {
        &[
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-x"]),
            ("xterm", &["-e"]),
        ]
    };
    for (terminal, before) in terminals {
        let mut command = crate::fetch::command(terminal);
        command.args(*before).arg(&file).env_remove("CLAUDECODE");
        // Not in Tamra's group, so that it stays when Tamra is stopped with Ctrl+C.
        command.process_group(0);
        if command.spawn().is_ok() {
            return Ok(());
        }
    }
    Err("No terminal was found.".to_owned())
}

#[cfg(unix)]
fn script(program: &Path, arguments: &[&str]) -> String {
    let program = program.to_string_lossy().replace('\'', r"'\''");
    format!(
        "#!/bin/sh\n'{program}' {}\nprintf '\\nYou can close this window and go back to Tamra.\\n'\nread -r _\n",
        arguments.join(" ")
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn quotes_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("it's $(a) program");
        let done = std::process::Command::new("sh")
            .args([
                "-c",
                r#"printf '#!/bin/sh\necho "<$1 $2>"\n' > "$1" && chmod 755 "$1""#,
                "sh",
            ])
            .arg(&program)
            .status();
        assert!(done.unwrap().success());
        let out = std::process::Command::new("sh")
            .args(["-c", &script(&program, &["auth", "login"])])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.starts_with("<auth login>\n"), "{text}");
    }
}
