// SPDX-License-Identifier: GPL-3.0-or-later
//! What works on each stage. A role is data and no program: one conversation takes them in turn.

use super::{Id, Source};
use crate::flow;

/// The skills of Tamra's that go with a stage, the most important one first.
pub fn skills(stage: flow::Id) -> Vec<Id> {
    let names: &[&str] = match stage {
        flow::Id::Brief => &["stage-brief"],
        flow::Id::Parts => &["stage-parts", "power-supply"],
        flow::Id::Schematic => &["stage-schematic", "schematic-drawing", "decoupling-ground"],
        flow::Id::Board => &["stage-board", "decoupling-ground"],
        flow::Id::Review => &["stage-review"],
        flow::Id::Files => &["stage-files", "first-board"],
    };
    names.iter().map(|name| Id::new(Source::Tamra, name)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::package::stage;
    use super::super::registry::embedded;
    use super::*;

    #[test]
    fn each_stage_has_a_skill_of_its_own_that_comes_first() {
        let built_in = embedded();
        for name in ["brief", "parts", "schematic", "board", "review", "files"] {
            let first = format!("stage-{name}");
            assert_eq!(skills(stage(name).unwrap())[0].name, first);
            assert!(built_in.contains_key(&first), "{first}");
        }
    }
}
