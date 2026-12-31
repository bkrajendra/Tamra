// SPDX-License-Identifier: GPL-3.0-or-later
//! What a turn is offered: the skills as they were when the user sent the message, and the choice.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::registry::Found;
use super::resolver::{Because, Choice, Entry, LeftOut};
use super::texts::{self, Handed};
use crate::{flow, folders};

#[derive(Debug, Default)]
pub struct Offer {
    pub found: Found,
    pub choice: Choice,
    pub stage: Option<flow::Id>,
}

/// What a conversation has been told about skills, kept with it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    /// What went with a message last.
    #[serde(default)]
    pub handed: Option<Handed>,
    /// The copies that the assistant may read without a question. It can come back to an old one.
    #[serde(default)]
    pub copies: BTreeSet<PathBuf>,
}

impl Told {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The names of the copies in the store.
    pub fn digests(&self) -> impl Iterator<Item = String> + '_ {
        let names = self.copies.iter().filter_map(|copy| copy.file_name());
        names.map(|name| name.to_string_lossy().into_owned())
    }
}

/// What went with a message, for the user to see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attached {
    /// Exactly what the assistant got.
    pub text: String,
    pub offered: Vec<Offered>,
    pub left_out: Vec<Entry<LeftOut>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offered {
    #[serde(flatten)]
    pub entry: Entry<Because>,
    /// What the assistant reads. If it did, a call of a tool tells.
    pub file: String,
    pub digest: String,
    pub version: Option<String>,
}

impl Offer {
    pub fn catalogue(&self) -> Option<String> {
        texts::catalogue(&self.found, self.stage)
    }

    /// What goes with the message, if there is something new. Notes in `told` what was handed over.
    pub fn attach(&self, told: &mut Told) -> Option<Attached> {
        let copies = self.found.skills.iter().filter_map(|skill| skill.copy.clone());
        told.copies.extend(copies);
        let (text, handed) = texts::attachment(&self.found, &self.choice, self.stage, told.handed.as_ref())?;
        told.handed = Some(handed);
        let offered = self.choice.offered.iter().filter_map(|entry| {
            let skill = self.found.get(&entry.id)?;
            let package = skill.package.as_ref()?;
            Some(Offered {
                entry: entry.clone(),
                file: folders::shown(&skill.copy.as_ref()?.join(super::package::SKILL)),
                digest: package.digest.clone(),
                version: package.version.clone(),
            })
        });
        Some(Attached {
            text,
            offered: offered.collect(),
            left_out: self.choice.left_out.clone(),
        })
    }
}
