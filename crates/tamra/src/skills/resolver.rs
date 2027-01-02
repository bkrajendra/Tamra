// SPDX-License-Identifier: GPL-3.0-or-later
//! Chooses the skills to suggest for a turn, by fixed rules. The same input gives the same list.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::package::{Hints, Package, When};
use super::registry::{Found, Skill, State};
use super::Id;
use crate::flow;

/// How much is suggested for one turn: skills, and bytes of their `SKILL.md` together.
const MOST: usize = 6;
const MOST_BYTES: usize = 48 * 1024;

pub struct Input<'a> {
    pub stage: Option<flow::Id>,
    pub message: &'a str,
    pub facts: Facts,
    /// What the user attached to this message.
    pub attached: &'a [Id],
    /// What the user took off this message.
    pub without: &'a [Id],
    /// The skills of the role that works on the stage, the most important one first.
    pub role: &'a [Id],
    /// The user lets Tamra suggest skills by itself.
    pub suggest: bool,
}

/// What Tamra knows of the design without reading its content.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    pub copper_layers: Option<u32>,
    pub has_board: bool,
}

/// Nobody asks for anything.
#[cfg(test)]
pub const NOTHING: Input = Input {
    stage: None,
    message: "",
    facts: Facts {
        copper_layers: None,
        has_board: false,
    },
    attached: &[],
    without: &[],
    role: &[],
    suggest: true,
};

/// Why a skill was chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "why", content = "what", rename_all = "camelCase")]
pub enum Because {
    Attached,
    Stage(String),
    Project,
    Word(String),
    NeededBy(Id),
}

impl fmt::Display for Because {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attached => write!(f, "you chose it"),
            Self::Stage(stage) => write!(f, "for the {stage} stage"),
            Self::Project => write!(f, "the project asks for it"),
            Self::Word(word) => write!(f, "your message says ‘{word}’"),
            Self::NeededBy(id) => write!(f, "needed by {}", id.name),
        }
    }
}

/// Why a skill was left out that had a reason to be there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "why", content = "what", rename_all = "camelCase")]
pub enum LeftOut {
    Missing,
    Off,
    Waiting,
    Invalid,
    /// Tamra has no copy of it for the assistant.
    NoCopy,
    /// The project asked not to suggest it.
    OffHere,
    Contradicts(Id),
    /// The limits for one turn. The assistant can still open it from the catalogue.
    TooMuch,
}

impl fmt::Display for LeftOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "it is not there"),
            Self::Off => write!(f, "it is switched off"),
            Self::Waiting => write!(f, "you did not allow it yet"),
            Self::Invalid => write!(f, "it has a fault"),
            Self::NoCopy => write!(f, "Tamra could not keep a copy of it"),
            Self::OffHere => write!(f, "the project does not want it"),
            Self::Contradicts(id) => write!(f, "it contradicts {}", id.name),
            Self::TooMuch => write!(f, "left out, because there are enough others"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry<Reason> {
    pub id: Id,
    #[serde(flatten)]
    pub reason: Reason,
}

#[derive(Debug, Default, PartialEq)]
pub struct Choice {
    /// In the order to read them.
    pub offered: Vec<Entry<Because>>,
    pub left_out: Vec<Entry<LeftOut>>,
    /// Of those left out, what the user attached or the project wants, and what cannot be offered at
    /// all. The user is asked about these before the turn.
    pub ask: Vec<Id>,
}

/// Those that may be offered, and why another one may not.
fn usable<'a>(found: &'a Found, id: &Id) -> Result<&'a Package, LeftOut> {
    let skill = found.get(id).ok_or(LeftOut::Missing)?;
    match (skill.state, &skill.package) {
        (State::Off, _) => Err(LeftOut::Off),
        (State::Waiting, _) => Err(LeftOut::Waiting),
        (State::Active, Some(_)) if skill.copy.is_none() => Err(LeftOut::NoCopy),
        (State::Active, Some(package)) => Ok(package),
        _ => Err(LeftOut::Invalid),
    }
}

#[derive(Default)]
struct List<'a> {
    entries: Vec<(Entry<Because>, &'a Package)>,
    left_out: Vec<Entry<LeftOut>>,
    /// Never to be added.
    without: &'a [Id],
}

impl<'a> List<'a> {
    fn add(&mut self, id: &Id, package: &'a Package, reason: Because) {
        if !self.without.contains(id) && !self.entries.iter().any(|(e, _)| e.id == *id) {
            self.entries.push((Entry { id: id.clone(), reason }, package));
        }
    }

    fn leave_out(&mut self, id: &Id, reason: LeftOut) {
        if !self.left_out.iter().any(|e| e.id == *id) {
            self.left_out.push(Entry { id: id.clone(), reason });
        }
    }
}

pub fn choose<'a>(found: &'a Found, input: &Input<'a>) -> Choice {
    let mut list = List {
        without: input.without,
        ..List::default()
    };
    let mut ask = vec![];
    let off_here = |id: &Id| found.wishes.off.contains(id);

    // What was asked for by name. If it cannot be had, somebody has to hear of it.
    let mut attached: Vec<&Id> = input.attached.iter().collect();
    attached.sort();
    attached.dedup();
    for id in attached {
        match usable(found, id) {
            Ok(package) => list.add(id, package, Because::Attached),
            Err(why) => {
                list.leave_out(id, why);
                ask.push(id.clone());
            }
        }
    }
    if input.suggest {
        let stage = input.stage.map(stage_name).unwrap_or_default();
        for id in input.role {
            match usable(found, id) {
                Ok(package) if !holds(package.hints.when, input.facts) => {}
                Ok(_) if off_here(id) => list.leave_out(id, LeftOut::OffHere),
                Ok(package) => list.add(id, package, Because::Stage(stage.to_owned())),
                Err(_) => {}
            }
        }
        for id in found.wishes.wants.iter().filter(|id| !input.without.contains(id)) {
            match usable(found, id) {
                Ok(_) if off_here(id) => list.leave_out(id, LeftOut::OffHere),
                Ok(package) => list.add(id, package, Because::Project),
                Err(why) => {
                    list.leave_out(id, why);
                    if !ask.contains(id) {
                        ask.push(id.clone());
                    }
                }
            }
        }
        by_words(found, input, &mut list);
    }
    needed(found, &mut list);
    limit(&mut list);

    let offered: Vec<Entry<Because>> = list.entries.into_iter().map(|(entry, _)| entry).collect();
    // One way in is enough.
    list.left_out.retain(|e| !offered.iter().any(|o| o.id == e.id));
    Choice {
        offered,
        left_out: list.left_out,
        ask,
    }
}

/// Those whose words are in the message, first the ones for this stage.
fn by_words<'a>(found: &'a Found, input: &Input, list: &mut List<'a>) {
    let message = words(input.message);
    let said = |hints: &Hints| {
        hints
            .words
            .iter()
            .find(|word| contains(&message, &words(word)))
            .cloned()
    };
    let fits = |skill: &'a Skill| {
        let package = usable(found, &skill.id).ok()?;
        let hints = &package.hints;
        let word = said(hints).filter(|_| holds(hints.when, input.facts))?;
        let here = input.stage.is_some_and(|stage| hints.stages.contains(&stage));
        Some((!here, &skill.id, package, word))
    };
    let mut fitting: Vec<_> = found.skills.iter().filter_map(fits).collect();
    fitting.sort_by_key(|(elsewhere, id, ..)| (*elsewhere, *id));
    for (_, id, package, word) in fitting {
        if found.wishes.off.contains(id) {
            list.leave_out(id, LeftOut::OffHere);
        } else {
            list.add(id, package, Because::Word(word));
        }
    }
}

/// Adds what the chosen ones cannot do without, and what that needs in turn.
fn needed<'a>(found: &'a Found, list: &mut List<'a>) {
    let mut more: BTreeMap<Id, (Id, &Package)> = BTreeMap::new();
    let mut next: Vec<(Id, &Package)> = list.entries.iter().map(|(e, p)| (e.id.clone(), *p)).collect();
    let mut at = 0;
    while at < next.len() {
        let (by, package) = next[at].clone();
        at += 1;
        for id in &package.hints.with {
            if more.contains_key(id) || list.entries.iter().any(|(e, _)| e.id == *id) {
                continue;
            }
            match usable(found, id) {
                Ok(_) if found.wishes.off.contains(id) => list.leave_out(id, LeftOut::OffHere),
                Ok(package) => {
                    more.insert(id.clone(), (by.clone(), package));
                    next.push((id.clone(), package));
                }
                Err(why) => list.leave_out(id, why),
            }
        }
    }
    for (id, (by, package)) in more {
        list.add(&id, package, Because::NeededBy(by));
    }
}

/// Takes out what contradicts one further up, and then cuts the list from its end.
fn limit(list: &mut List) {
    let mut kept: Vec<(Entry<Because>, &Package)> = vec![];
    for (entry, package) in std::mem::take(&mut list.entries) {
        let other = kept.iter().find(|(other, theirs)| {
            theirs.hints.conflicts.contains(&entry.id) || package.hints.conflicts.contains(&other.id)
        });
        match other.map(|(other, _)| other.id.clone()) {
            Some(other) => list.leave_out(&entry.id, LeftOut::Contradicts(other)),
            None => kept.push((entry, package)),
        }
    }
    let mut bytes = 0;
    let fitting = kept.iter().take(MOST).take_while(|(_, package)| {
        bytes += package.size;
        bytes <= MOST_BYTES
    });
    let fitting = fitting.count();
    for (entry, _) in kept.split_off(fitting) {
        list.leave_out(&entry.id, LeftOut::TooMuch);
    }
    list.entries = kept;
}

fn holds(when: When, facts: Facts) -> bool {
    let layers = when
        .copper_layers_at_least
        .is_none_or(|least| facts.copper_layers.is_some_and(|layers| layers >= least));
    layers && when.has_board.is_none_or(|has| has == facts.has_board)
}

/// In small letters, without what stands between them.
fn words(text: &str) -> Vec<String> {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

/// Whether `part` stands in `all`, in one piece. So `usb-c` fits `USB C` and does not fit `usb`.
fn contains(all: &[String], part: &[String]) -> bool {
    !part.is_empty() && all.windows(part.len()).any(|some| some == part)
}

/// As the stages are called in the window.
pub fn stage_name(stage: flow::Id) -> &'static str {
    match stage {
        flow::Id::Brief => "Brief",
        flow::Id::Parts => "Parts",
        flow::Id::Schematic => "Schematic",
        flow::Id::Board => "Board",
        flow::Id::Review => "Review",
        flow::Id::Files => "Files",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn id(text: &str) -> Id {
        text.parse().unwrap()
    }

    fn ids(all: &[&str]) -> Vec<Id> {
        all.iter().map(|text| id(text)).collect()
    }

    fn active(name: &str, hints: Hints) -> Skill {
        let package = Package {
            description: String::new(),
            license: None,
            compatibility: None,
            metadata: Default::default(),
            version: None,
            digest: String::new(),
            size: 1024,
            hints,
            warnings: vec![],
        };
        Skill {
            id: id(name),
            state: State::Active,
            reasons: vec![],
            package: Some(package),
            folder: None,
            copy: Some("copy".into()),
        }
    }

    pub fn worded(name: &str, stages: &[flow::Id], words: &[&str]) -> Skill {
        let hints = Hints {
            stages: stages.to_vec(),
            words: words.iter().map(|w| (*w).to_owned()).collect(),
            ..Hints::default()
        };
        active(name, hints)
    }

    fn needing(name: &str, with: &[&str]) -> Skill {
        let with = with.iter().map(|text| id(text)).collect();
        active(
            name,
            Hints {
                with,
                ..Hints::default()
            },
        )
    }

    fn against(name: &str, conflicts: &[&str]) -> Skill {
        let conflicts = conflicts.iter().map(|text| id(text)).collect();
        active(
            name,
            Hints {
                conflicts,
                ..Hints::default()
            },
        )
    }

    fn found(skills: Vec<Skill>) -> Found {
        Found {
            skills,
            ..Found::default()
        }
    }

    fn offered(choice: &Choice) -> Vec<String> {
        let line = |e: &Entry<Because>| format!("{}: {}", e.id, e.reason);
        choice.offered.iter().map(line).collect()
    }

    fn left_out(choice: &Choice) -> Vec<String> {
        let line = |e: &Entry<LeftOut>| format!("{}: {}", e.id, e.reason);
        choice.left_out.iter().map(line).collect()
    }

    /// One for each step, with names that go the other way.
    fn all_steps() -> Found {
        let mut found = found(vec![
            worded("user/a", &[], &["buck"]),
            worded("user/b", &[flow::Id::Board], &["buck"]),
            active("user/c", Hints::default()),
            needing("user/d", &["user/a0", "user/a1", "user/a2"]),
            active("user/a0", Hints::default()),
            active("user/a1", Hints::default()),
            active("user/a2", Hints::default()),
            active("user/unasked", Hints::default()),
        ]);
        found.wishes.wants.insert(id("user/c"));
        found
    }

    #[test]
    fn each_step_comes_before_the_next() {
        let mut found = all_steps();
        let (attached, role) = (ids(&["user/d"]), ids(&["user/c"]));
        let input = Input {
            stage: Some(flow::Id::Board),
            message: "Place the Buck converter.",
            attached: &attached,
            role: &role,
            ..NOTHING
        };
        let choice = choose(&found, &input);
        let expected = [
            "user/d: you chose it",
            "user/c: for the Board stage",
            "user/b: your message says ‘buck’",
            "user/a: your message says ‘buck’",
            "user/a0: needed by d",
            "user/a1: needed by d",
        ];
        assert_eq!(offered(&choice), expected);
        assert_eq!(
            left_out(&choice),
            ["user/a2: left out, because there are enough others"]
        );
        assert_eq!(choice.ask, []);

        found.skills.reverse();
        assert_eq!(choose(&found, &input), choice);

        let quiet = choose(
            &found,
            &Input {
                suggest: false,
                ..input
            },
        );
        assert_eq!(
            offered(&quiet),
            [
                "user/d: you chose it",
                "user/a0: needed by d",
                "user/a1: needed by d",
                "user/a2: needed by d"
            ]
        );
        let wanted = choose(&found, &NOTHING);
        assert_eq!(offered(&wanted), ["user/c: the project asks for it"]);
    }

    #[test]
    fn words_are_whole_and_go_by_no_case() {
        for (word, message, fits) in [
            ("buck", "A BUCK, please", true),
            ("buck", "a bucket", false),
            ("usb-c", "Add USB C.", true),
            ("usb-c", "Add USB and C", false),
            ("usb c", "add usb-c", true),
            ("Lötstopp", "der LÖTSTOPP", true),
            ("buck", "", false),
        ] {
            let found = found(vec![worded("user/a", &[], &[word])]);
            let choice = choose(&found, &Input { message, ..NOTHING });
            assert_eq!(!choice.offered.is_empty(), fits, "{word} in {message}");
        }
    }

    #[test]
    fn facts_hold_back_a_suggestion_and_not_a_choice() {
        let mut layers = worded("user/a", &[], &["place"]);
        let when = When {
            copper_layers_at_least: Some(4),
            has_board: Some(true),
        };
        layers.package.as_mut().unwrap().hints.when = when;
        let found = found(vec![layers]);
        let one = ids(&["user/a"]);
        for (copper_layers, has_board, fits) in [
            (Some(4), true, true),
            (Some(6), true, true),
            (Some(2), true, false),
            (None, true, false),
            (Some(4), false, false),
        ] {
            let facts = Facts {
                copper_layers,
                has_board,
            };
            for input in [
                Input {
                    message: "place",
                    facts,
                    ..NOTHING
                },
                Input {
                    role: &one,
                    facts,
                    ..NOTHING
                },
            ] {
                assert_eq!(choose(&found, &input).offered.len(), usize::from(fits));
            }
            let attached = Input {
                attached: &one,
                facts,
                ..NOTHING
            };
            assert_eq!(choose(&found, &attached).offered.len(), 1);
        }
    }

    #[test]
    fn what_cannot_be_had_is_asked_about_only_if_somebody_wants_it() {
        let of = |name: &str, state| Skill {
            state,
            ..worded(name, &[], &["x"])
        };
        let mut found = found(vec![
            of("project/waiting", State::Waiting),
            of("user/invalid", State::Invalid),
            of("user/off", State::Off),
            Skill {
                copy: None,
                ..worded("user/uncopied", &[], &["x"])
            },
            needing("user/needs", &["user/off"]),
        ]);
        let all = ids(&[
            "project/waiting",
            "user/gone",
            "user/invalid",
            "user/off",
            "user/uncopied",
        ]);
        let silent = choose(
            &found,
            &Input {
                message: "x",
                role: &all,
                ..NOTHING
            },
        );
        assert_eq!(silent, Choice::default());

        let attached = choose(
            &found,
            &Input {
                attached: &all,
                ..NOTHING
            },
        );
        assert!(attached.offered.is_empty());
        assert_eq!(attached.ask, all);
        let expected = [
            "project/waiting: you did not allow it yet",
            "user/gone: it is not there",
            "user/invalid: it has a fault",
            "user/off: it is switched off",
            "user/uncopied: Tamra could not keep a copy of it",
        ];
        assert_eq!(left_out(&attached), expected);

        let needs = choose(
            &found,
            &Input {
                attached: &ids(&["user/needs"]),
                ..NOTHING
            },
        );
        assert_eq!(offered(&needs), ["user/needs: you chose it"]);
        assert_eq!(left_out(&needs), ["user/off: it is switched off"]);
        assert_eq!(needs.ask, []);

        found.wishes.wants.extend(all.clone());
        assert_eq!(choose(&found, &NOTHING).ask, all);
        assert_eq!(
            choose(
                &found,
                &Input {
                    attached: &all,
                    ..NOTHING
                }
            )
            .ask,
            all
        );
        assert_eq!(
            choose(
                &found,
                &Input {
                    suggest: false,
                    ..NOTHING
                }
            ),
            Choice::default()
        );
    }

    #[test]
    fn a_project_can_keep_a_skill_quiet_but_not_from_the_user() {
        let mut found = found(vec![worded("user/a", &[], &["x"]), needing("user/b", &["user/a"])]);
        found.wishes.off.insert(id("user/a"));
        let (a, b) = (ids(&["user/a"]), ids(&["user/b"]));
        for input in [
            Input {
                message: "x",
                ..NOTHING
            },
            Input { role: &a, ..NOTHING },
            Input {
                attached: &b,
                ..NOTHING
            },
        ] {
            let choice = choose(&found, &input);
            assert_eq!(left_out(&choice), ["user/a: the project does not want it"]);
            assert_eq!(choice.ask, []);
        }
        let choice = choose(
            &found,
            &Input {
                message: "x",
                attached: &a,
                ..NOTHING
            },
        );
        assert_eq!(offered(&choice), ["user/a: you chose it"]);
        assert!(choice.left_out.is_empty());
    }

    #[test]
    fn of_two_that_contradict_each_other_the_one_further_up_stays() {
        let (first, second) = (ids(&["user/b"]), ids(&["user/a"]));
        for skills in [
            vec![against("user/a", &["user/b"]), against("user/b", &[])],
            vec![against("user/a", &[]), against("user/b", &["user/a"])],
        ] {
            let input = Input {
                attached: &first,
                role: &second,
                ..NOTHING
            };
            let choice = choose(&found(skills), &input);
            assert_eq!(offered(&choice), ["user/b: you chose it"]);
            assert_eq!(left_out(&choice), ["user/a: it contradicts b"]);
        }
    }

    #[test]
    fn brings_what_is_needed_also_in_turn_and_ends_in_a_circle() {
        let found = found(vec![
            needing("user/a", &["user/c"]),
            needing("user/b", &["user/a"]),
            needing("user/c", &["user/b"]),
        ]);
        let choice = choose(
            &found,
            &Input {
                attached: &ids(&["user/a"]),
                ..NOTHING
            },
        );
        let expected = ["user/a: you chose it", "user/b: needed by c", "user/c: needed by a"];
        assert_eq!(offered(&choice), expected);
    }

    #[test]
    fn the_list_is_cut_from_its_end() {
        let sized = |name: &str, kb: usize| {
            let mut skill = active(name, Hints::default());
            skill.package.as_mut().unwrap().size = kb * 1024;
            skill
        };
        let names = ["user/a", "user/b", "user/c", "user/d", "user/e", "user/f", "user/g"];
        for (sizes, count) in [
            ([1, 1, 1, 1, 1, 1, 1], 6),
            ([20, 20, 8, 1, 1, 1, 1], 3),
            // The small one after it does not slip in, so that the order holds.
            ([20, 20, 9, 1, 1, 1, 1], 2),
        ] {
            let skills = names.iter().zip(sizes).map(|(name, kb)| sized(name, kb)).collect();
            let choice = choose(
                &found(skills),
                &Input {
                    attached: &ids(&names),
                    ..NOTHING
                },
            );
            assert_eq!(choice.offered.len(), count, "{sizes:?}");
            assert_eq!(choice.left_out.len(), names.len() - count);
        }
    }
}
