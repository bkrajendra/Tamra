// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the skills of all sources, checks them and says which may be offered.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};

use super::package::{check, Files, Package, Problem, SKILL};
use super::store::Store;
use super::{Id, Source};
use crate::agent::is_inside;
use crate::render::short_hash;
use crate::{bridge, folders, json};

/// How many skills can be active, and how many are looked at in one folder.
const MOST: usize = 100;
const IN_PROJECT: &str = ".tamra/skills";
const WISHES: &str = ".tamra/skills.json";
const WISHES_LIMIT: u64 = 64 * 1024;

#[derive(RustEmbed)]
#[folder = "skills"]
struct Embedded;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Checked, and may be offered.
    Active,
    /// Switched off by the user, or one too many.
    Off,
    /// A project's skill whose exact text the user did not allow.
    Waiting,
    /// It cannot be used.
    Invalid,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: Id,
    pub state: State,
    /// Why it is in this state, where that needs a word.
    pub reasons: Vec<String>,
    /// `None` if it could not be read.
    pub package: Option<Package>,
    /// Where it comes from. `None` for one of Tamra's.
    pub folder: Option<PathBuf>,
    /// Where the assistant reads it. Only an active skill has one, and only if it could be written.
    pub copy: Option<PathBuf>,
}

/// What the user set for skills.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    pub off: BTreeSet<Id>,
    /// Folders with skills, or skills themselves, besides the one in Tamra's state folder.
    pub folders: Vec<PathBuf>,
}

/// What a project asks for in `.tamra/skills.json`. Tamra never writes that file.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wishes {
    schema: u32,
    pub wants: BTreeSet<Id>,
    /// Those that Tamra should not suggest here by itself.
    pub off: BTreeSet<Id>,
}

/// The skills at one time, by id.
#[derive(Debug, Default)]
pub struct Found {
    pub skills: Vec<Skill>,
    pub wishes: Wishes,
    /// What the user should hear that is not about one skill.
    pub notices: Vec<String>,
}

impl Found {
    pub fn get(&self, id: &Id) -> Option<&Skill> {
        self.skills.iter().find(|skill| skill.id == *id)
    }
}

type Checked = Result<(Files, Package), Problem>;

pub struct Registry {
    store: Store,
    /// Tamra's state folder. `None` when the system names no folder for the user.
    state: Option<PathBuf>,
    built_in: BTreeMap<String, Result<Files, Problem>>,
    /// The packages that were active when they were last looked at, by their folder.
    good: Mutex<HashMap<PathBuf, Package>>,
    /// Held while an approval is written.
    allowing: Mutex<()>,
}

impl Registry {
    pub fn of_user() -> Self {
        Self::with(Store::of_user(), bridge::state_dir(), embedded())
    }

    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self::with(Store::at(None), None, BTreeMap::new())
    }

    /// With Tamra's own skills, and copies in `dir`.
    #[cfg(test)]
    pub fn in_dir(dir: &Path) -> Self {
        Self::with(Store::at(Some(dir.join("skills-store"))), None, embedded())
    }

    fn with(store: Store, state: Option<PathBuf>, built_in: BTreeMap<String, Result<Files, Problem>>) -> Self {
        Self {
            store,
            state,
            built_in,
            good: Mutex::default(),
            allowing: Mutex::default(),
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Looks at all sources anew. `now` is in milliseconds since 1970. Blocks.
    pub fn look(&self, project: Option<&Path>, choices: &Choices, now: u64) -> Found {
        let mut found = Found::default();
        let mut all: Vec<(Id, Option<PathBuf>, Checked)> = vec![];
        for (name, files) in &self.built_in {
            let id = Id::new(Source::Tamra, name);
            let checked = files.as_ref().map_err(Clone::clone).and_then(|files| {
                let package = check(&id, files)?;
                Ok((files.clone(), package))
            });
            all.push((id, None, checked));
        }
        let mut folders = vec![];
        if let Some(state) = &self.state {
            folders.push((Source::User, state.join("skills"), true));
        }
        folders.extend(choices.folders.iter().map(|dir| (Source::User, dir.clone(), false)));
        if let Some(project) = project {
            let dir = project.join(IN_PROJECT);
            if is_inside(project, &dir) {
                folders.push((Source::Project, dir, true));
            } else if dir.exists() {
                found
                    .notices
                    .push(format!("{IN_PROJECT} leads out of the project and is ignored."));
            }
        }
        for (source, dir, ours) in folders {
            match packages(&dir, ours) {
                Ok(mut names) => {
                    if names.len() > MOST {
                        found.notices.push(format!(
                            "{} has {} skills. Only the first {MOST} are looked at.",
                            folders::shown(&dir),
                            names.len()
                        ));
                        names.truncate(MOST);
                    }
                    all.extend(names.into_iter().map(|(name, folder)| {
                        let id = Id::new(source, &name);
                        let checked = read(&id, &folder);
                        (id, Some(folder), checked)
                    }));
                }
                // Tamra's own folder and the one in a project need not be there.
                Err(error) if ours && error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    let dir = folders::shown(&dir);
                    found
                        .notices
                        .push(format!("The skills in {dir} cannot be read: {error}"));
                }
            }
        }
        if let Some(project) = project {
            match wishes(project) {
                Ok(wishes) => found.wishes = wishes,
                Err(why) => found.notices.push(why),
            }
        }
        let allowed = project.map(|project| self.allowed(project)).unwrap_or_default();
        self.judge(all, choices, &allowed, now, &mut found);
        found.skills.sort_by(|a, b| a.id.cmp(&b.id));
        found
    }

    fn judge(
        &self,
        all: Vec<(Id, Option<PathBuf>, Checked)>,
        choices: &Choices,
        allowed: &BTreeMap<String, String>,
        now: u64,
        found: &mut Found,
    ) {
        let mut good = self.good.lock().unwrap();
        let mut unwritten = None;
        let mut active = 0;
        let mut first: BTreeMap<Id, Option<PathBuf>> = BTreeMap::new();
        let mut doubles = vec![];
        let mut read = vec![];
        for (id, folder, checked) in all {
            let mut skill = Skill {
                id,
                state: State::Invalid,
                reasons: vec![],
                package: None,
                folder,
                copy: None,
            };
            if let Some(other) = first.get(&skill.id) {
                let other = other.as_deref().map(folders::shown).unwrap_or_default();
                skill
                    .reasons
                    .push(format!("There is one with the same name in {other}."));
                skill.package = checked.ok().map(|(_, package)| package);
                doubles.push(skill);
                continue;
            }
            first.insert(skill.id.clone(), skill.folder.clone());
            let files = match checked {
                Ok((files, package)) => {
                    skill.package = Some(package);
                    Some(files)
                }
                Err(problem) => {
                    // It may be in the middle of being saved.
                    let last = skill.folder.as_ref().and_then(|folder| good.get(folder));
                    skill.package = last.cloned();
                    skill.reasons.push(match last {
                        Some(_) => format!("The last good text is used, because of a fault: {problem}"),
                        None => problem.to_string(),
                    });
                    None
                }
            };
            read.push((skill, files));
        }

        let needs: BTreeMap<Id, BTreeSet<Id>> = read
            .iter()
            .filter_map(|(skill, _)| Some((skill.id.clone(), skill.package.as_ref()?.hints.with.clone())))
            .collect();
        for (mut skill, files) in read {
            if let Some(folder) = &skill.folder {
                good.remove(folder);
            }
            let Some(package) = &skill.package else {
                found.skills.push(skill);
                continue;
            };
            let is_allowed = allowed.get(&skill.id.name);
            skill.state = if needs_itself(&skill.id, &needs) {
                skill
                    .reasons
                    .push("Skills in “with” need each other in a circle.".into());
                State::Invalid
            } else if choices.off.contains(&skill.id) {
                State::Off
            } else if skill.id.source == Source::Project && is_allowed != Some(&package.digest) {
                skill.reasons.push(match is_allowed {
                    None => "The project brings it. Read it before you allow it.".into(),
                    Some(_) => "It has changed since you allowed it.".into(),
                });
                State::Waiting
            } else if active == MOST {
                let why = format!("Tamra offers at most {MOST} skills. Switch another one off first.");
                skill.reasons.push(why);
                State::Off
            } else {
                active += 1;
                State::Active
            };
            if skill.state == State::Active {
                skill.copy = match &files {
                    Some(files) => self.store.put(files, now).map_err(|e| unwritten = Some(e)).ok(),
                    None => self.store.get(&package.digest),
                };
                if let (Some(folder), Some(_)) = (&skill.folder, &skill.copy) {
                    good.insert(folder.clone(), package.clone());
                }
            }
            found.skills.push(skill);
        }
        // After the one that counts, which `Found::get` gives.
        found.skills.append(&mut doubles);
        if let Some(error) = unwritten {
            found.notices.push(format!(
                "Skills cannot be offered, because Tamra cannot keep a copy: {error}"
            ));
        }
    }

    /// The digests of a project's skills that the user allowed, by name. Not kept in the project,
    /// where a download could bring them along.
    fn allowed_file(&self, project: &Path) -> Option<PathBuf> {
        let id = short_hash(&[project.as_os_str().as_encoded_bytes()]);
        Some(self.state.as_ref()?.join("skills-allowed").join(format!("{id}.json")))
    }

    fn allowed(&self, project: &Path) -> BTreeMap<String, String> {
        self.allowed_file(project)
            .and_then(|file| json::read(&file))
            .unwrap_or_default()
    }

    /// Allows the text with this digest of a project's skill, or takes that back. Blocks.
    pub fn allow(&self, project: &Path, name: &str, digest: Option<&str>) -> Result<(), String> {
        let id: Id = format!("{}/{name}", Source::Project.as_str()).parse()?;
        if let Some(digest) = digest {
            let dir = project.join(IN_PROJECT);
            if !is_inside(project, &dir) {
                return Err("The project has no skills.".into());
            }
            let (_, package) = read(&id, &dir.join(name)).map_err(|problem| problem.to_string())?;
            if package.digest != digest {
                return Err("The skill has changed meanwhile. Read it again.".into());
            }
        }
        let _allowing = self.allowing.lock().unwrap();
        let mut allowed = self.allowed(project);
        match digest {
            Some(digest) => allowed.insert(id.name, digest.to_owned()),
            None => allowed.remove(name),
        };
        let file = self
            .allowed_file(project)
            .ok_or("This could not be kept: the system names no folder for the user's files.")?;
        json::write(&file, &allowed).map_err(|e| format!("This could not be kept: {e}"))
    }

    /// All texts of a skill, for the user to read: exactly those that its digest is about. Blocks.
    pub fn texts(&self, skill: &Skill) -> Result<Vec<(String, String)>, String> {
        let package = skill.package.as_ref().ok_or("The skill cannot be read.")?;
        let files = match skill.copy.as_ref().or(skill.folder.as_ref()) {
            Some(folder) => Files::read(folder),
            None => self
                .built_in
                .get(&skill.id.name)
                .cloned()
                .unwrap_or_else(|| Err(Problem::new("Tamra has no such skill."))),
        };
        let files = files.map_err(|problem| problem.to_string())?;
        if files.digest() != package.digest {
            return Err("The skill has changed meanwhile. Look at the list again.".into());
        }
        Ok(texts_of(&files))
    }

    /// The texts of a copy that a turn was given. Blocks.
    pub fn copied(&self, digest: &str) -> Option<Vec<(String, String)>> {
        let files = Files::read(&self.store.get(digest)?).ok()?;
        Some(texts_of(&files))
    }
}

fn texts_of(files: &Files) -> Vec<(String, String)> {
    let text = |content: &[u8]| std::str::from_utf8(content).ok().map(str::to_owned);
    let texts = files
        .iter()
        .filter_map(|(path, content)| Some((path.to_owned(), text(content)?)));
    texts.collect()
}

/// The skills that are part of the program.
pub fn embedded() -> BTreeMap<String, Result<Files, Problem>> {
    let mut all: BTreeMap<String, Result<Files, Problem>> = BTreeMap::new();
    for path in Embedded::iter() {
        let Some((name, inside)) = path.split_once('/') else {
            continue;
        };
        let Some(file) = Embedded::get(&path) else { continue };
        let files = all.entry(name.to_owned()).or_insert_with(|| Ok(Files::default()));
        if let Ok(some) = files {
            if let Err(problem) = some.add(inside, || Ok(&*file.data)) {
                *files = Err(problem);
            }
        }
    }
    all
}

/// The folders in `dir` that are skills, by name. In a folder that is `ours` each one is meant to be,
/// so that a fault can be told. Another one may have many things, or be a skill itself.
fn packages(dir: &Path, ours: bool) -> std::io::Result<Vec<(String, PathBuf)>> {
    let named = |path: PathBuf| {
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some((name, path))
    };
    // The user may have named it by a link, or with a dot at the end.
    let dir = if ours { dir.to_owned() } else { dir.canonicalize()? };
    if !ours && dir.join(SKILL).is_file() {
        return Ok(named(dir).into_iter().collect());
    }
    let mut found: Vec<_> = std::fs::read_dir(&dir)?
        .flatten()
        .filter_map(|entry| named(entry.path()))
        .filter(|(name, path)| !name.starts_with('.') && path.is_dir())
        .filter(|(_, path)| ours || path.join(SKILL).is_file())
        .collect();
    found.sort();
    Ok(found)
}

fn read(id: &Id, folder: &Path) -> Checked {
    let link = std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_symlink());
    if link {
        return Err(Problem::new(
            "The folder is a link. Add the folder that it leads to instead.",
        ));
    }
    let files = Files::read(folder)?;
    let package = check(id, &files)?;
    Ok((files, package))
}

/// Whether a skill comes back to itself by what it needs.
fn needs_itself(id: &Id, needs: &BTreeMap<Id, BTreeSet<Id>>) -> bool {
    let mut seen = BTreeSet::new();
    let mut next = vec![id];
    while let Some(at) = next.pop() {
        for needed in needs.get(at).into_iter().flatten() {
            if needed == id {
                return true;
            }
            if needs.contains_key(needed) && seen.insert(needed) {
                next.push(needed);
            }
        }
    }
    false
}

fn wishes(project: &Path) -> Result<Wishes, String> {
    let file = project.join(WISHES);
    if !file.exists() {
        return Ok(Wishes::default());
    }
    let because = |why: &dyn std::fmt::Display| format!("{WISHES} is ignored: {why}");
    if !is_inside(project, &file) || !file.is_file() {
        return Err(because(&"it is no file in the project"));
    }
    let mut text = String::new();
    std::fs::File::open(&file)
        .and_then(|file| file.take(WISHES_LIMIT + 1).read_to_string(&mut text))
        .map_err(|e| because(&e))?;
    if text.len() as u64 > WISHES_LIMIT {
        return Err(because(&"it is too large"));
    }
    let wishes: Wishes = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| because(&e))?;
    if wishes.schema != 1 {
        return Err(because(&"this Tamra knows only its schema 1"));
    }
    if wishes.wants.len() > MOST {
        return Err(because(&format!("it wants more than {MOST} skills")));
    }
    Ok(wishes)
}

#[cfg(test)]
pub mod tests {
    use super::super::package::tests::{files, skill};
    use super::*;

    /// A place for the user's files, and a project.
    struct Place {
        dir: tempfile::TempDir,
        registry: Registry,
        choices: Choices,
    }

    impl Place {
        fn new(built_in: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let state = dir.path().join("state");
            std::fs::create_dir_all(dir.path().join("project")).unwrap();
            let built_in = built_in.iter().map(|name| {
                let text = skill(name);
                ((*name).to_owned(), files(&[(SKILL, text.as_bytes())]))
            });
            let store = Store::at(Some(state.join("skills-store")));
            Self {
                registry: Registry::with(store, Some(state), built_in.collect()),
                dir,
                choices: Choices::default(),
            }
        }

        fn project(&self) -> PathBuf {
            self.dir.path().join("project")
        }

        fn write(&self, file: &str, text: &str) {
            let file = self.dir.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }

        fn look(&self) -> Found {
            self.registry.look(Some(&self.project()), &self.choices, 1)
        }

        fn states(&self) -> Vec<(String, State)> {
            let skills = self.look().skills.into_iter();
            skills.map(|s| (s.id.to_string(), s.state)).collect()
        }

        fn of(&self, id: &str) -> Skill {
            self.look().get(&id.parse().unwrap()).unwrap().clone()
        }
    }

    #[test]
    fn the_skills_that_come_with_tamra_have_no_fault() {
        for (name, files) in embedded() {
            let files = files.unwrap_or_else(|problem| panic!("{name}: {problem}"));
            let package = check(&Id::new(Source::Tamra, &name), &files).unwrap_or_else(|p| panic!("{name}: {p}"));
            assert_eq!(package.warnings, Vec::<String>::new(), "{name}");
        }
    }

    #[test]
    fn nothing_is_found_where_nothing_is() {
        let place = Place::new(&[]);
        let found = place.look();
        assert!(
            found.skills.is_empty() && found.notices.is_empty(),
            "{:?}",
            found.notices
        );
    }

    #[test]
    fn the_same_name_can_come_from_each_source() {
        let mut place = Place::new(&["a", "b"]);
        place.write("state/skills/a/SKILL.md", &skill("a"));
        place.write("project/.tamra/skills/a/SKILL.md", &skill("a"));
        place.write("project/skills/c/SKILL.md", &skill("c"));
        place.choices.off.insert("tamra/b".parse().unwrap());
        let expected = [
            ("project/a", State::Waiting),
            ("tamra/a", State::Active),
            ("tamra/b", State::Off),
            ("user/a", State::Active),
        ];
        assert_eq!(place.states(), expected.map(|(id, state)| (id.to_owned(), state)));
        for skill in place.look().skills {
            assert_eq!(skill.copy.is_some(), skill.state == State::Active);
            assert_eq!(place.registry.texts(&skill).unwrap()[0].0, SKILL);
        }
    }

    #[test]
    fn a_projects_skill_needs_a_yes_for_its_exact_text() {
        let place = Place::new(&[]);
        let file = "project/.tamra/skills/a/SKILL.md";
        place.write(file, &skill("a"));
        let waiting = place.of("project/a");
        let digest = waiting.package.unwrap().digest;
        assert!(place.registry.allow(&place.project(), "a", Some("other")).is_err());
        assert!(place.registry.allow(&place.project(), "../a", Some(&digest)).is_err());
        assert_eq!(place.of("project/a").state, State::Waiting);
        place.registry.allow(&place.project(), "a", Some(&digest)).unwrap();
        assert_eq!(place.of("project/a").state, State::Active);

        place.write("project/.tamra/skills/a/references/x.md", "Something else.");
        let changed = place.of("project/a");
        assert_eq!(changed.state, State::Waiting);
        assert!(changed.reasons[0].contains("changed"));
        assert!(place.registry.allow(&place.project(), "a", Some(&digest)).is_err());

        std::fs::remove_dir_all(place.project().join(".tamra/skills/a/references")).unwrap();
        assert_eq!(place.of("project/a").state, State::Active);
        place.registry.allow(&place.project(), "a", None).unwrap();
        assert_eq!(place.of("project/a").state, State::Waiting);
    }

    #[test]
    fn a_half_saved_file_leaves_the_last_good_one_in_place() {
        let place = Place::new(&[]);
        let file = "state/skills/a/SKILL.md";
        place.write(file, "---\nname: a\n");
        let broken = place.of("user/a");
        assert_eq!((broken.state, broken.copy), (State::Invalid, None));
        assert!(broken.reasons[0].starts_with(SKILL), "{:?}", broken.reasons);

        place.write(file, &skill("a"));
        let good = place.of("user/a");
        place.write(file, "---\nname: a\n");
        for _ in 0..2 {
            let kept = place.of("user/a");
            assert_eq!((kept.state, &kept.copy), (State::Active, &good.copy));
            assert_eq!(kept.reasons.len(), 1);
        }
        place.write(file, &(skill("a") + "More."));
        let new = place.of("user/a");
        assert!(new.copy != good.copy && new.reasons.is_empty());
        std::fs::remove_dir_all(place.dir.path().join("state/skills/a")).unwrap();
        assert!(place.look().skills.is_empty());
    }

    #[test]
    fn a_folder_of_the_users_may_have_skills_or_be_one() {
        let mut place = Place::new(&[]);
        for name in ["a", "b"] {
            place.write(&format!("mine/{name}/SKILL.md"), &skill(name));
        }
        place.write("mine/docs/x.md", "");
        place.write("state/skills/b/SKILL.md", &skill("b"));
        place.write("state/skills/empty/x.md", "");
        place.write("one/c/SKILL.md", &skill("c"));
        let dir = place.dir.path().to_owned();
        place.choices.folders = ["mine", "one/c", "gone"].map(|d| dir.join(d)).to_vec();
        let found = place.look();
        let states: Vec<_> = found.skills.iter().map(|s| (s.id.name.as_str(), s.state)).collect();
        let expected = [
            ("a", State::Active),
            ("b", State::Active),
            ("b", State::Invalid),
            ("c", State::Active),
            ("empty", State::Invalid),
        ];
        assert_eq!(states, expected);
        assert_eq!(found.notices.len(), 1);
    }

    #[test]
    fn a_circle_makes_all_in_it_invalid_and_nobody_else() {
        let place = Place::new(&[]);
        for (name, with) in [("a", "b"), ("b", "c"), ("c", "b"), ("d", "d"), ("e", "gone")] {
            place.write(&format!("state/skills/{name}/SKILL.md"), &skill(name));
            let json = format!(r#"{{ "schema": 1, "with": ["user/{with}"] }}"#);
            place.write(&format!("state/skills/{name}/tamra.json"), &json);
        }
        let states: Vec<State> = place.states().into_iter().map(|(_, state)| state).collect();
        use State::{Active, Invalid};
        assert_eq!(states, [Active, Invalid, Invalid, Invalid, Active]);
    }

    #[test]
    fn there_is_an_end_to_how_many() {
        let mut place = Place::new(&["a"]);
        for n in 0..=MOST {
            place.write(&format!("state/skills/s{n:03}/SKILL.md"), &skill(&format!("s{n:03}")));
        }
        let count = |place: &Place, state| place.states().iter().filter(|(_, s)| *s == state).count();
        assert_eq!((count(&place, State::Active), count(&place, State::Off)), (MOST, 1));
        assert_eq!(place.look().notices.len(), 1);
        place.choices.off.insert("user/s000".parse().unwrap());
        assert_eq!(place.of("user/s099").state, State::Active);
    }

    #[test]
    fn without_a_place_for_copies_nothing_is_offered() {
        let mut place = Place::new(&["a"]);
        place.registry.store = Store::at(None);
        let found = place.look();
        assert_eq!(found.skills[0].copy, None);
        assert_eq!(found.notices.len(), 1);
    }

    #[test]
    fn a_projects_wishes_are_read_with_care() {
        let place = Place::new(&[]);
        let file = "project/.tamra/skills.json";
        place.write(
            file,
            r#"{ "schema": 1, "wants": ["tamra/a", "project/b"], "off": ["user/c"] }"#,
        );
        let found = place.look();
        assert_eq!((found.wishes.wants.len(), found.wishes.off.len()), (2, 1));
        assert!(found.notices.is_empty());
        for text in ["", "{}", r#"{ "schema": 2 }"#, r#"{ "schema": 1, "wants": ["a"] }"#] {
            place.write(file, text);
            let found = place.look();
            assert_eq!((found.wishes, found.notices.len()), (Wishes::default(), 1), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_out_of_a_project() {
        use std::os::unix::fs::symlink;
        let place = Place::new(&[]);
        place.write("else/a/SKILL.md", &skill("a"));
        place.write("project/.tamra/skills/b/SKILL.md", &skill("b"));
        let (other, skills) = (place.dir.path().join("else"), place.project().join(IN_PROJECT));
        symlink(other.join("a"), skills.join("a")).unwrap();
        assert_eq!(place.of("project/a").state, State::Invalid);
        std::fs::remove_dir_all(&skills).unwrap();
        symlink(&other, &skills).unwrap();
        let found = place.look();
        assert!(found.skills.is_empty() && found.notices.len() == 1);
        assert!(place.registry.allow(&place.project(), "a", Some("x")).is_err());
    }
}
