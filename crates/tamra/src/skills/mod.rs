// SPDX-License-Identifier: GPL-3.0-or-later
//! Skills: folders with a method for one kind of engineering work. docs/skill-system-spec.md is the
//! design.
//!
//! The [`registry`] finds packages and says which may be offered, the [`store`] keeps an exact copy
//! of those, the [`resolver`] chooses some for a turn, and [`texts`] tells the assistant. An [`offer`] is
//! all of that for one message. Nothing here knows a provider.

mod api;
pub mod offer;
pub mod package;
pub mod registry;
pub mod resolver;
pub mod roles;
pub mod store;
pub mod texts;

pub use api::routes;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Where a skill comes from. In the order of the letters, so that ids sort as they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// The open project. It may be a download, so the user has to allow its skills.
    Project,
    /// Part of the program.
    Tamra,
    /// A folder of the user's.
    User,
}

impl Source {
    const ALL: [Self; 3] = [Self::Project, Self::Tamra, Self::User];

    fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Tamra => "tamra",
            Self::User => "user",
        }
    }
}

/// Such as `tamra/schematic-drawing`. The source is part of it, so a project cannot pass its skill
/// off as one of Tamra's.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Id {
    pub source: Source,
    /// The name of the folder. Only that of a valid skill is known to be a proper name.
    pub name: String,
}

impl Id {
    pub fn new(source: Source, name: &str) -> Self {
        let name = name.to_owned();
        Self { source, name }
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.source.as_str(), self.name)
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.to_string()
    }
}

impl FromStr for Id {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parts = text.split_once('/').and_then(|(source, name)| {
            let source = Source::ALL.into_iter().find(|s| s.as_str() == source)?;
            is_name(name).then(|| Self::new(source, name))
        });
        parts.ok_or_else(|| {
            format!("“{text}” is no id of a skill. It has a source and a name, such as tamra/schematic-drawing.")
        })
    }
}

impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

/// Small letters and digits, with single hyphens between them.
fn is_name(name: &str) -> bool {
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    name.len() <= 64 && name.split('-').all(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_read_as_they_are_written_and_sort_the_same_way() {
        for text in ["tamra/power-supply", "user/a", "project/usb-3"] {
            assert_eq!(text.parse::<Id>().unwrap().to_string(), text);
        }
        for text in [
            "power",
            "tamra/",
            "tamra/A",
            "tamra/a--b",
            "tamra/-a",
            "tamra/../a",
            "other/a",
            "/a",
        ] {
            assert!(text.parse::<Id>().is_err(), "{text}");
        }
        assert!(is_name(&"a".repeat(64)) && !is_name(&"a".repeat(65)));
        let mut ids = ["user/a", "tamra/b", "project/c", "tamra/a"].map(|t| t.parse::<Id>().unwrap());
        ids.sort();
        assert_eq!(
            ids.map(|id| id.to_string()),
            ["project/c", "tamra/a", "tamra/b", "user/a"]
        );
    }
}
