// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything Tamra knows about KiCad: finding `kicad-cli`, reading a project's files, and having
//! KiCad draw them.

pub mod checks;
pub mod cli;
pub mod export;
pub mod nets;
pub mod project;
pub mod scene;
pub mod watch;

pub use cli::{find, Search};
pub use kicad_cli_runner::{freerouting::Freerouting, netlist::Netlist, KicadInstall};
pub use project::{Contents, Loaded, OpenError, Project, Unsaved};
