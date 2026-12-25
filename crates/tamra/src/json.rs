// SPDX-License-Identifier: GPL-3.0-or-later
//! Small files that hold JSON.

use std::path::Path;

use serde::{de::DeserializeOwned, Serialize};

/// `None` if the file is not there or not readable.
pub fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let text = std::fs::read_to_string(file).ok()?;
    // Windows PowerShell writes a byte-order mark before the text.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn write<T: Serialize + ?Sized>(file: &Path, value: &T) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    // Moved into place whole, because another program may be reading it.
    let new = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&new, value)?;
    new.persist(file)?;
    Ok(())
}
