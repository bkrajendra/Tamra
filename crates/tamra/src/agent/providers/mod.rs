// SPDX-License-Identifier: GPL-3.0-or-later
//! The programs that Tamra can work with. A new one gets a folder here and a line in [`all`].

mod claude;
mod codex;
#[cfg(debug_assertions)]
pub mod fake;
mod talk;

use std::sync::Arc;

use super::Provider;

pub fn all() -> Vec<Arc<dyn Provider>> {
    #[cfg(debug_assertions)]
    if std::env::var_os("TAMRA_TEST_AGENT").is_some() {
        return vec![Arc::new(fake::Fake)];
    }
    vec![Arc::new(claude::Claude), Arc::new(codex::Codex)]
}
