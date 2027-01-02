// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything Tamra knows about KiCad: finding `kicad-cli`, reading a project's files, and having
//! KiCad draw them.

pub mod checks;
pub mod cli;
pub mod export;
pub mod fab_rules;
pub mod keep;
mod lock;
pub mod nets;
pub mod pages;
pub mod project;
pub mod scene;
pub mod starter;
pub mod watch;

pub use cli::{find, Search};
pub use kicad_cli_runner::{freerouting::Freerouting, netlist::Netlist, KicadInstall};
pub use project::{Contents, Loaded, OpenError, Project, Unsaved};

/// A program to be started. All of them start here, because Windows otherwise opens a console window
/// for each one when Tamra runs in the background.
#[allow(clippy::disallowed_methods)]
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut command = tokio::process::Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
