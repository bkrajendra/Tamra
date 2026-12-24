// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything Tamra knows about KiCad: finding `kicad-cli`, reading a project's files, and having
//! KiCad draw them.

pub mod cli;
pub mod export;
pub mod project;

pub use cli::{find, Search};
pub use kicad_cli_runner::KicadInstall;
pub use project::{Loaded, OpenError, Project, Unsaved};
