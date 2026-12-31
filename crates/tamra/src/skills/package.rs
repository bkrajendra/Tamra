// SPDX-License-Identifier: GPL-3.0-or-later
//! One skill as a folder of files: what may be in it, and what it says about itself.
//!
//! A package may come from anywhere, so the limits hold while it is read, and nothing of it is used
//! before all of it was checked.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::path::Path;

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{is_name, Id};
use crate::flow;

pub const SKILL: &str = "SKILL.md";
const TAMRA: &str = "tamra.json";

const KB: usize = 1024;
const SKILL_LIMIT: usize = 20 * KB;
const SKILL_ADVISED: usize = 10 * KB;
const FRONT_LIMIT: usize = 8 * KB;
const FILE_LIMIT: usize = 256 * KB;
const PACKAGE_LIMIT: usize = 2 * KB * KB;
const FILES: usize = 64;
/// Folders within folders, below the package.
const LEVELS: usize = 3;
/// How much of a folder is looked at, with what is skipped.
const ENTRIES: usize = 1000;
const DESCRIPTION_LIMIT: usize = 1024;

/// By the end of the name. They are no advice, and nobody should be led to run them.
const PROGRAMS: &[&str] = &[
    "app", "bash", "bat", "bin", "cjs", "cmd", "com", "command", "csh", "dll", "dylib", "exe", "fish", "hta", "jar",
    "js", "jse", "ksh", "lnk", "lua", "mjs", "msi", "php", "pl", "ps1", "psm1", "py", "pyc", "pyw", "rb", "reg", "scr",
    "sh", "so", "tcl", "ts", "vbe", "vbs", "wasm", "wsf", "zsh",
];

/// Why a package cannot be used.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    /// Within the package. `None` if it is about the whole.
    pub file: Option<String>,
    pub line: Option<u64>,
    pub why: String,
}

impl Problem {
    pub fn new(why: impl Into<String>) -> Self {
        Self {
            file: None,
            line: None,
            why: why.into(),
        }
    }

    fn of(file: &str, why: impl Into<String>) -> Self {
        Self {
            file: Some(file.to_owned()),
            ..Self::new(why)
        }
    }

    fn at(file: &str, line: u64, why: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            ..Self::of(file, why)
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.file, self.line) {
            (Some(file), Some(line)) => write!(f, "{file}, line {line}: {}", self.why),
            (Some(file), None) => write!(f, "{file}: {}", self.why),
            _ => f.write_str(&self.why),
        }
    }
}

/// The files of a package, by their path in it with `/` between the parts.
#[derive(Debug, Clone, Default)]
pub struct Files {
    kept: BTreeMap<String, Vec<u8>>,
    /// What was left out, and why.
    pub left_out: Vec<String>,
    count: usize,
    size: usize,
    /// All paths and folders in small letters, with how they are really written.
    seen: BTreeMap<String, String>,
}

impl Files {
    /// Reads a folder. Blocks.
    pub fn read(dir: &Path) -> Result<Self, Problem> {
        let mut files = Self::default();
        let mut entries = 0;
        files.walk(dir, "", &mut entries)?;
        Ok(files)
    }

    fn walk(&mut self, dir: &Path, inside: &str, entries: &mut usize) -> Result<(), Problem> {
        let unreadable = |e: std::io::Error| Problem::of(inside.trim_end_matches('/'), format!("cannot be read: {e}"));
        if inside.matches('/').count() > LEVELS {
            let folder = inside.trim_end_matches('/');
            return Err(Problem::of(folder, format!("more than {LEVELS} levels of folders")));
        }
        let mut found = vec![];
        for entry in std::fs::read_dir(dir).map_err(unreadable)? {
            *entries += 1;
            if *entries > ENTRIES {
                return Err(Problem::new("There are too many files in it."));
            }
            found.push(entry.map_err(unreadable)?);
        }
        // So that the same folder always gives the same reason.
        found.sort_by_key(std::fs::DirEntry::file_name);
        for entry in found {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                let shown = format!("{inside}{}", name.to_string_lossy());
                return Err(Problem::of(&shown, "the name is not proper Unicode"));
            };
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{inside}{name}");
            // Of the entry itself: a link is not followed.
            let kind = entry.file_type().map_err(unreadable)?;
            if kind.is_symlink() {
                return Err(Problem::of(&path, "links are not allowed in a skill"));
            } else if kind.is_dir() {
                self.walk(&entry.path(), &format!("{path}/"), entries)?;
            } else if kind.is_file() {
                self.add(&path, || std::fs::File::open(entry.path()))?;
            } else {
                return Err(Problem::of(&path, "is neither a file nor a folder"));
            }
        }
        Ok(())
    }

    /// Takes a file in if it may be part of a package. It is opened only if it is needed.
    pub fn add<R: Read>(&mut self, path: &str, open: impl FnOnce() -> std::io::Result<R>) -> Result<(), Problem> {
        self.check_path(path)?;
        self.count += 1;
        if self.count > FILES {
            return Err(Problem::new(format!("There are more than {FILES} files in it.")));
        }
        let end = path.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase());
        let end = end.as_deref().unwrap_or_default();
        if PROGRAMS.contains(&end) {
            self.left_out.push(format!("{path}: a program, which Tamra never runs"));
            return Ok(());
        }
        let limit = if path == SKILL { SKILL_LIMIT } else { FILE_LIMIT };
        let mut content = vec![];
        open()
            .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut content))
            .map_err(|e| Problem::of(path, format!("cannot be read: {e}")))?;
        if content.len() > limit {
            return Err(Problem::of(path, format!("larger than {} KB", limit / KB)));
        }
        self.size += content.len();
        if self.size > PACKAGE_LIMIT {
            let limit = PACKAGE_LIMIT / KB / KB;
            return Err(Problem::new(format!("It is larger than {limit} MB.")));
        }
        let picture = match end {
            "png" => content.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpg" | "jpeg" => content.starts_with(&[0xff, 0xd8, 0xff]),
            _ => false,
        };
        let text = std::str::from_utf8(&content).is_ok_and(|t| !t.contains('\0'));
        if content.starts_with(b"#!") {
            self.left_out.push(format!("{path}: a program, which Tamra never runs"));
        } else if text || picture {
            self.kept.insert(path.to_owned(), content);
        } else if [SKILL, TAMRA].contains(&path) {
            return Err(Problem::of(path, "is not text in UTF-8"));
        } else {
            self.left_out
                .push(format!("{path}: neither text in UTF-8 nor a PNG, JPEG or SVG"));
        }
        Ok(())
    }

    /// A package is copied and may be read on another system, so its names have to work on all.
    fn check_path(&mut self, path: &str) -> Result<(), Problem> {
        for part in path.split('/') {
            let odd = |c: char| c.is_control() || r#"\:*?"<>|"#.contains(c);
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_uppercase();
            let numbered = |of: &str| {
                let rest = stem.strip_prefix(of);
                rest.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
            };
            let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT");
            if part.is_empty() || part == ".." || part.ends_with(['.', ' ']) || part.contains(odd) || device {
                return Err(Problem::of(path, "the name does not work on every system"));
            }
        }
        let ends = path.match_indices('/').map(|(at, _)| at).chain([path.len()]);
        for part in ends.map(|end| &path[..end]) {
            let known = self.seen.entry(part.to_lowercase()).or_insert_with(|| part.to_owned());
            if known != part {
                let why = format!("differs from {known} only in capital letters");
                return Err(Problem::of(part, why));
            }
        }
        Ok(())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.kept
            .iter()
            .map(|(path, content)| (path.as_str(), content.as_slice()))
    }

    /// Of what was kept: this is what the assistant can get to read, and what the user allows.
    pub fn digest(&self) -> String {
        let mut hash = Sha256::new();
        for (path, content) in self.iter() {
            // With the lengths, so that nothing can move from a name into a content.
            for part in [path.as_bytes(), content] {
                hash.update((part.len() as u64).to_le_bytes());
                hash.update(part);
            }
        }
        tamra_core::hex(&hash.finalize())
    }

    /// Without the mark that some editors put before a text. `add` made sure that it is UTF-8.
    fn text(&self, path: &str) -> Option<&str> {
        let text = std::str::from_utf8(self.kept.get(path)?).ok()?;
        Some(text.trim_start_matches('\u{feff}'))
    }
}

/// What is known of a checked package.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    /// In one line, whatever the file has.
    pub description: String,
    pub license: Option<String>,
    pub compatibility: Option<String>,
    pub metadata: BTreeMap<String, String>,
    /// For people. Tamra goes by the digest.
    pub version: Option<String>,
    pub digest: String,
    /// Of `SKILL.md`, in bytes.
    pub size: usize,
    #[serde(skip)]
    pub hints: Hints,
    /// What its author should know, though the skill can be used.
    pub warnings: Vec<String>,
}

/// When Tamra suggests a skill by itself. Without any, the assistant can still pick it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hints {
    pub stages: Vec<flow::Id>,
    pub words: Vec<String>,
    pub when: When,
    /// The skills that this one cannot do without.
    pub with: BTreeSet<Id>,
    /// Those that say the opposite.
    pub conflicts: BTreeSet<Id>,
}

/// Facts of the design that have to be so. A condition that this Tamra does not know is an error,
/// because the skill would be suggested where it does not belong.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct When {
    pub copper_layers_at_least: Option<u32>,
    pub has_board: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TamraFile {
    #[allow(dead_code, reason = "checked before, and named here to be a known field")]
    schema: u32,
    version: Option<String>,
    stages: Vec<String>,
    words: Vec<String>,
    when: When,
    with: BTreeSet<Id>,
    conflicts: BTreeSet<Id>,
}

/// Checks the files of the skill in the folder `name`.
pub fn check(id: &Id, files: &Files) -> Result<Package, Problem> {
    if !is_name(&id.name) {
        return Err(Problem::new(format!(
            "“{}” is no name for a skill. Its folder has small letters, digits and single hyphens, and at most 64.",
            id.name
        )));
    }
    let text = files
        .text(SKILL)
        .ok_or_else(|| Problem::new("There is no SKILL.md in it."))?;
    let front = front(text)?;
    if front.name != id.name {
        let why = format!("the name is “{}”, but the folder is “{}”", front.name, id.name);
        return Err(Problem::of(SKILL, why));
    }
    let mut warnings = front.warnings;
    if text.len() > SKILL_ADVISED {
        warnings.push(format!(
            "SKILL.md is larger than {} KB. Move parts of it into references.",
            SKILL_ADVISED / KB
        ));
    }
    warnings.extend(files.left_out.iter().map(|what| format!("Left out: {what}")));
    let (version, hints) = files.text(TAMRA).map(|t| hints(id, t)).transpose()?.unwrap_or_default();
    Ok(Package {
        description: front.description,
        license: front.license,
        compatibility: front.compatibility,
        metadata: front.metadata,
        version,
        digest: files.digest(),
        size: text.len(),
        hints,
        warnings,
    })
}

#[derive(Default)]
struct Front {
    name: String,
    description: String,
    license: Option<String>,
    compatibility: Option<String>,
    metadata: BTreeMap<String, String>,
    warnings: Vec<String>,
}

/// Reads what stands between the two `---` at the top of `SKILL.md`.
fn front(text: &str) -> Result<Front, Problem> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim_end() != "---" {
        return Err(Problem::at(SKILL, 1, "has to begin with a line of three hyphens"));
    }
    let start = first.len();
    let mut end = start;
    let closed = lines.any(|line| {
        let closes = line.trim_end() == "---";
        end += if closes { 0 } else { line.len() };
        closes
    });
    if !closed {
        return Err(Problem::of(
            SKILL,
            "the line of three hyphens after the description is missing",
        ));
    }
    if end - start > FRONT_LIMIT {
        let why = format!("more than {} KB before the text", FRONT_LIMIT / KB);
        return Err(Problem::of(SKILL, why));
    }
    // An empty line for the first one, so that the lines in messages are those of the file.
    let yaml = format!("\n{}", &text[start..end]);

    // First the keys alone. This also finds what is broken or there twice, at any depth.
    let keys: BTreeMap<String, IgnoredAny> = parse(&yaml)?;
    #[derive(Deserialize)]
    struct Known {
        name: Option<String>,
        description: Option<String>,
        license: Option<String>,
        compatibility: Option<String>,
    }
    let known: Known = parse(&yaml)?;
    let mut front = Front {
        name: known.name.unwrap_or_default(),
        license: known.license,
        compatibility: known.compatibility,
        ..Front::default()
    };
    if front.name.is_empty() {
        return Err(Problem::of(SKILL, "has no name"));
    }
    let description = known.description.unwrap_or_default();
    front.description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if front.description.is_empty() {
        return Err(Problem::of(SKILL, "has no description"));
    }
    if front.description.chars().count() > DESCRIPTION_LIMIT {
        let why = format!("the description is longer than {DESCRIPTION_LIMIT} characters");
        return Err(Problem::of(SKILL, why));
    }
    if front.description.contains(char::is_control) {
        return Err(Problem::of(
            SKILL,
            "the description has characters that cannot be shown",
        ));
    }
    if keys.contains_key("metadata") {
        #[derive(Deserialize)]
        struct Metadata {
            metadata: Option<BTreeMap<String, String>>,
        }
        match parse::<Metadata>(&yaml) {
            Ok(found) => front.metadata = found.metadata.unwrap_or_default(),
            Err(_) => front
                .warnings
                .push("“metadata” is no flat list of texts and is ignored.".into()),
        }
    }
    if keys.contains_key("allowed-tools") {
        let why = "“allowed-tools” has no effect. Tamra decides what the assistant may do.";
        front.warnings.push(why.into());
    }
    let read = [
        "name",
        "description",
        "license",
        "compatibility",
        "metadata",
        "allowed-tools",
    ];
    let unknown = keys.keys().filter(|key| !read.contains(&key.as_str()));
    front
        .warnings
        .extend(unknown.map(|key| format!("“{}” is not known and is ignored.", key.escape_debug())));
    Ok(front)
}

fn parse<T: DeserializeOwned>(yaml: &str) -> Result<T, Problem> {
    let options = serde_saphyr::options! {
        // They could load or build something. None is needed here.
        reject_unsupported_tags: true,
        with_snippet: false,
    };
    serde_saphyr::from_str_with_options(yaml, options).map_err(|error| {
        let line = error.location().map(|at| at.line());
        let why = error.render_with_formatter(&serde_saphyr::UserMessageFormatter);
        // The line is said in our own way.
        let why = why.split(" at line ").next().unwrap_or_default().to_owned();
        Problem {
            line,
            ..Problem::of(SKILL, why)
        }
    })
}

/// Reads `tamra.json`.
fn hints(id: &Id, text: &str) -> Result<(Option<String>, Hints), Problem> {
    let broken = |e: serde_json::Error| Problem::at(TAMRA, e.line() as u64, e.to_string());
    #[derive(Deserialize)]
    struct Versioned {
        schema: u32,
    }
    let schema = serde_json::from_str::<Versioned>(text).map_err(broken)?.schema;
    if schema != 1 {
        let why = format!("has the schema {schema}, and this Tamra knows only 1");
        return Err(Problem::of(TAMRA, why));
    }
    let file: TamraFile = serde_json::from_str(text).map_err(broken)?;
    let mut stages = vec![];
    for name in &file.stages {
        let known = stage(name).ok_or_else(|| Problem::of(TAMRA, format!("“{name}” is no stage")))?;
        if !stages.contains(&known) {
            stages.push(known);
        }
    }
    if let Some(word) = file.words.iter().find(|word| !word.contains(char::is_alphanumeric)) {
        return Err(Problem::of(TAMRA, format!("“{word}” is no word")));
    }
    if file.conflicts.contains(id) {
        return Err(Problem::of(TAMRA, "names itself in “conflicts”"));
    }
    if let Some(both) = file.with.intersection(&file.conflicts).next() {
        let why = format!("has {both} in “with” and in “conflicts”");
        return Err(Problem::of(TAMRA, why));
    }
    let hints = Hints {
        stages,
        words: file.words,
        when: file.when,
        with: file.with,
        conflicts: file.conflicts,
    };
    Ok((file.version, hints))
}

pub fn stage(name: &str) -> Option<flow::Id> {
    Some(match name {
        "brief" => flow::Id::Brief,
        "parts" => flow::Id::Parts,
        "schematic" => flow::Id::Schematic,
        "board" => flow::Id::Board,
        "review" => flow::Id::Review,
        "files" => flow::Id::Files,
        _ => return None,
    })
}

#[cfg(test)]
pub mod tests {
    use super::super::Source;
    use super::*;

    /// A `SKILL.md` that is as short as it can be.
    pub fn skill(name: &str) -> String {
        format!("---\nname: {name}\ndescription: Does {name}. Use for tests.\n---\nText.\n")
    }

    pub fn files(all: &[(&str, &[u8])]) -> Result<Files, Problem> {
        let mut files = Files::default();
        for (path, content) in all {
            files.add(path, || Ok(*content))?;
        }
        Ok(files)
    }

    fn checked(all: &[(&str, &[u8])]) -> Result<Package, Problem> {
        check(&Id::new(Source::User, "a"), &files(all)?)
    }

    fn with_front(front: &str) -> Result<Package, Problem> {
        checked(&[(SKILL, format!("---\n{front}\n---\nText.").as_bytes())])
    }

    fn with_tamra(json: &str) -> Result<Package, Problem> {
        checked(&[(SKILL, skill("a").as_bytes()), (TAMRA, json.as_bytes())])
    }

    #[test]
    fn reads_what_a_skill_says_about_itself() {
        let text = "\u{feff}---\r\nname: a\r\ndescription: >\r\n  How to dräw: this.\r\n  Use when  drawing.\r\n\
                    license: MIT\r\nmetadata:\r\n  version: 1.10\r\nallowed-tools: Bash\r\nmodel: big\r\n---\r\nText.\r\n";
        let json = br#"{ "schema": 1, "version": "1.0.0", "stages": ["board", "board"], "words": ["buck"],
            "when": { "copperLayersAtLeast": 4 }, "with": ["tamra/b"], "conflicts": ["user/c"] }"#;
        let found = checked(&[(SKILL, text.as_bytes()), (TAMRA, json)]).unwrap();
        assert_eq!(found.description, "How to dräw: this. Use when drawing.");
        assert_eq!(found.license.as_deref(), Some("MIT"));
        assert_eq!(found.metadata["version"], "1.10");
        assert_eq!(found.version.as_deref(), Some("1.0.0"));
        assert_eq!(found.hints.stages, [flow::Id::Board]);
        assert_eq!(found.hints.when.copper_layers_at_least, Some(4));
        assert_eq!(found.hints.with, BTreeSet::from(["tamra/b".parse().unwrap()]));
        assert_eq!(found.warnings.len(), 2, "{:?}", found.warnings);

        let nested = with_front("name: a\ndescription: b\nmetadata:\n  x:\n    y: z").unwrap();
        assert!(nested.metadata.is_empty() && nested.warnings.len() == 1);
    }

    #[test]
    fn a_broken_skill_says_where() {
        let long = format!("name: a\ndescription: {}", "x".repeat(1025));
        let huge = format!("name: a\ndescription: b\nother: {}", "x".repeat(FRONT_LIMIT));
        for (front, line, why) in [
            ("name: a\nname: a\ndescription: b", Some(3), "duplicate"),
            ("name: a\ndescription: b\nx: { y: 1, y: 2 }", Some(4), "duplicate"),
            ("name: a\ndescription: b: c", Some(3), "mapping"),
            ("name: a\ndescription: !run b", Some(3), "tag"),
            ("name: [a]\ndescription: b", Some(2), ""),
            ("name: b\ndescription: b", None, "folder"),
            ("description: b", None, "no name"),
            ("name: a\ndescription: ' '", None, "no description"),
            ("name: a\ndescription: \"b\\ec\"", None, "cannot be shown"),
            (&long, None, "longer"),
            (&huge, None, "8 KB"),
        ] {
            let problem = with_front(front).unwrap_err();
            assert_eq!(problem.line, line, "{problem}");
            assert!(problem.why.contains(why), "{problem}");
            assert!(!problem.why.contains("Options"), "{problem}");
        }
        for text in ["", "Text.", "---\nname: a\ndescription: b\n"] {
            assert!(checked(&[(SKILL, text.as_bytes())]).is_err(), "{text}");
        }
        assert!(checked(&[("skill.md", skill("a").as_bytes())]).is_err());
        assert!(checked(&[(SKILL, b"---\nname: a\ndescription: \xff\n---\n")]).is_err());
    }

    #[test]
    fn tamra_json_is_taken_at_its_word() {
        assert_eq!(with_tamra(r#"{ "schema": 1 }"#).unwrap().hints, Hints::default());
        for (json, why) in [
            ("{", "EOF"),
            ("{}", "schema"),
            (r#"{ "schema": 2, "new": 1 }"#, "knows only 1"),
            (r#"{ "schema": 1, "stage": ["board"] }"#, "stage"),
            (r#"{ "schema": 1, "schema": 1 }"#, "duplicate"),
            (r#"{ "schema": 1, "stages": ["layout"] }"#, "layout"),
            (r#"{ "schema": 1, "words": ["-"] }"#, "word"),
            (r#"{ "schema": 1, "when": { "isRound": true } }"#, "isRound"),
            (r#"{ "schema": 1, "with": ["b"] }"#, "id"),
            (r#"{ "schema": 1, "conflicts": ["user/a"] }"#, "itself"),
            (
                r#"{ "schema": 1, "with": ["tamra/b"], "conflicts": ["tamra/b"] }"#,
                "tamra/b",
            ),
        ] {
            let problem = with_tamra(json).unwrap_err();
            assert_eq!(problem.file.as_deref(), Some(TAMRA));
            assert!(problem.why.contains(why), "{problem}");
        }
    }

    #[test]
    fn stages_are_those_of_the_flow() {
        for name in ["brief", "parts", "schematic", "board", "review", "files"] {
            assert_eq!(serde_json::to_value(stage(name).unwrap()).unwrap(), name);
        }
    }

    #[test]
    fn names_have_to_work_on_every_system() {
        for path in [
            "../x", "/x", "a//b", "a/", r"a\b", "a:b", "nul", "x/Con.md", "com1.txt", "a.", "a ", "a\nb",
        ] {
            assert!(files(&[(path, b"")]).is_err(), "{path}");
        }
        for pair in [["a.md", "A.md"], ["r/a.md", "R/b.md"], ["Ä.md", "ä.md"]] {
            assert!(files(&pair.map(|p| (p, &b""[..]))).is_err(), "{pair:?}");
        }
        assert!(files(&[("r/a.md", b""), ("r/b.md", b""), ("console.md", b""), ("ताम्र.md", b"")]).is_ok());
    }

    #[test]
    fn keeps_texts_and_pictures_and_no_programs() {
        let skill = skill("a");
        let found = files(&[
            (SKILL, skill.as_bytes()),
            ("a.png", b"\x89PNG\r\n\x1a\n\0"),
            ("a.svg", b"<svg/>"),
            ("fake.png", b"\x7fELF\0"),
            ("run.PY", b"print()"),
            ("run", b"#!/bin/sh"),
            ("data", b"\0"),
        ])
        .unwrap();
        let kept: Vec<&str> = found.iter().map(|(path, _)| path).collect();
        assert_eq!(kept, [SKILL, "a.png", "a.svg"]);
        assert_eq!(found.left_out.len(), 4);
    }

    #[test]
    fn limits_hold_while_reading() {
        let of = |size: usize| vec![b' '; size];
        assert!(files(&[(SKILL, &of(SKILL_LIMIT))]).is_ok());
        assert!(files(&[(SKILL, &of(SKILL_LIMIT + 1))]).is_err());
        assert!(files(&[("a.md", &of(FILE_LIMIT + 1))]).is_err());
        let names: Vec<String> = (0..=FILES).map(|n| format!("{n}.md")).collect();
        let many = |count: usize, content: &[u8]| {
            let all: Vec<_> = names[..count].iter().map(|n| (n.as_str(), content)).collect();
            files(&all).map(|_| ())
        };
        assert!(many(FILES, b"").is_ok() && many(FILES + 1, b"").is_err());
        let full = of(FILE_LIMIT);
        assert!(many(8, &full).is_ok() && many(9, &full).is_err());
        // Without an end, and the reader stops anyway.
        let mut endless = Files::default();
        assert!(endless.add("a.md", || Ok(std::io::repeat(b' '))).is_err());
    }

    #[test]
    fn the_digest_is_about_every_name_and_byte() {
        let digest = |all: &[(&str, &[u8])]| files(all).unwrap().digest();
        let one = digest(&[("a", b"bc"), ("d", b"")]);
        assert_eq!(one, digest(&[("d", b""), ("a", b"bc")]));
        assert_eq!(one.len(), 64);
        for other in [
            digest(&[("ab", b"c"), ("d", b"")]),
            digest(&[("a", b"bc")]),
            digest(&[("a", b"bd"), ("d", b"")]),
        ] {
            assert_ne!(one, other);
        }
    }

    #[test]
    fn a_folder_is_read_without_leaving_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a");
        let deep = root.join("1/2/3");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(SKILL), skill("a")).unwrap();
        std::fs::write(root.join(".git/config"), "x").unwrap();
        std::fs::write(deep.join("x.md"), "x").unwrap();
        let found = Files::read(&root).unwrap();
        let kept: Vec<&str> = found.iter().map(|(path, _)| path).collect();
        assert_eq!(kept, ["1/2/3/x.md", SKILL]);
        std::fs::create_dir(deep.join("4")).unwrap();
        assert!(Files::read(&root).is_err());
        std::fs::remove_dir(deep.join("4")).unwrap();
        #[cfg(unix)]
        for target in [dir.path().to_owned(), root.join(SKILL)] {
            std::os::unix::fs::symlink(target, root.join("link")).unwrap();
            assert!(Files::read(&root).unwrap_err().why.contains("links"));
            std::fs::remove_file(root.join("link")).unwrap();
        }
    }
}
