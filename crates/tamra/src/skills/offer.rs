// SPDX-License-Identifier: GPL-3.0-or-later
//! What a turn is offered: the skills as they were when the user sent the message, and the choice.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::registry::Found;
use super::resolver::{Because, Choice, Entry, LeftOut};
use super::texts::{self, Handed};
use super::Id;
use crate::{flow, folders};

/// What the user chose for one message.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Wanted {
    /// The stage that is open above the chat. Without it, the first that is not done counts.
    pub stage: Option<flow::Id>,
    pub attached: Vec<Id>,
    /// Suggestions that the user took off.
    pub without: Vec<Id>,
}

#[derive(Debug, Default)]
pub struct Offer {
    pub found: Found,
    pub choice: Choice,
    pub stage: Option<flow::Id>,
    /// What the user added by hand.
    pub attached: Vec<Id>,
    /// How to set the board's rules for the chosen fab, where they allow more than it can make.
    pub rules: Option<String>,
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
    /// What was asked for and cannot be had, with the reason. What the project asks for counts only
    /// with the `first` message, so that the user is not asked again and again.
    pub fn missing(&self, first: bool) -> Vec<String> {
        let asked = self.choice.ask.iter().filter(|id| first || self.attached.contains(id));
        let reasons = asked.filter_map(|id| {
            let left_out = self.choice.left_out.iter().find(|entry| entry.id == *id)?;
            Some(format!("{}: {}", id.name, left_out.reason))
        });
        reasons.collect()
    }

    pub fn catalogue(&self) -> Option<String> {
        texts::catalogue(&self.found, self.stage)
    }

    /// What goes with the message, if there is something new. Notes in `told` what was handed over.
    pub fn attach(&self, told: &mut Told) -> Option<Attached> {
        let copies = self.found.skills.iter().filter_map(|skill| skill.copy.clone());
        told.copies.extend(copies);
        let rules = self.rules.as_deref();
        if let (None, Some(handed)) = (rules, &mut told.handed) {
            // They are set. If somebody loosens them, it has to be said again.
            handed.rules = None;
        }
        let (text, handed) = texts::attachment(&self.found, &self.choice, self.stage, rules, told.handed.as_ref())?;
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
