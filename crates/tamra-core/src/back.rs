// SPDX-License-Identifier: GPL-3.0-or-later
//! Taking the way back that [`History`] keeps.
//!
//! Going back is an entry too, with what it took back. So "redo" is going back to before that one.
//! What has to be done is written down before the first file is replaced. If Tamra ends meanwhile,
//! the next one finishes it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hex;
use crate::history::{broken, put, Entry, History, Seen, State, PENDING};

#[derive(Debug, thiserror::Error)]
pub enum BackError {
    #[error("This turn is not kept any more, or it was taken back already.")]
    Gone,
    /// Somebody else changed these files since Tamra saw them last.
    #[error("These files have changed since: {}", .0.join(", "))]
    Changed(Vec<String>),
    #[error("{0}")]
    Failed(#[from] io::Error),
}

/// What going back did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Went {
    /// The conversations whose turns were taken back, or came back.
    pub conversations: BTreeSet<String>,
    /// How many turns.
    pub turns: usize,
    /// They came back.
    pub again: bool,
}

/// How a way back that was cut short ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Recovered {
    Finished(Went),
    /// Files had changed meanwhile and were left as they are.
    LeftAlone(Went),
}

#[derive(Debug, Serialize, Deserialize)]
struct Pending {
    steps: Vec<Step>,
    record: Record,
    went: Went,
}

/// One file, with the hash of what it holds before and after. `None` is no file.
#[derive(Debug, Serialize, Deserialize)]
struct Step {
    file: String,
    from: Option<String>,
    to: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
enum Record {
    /// Its `after` is found out at the end.
    Add(Entry),
    /// Going back was taken back, and nothing is lost with it.
    Remove(u64),
}

/// The entries that hold now: those that no other one of them took back.
pub fn active(entries: &[Entry]) -> HashSet<u64> {
    let mut active = HashSet::new();
    let mut taken: HashSet<u64> = HashSet::new();
    for entry in entries.iter().rev() {
        if !taken.contains(&entry.id) {
            active.insert(entry.id);
            taken.extend(&entry.takes_back);
        }
    }
    active
}

/// The files that differ between two states.
pub fn differing(one: &State, other: &State) -> Vec<String> {
    let names: BTreeSet<_> = one.files.keys().chain(other.files.keys()).collect();
    let differs = |name: &&String| one.files.get(*name) != other.files.get(*name);
    names.into_iter().filter(differs).cloned().collect()
}

impl History {
    /// Puts the files of the project in `dir` back to what they were before an entry. What came
    /// after it goes with it. `look` reads the project as it is on the disk. With `anyway` also when
    /// somebody changed the files since, and that is then kept as well.
    pub fn go_back(
        &self,
        id: u64,
        dir: &Path,
        look: &dyn Fn() -> io::Result<Seen>,
        anyway: bool,
    ) -> Result<Went, BackError> {
        let _alone = self.lock()?;
        self.finish_pending(dir, look)?;
        let entries = self.entries();
        let holds = active(&entries);
        let is_taken = |e: &&Entry| e.id >= id && holds.contains(&e.id);
        let taken: Vec<&Entry> = entries.iter().filter(is_taken).collect();
        let (Some(first), Some(last)) = (taken.first().filter(|e| e.id == id), entries.last()) else {
            return Err(BackError::Gone);
        };
        let mut now = self.keep(&look()?)?;
        let changed = differing(&now, last.after.as_ref().unwrap_or(&last.before));
        if !changed.is_empty() && !anyway {
            return Err(BackError::Changed(changed));
        }

        let target = &first.before;
        let mut wanted: BTreeMap<&String, Option<&String>> = BTreeMap::new();
        for file in taken.iter().flat_map(|e| &e.after).flat_map(|after| after.files.keys()) {
            // What was there before the turn, only not used, is not the turn's to remove.
            if !target.others.contains(file) {
                wanted.insert(file, None);
            }
        }
        wanted.extend(target.files.iter().map(|(file, hash)| (file, Some(hash))));
        let mut steps = Vec::new();
        for (file, to) in wanted {
            let from = self.keep_file(dir, file)?;
            if from.as_ref() == to {
                continue;
            }
            if now.files.get(file).is_some_and(|seen| Some(seen) != from.as_ref()) {
                return Err(BackError::Changed(vec![file.clone()]));
            }
            if let Some(hash) = to {
                // Before anything is replaced.
                self.content(hash)?;
            }
            // It may be there without being a part of the design any more.
            now.files.extend(from.clone().map(|hash| (file.clone(), hash)));
            steps.push(Step {
                file: file.clone(),
                from,
                to: to.cloned(),
            });
        }

        let again = !first.takes_back.is_empty() && first.id == last.id;
        let turns = |ids: &mut dyn Iterator<Item = &Entry>| -> Vec<Entry> {
            ids.filter(|e| e.takes_back.is_empty()).cloned().collect()
        };
        let moved = if again {
            turns(&mut entries.iter().filter(|e| first.takes_back.contains(&e.id)))
        } else {
            turns(&mut taken.iter().copied())
        };
        let record = if again && changed.is_empty() {
            Record::Remove(id)
        } else {
            let mut entry = self.next(first.conversation.clone(), now)?;
            entry.takes_back = taken.iter().map(|e| e.id).collect();
            Record::Add(entry)
        };
        let went = Went {
            conversations: moved.iter().map(|e| e.conversation.clone()).collect(),
            turns: moved.len(),
            again,
        };
        let pending = Pending { steps, record, went };
        put(
            &self.dir.join(PENDING),
            &serde_json::to_vec_pretty(&pending).map_err(io::Error::from)?,
        )?;
        for (done, step) in pending.steps.iter().enumerate() {
            if let Err(why) = self.set(dir, &step.file, step.to.as_deref()) {
                for step in &pending.steps[..=done] {
                    // The one that failed may be as it was, and cannot be written.
                    if hash_of(&path_of(dir, &step.file)?)? != step.from {
                        // If this fails too, the next start tries to finish it.
                        self.set(dir, &step.file, step.from.as_deref())?;
                    }
                }
                fs::remove_file(self.dir.join(PENDING))?;
                let why = format!("{} could not be replaced, so nothing was changed: {why}", step.file);
                return Err(io::Error::other(why).into());
            }
        }
        self.settle(pending.record, look)?;
        Ok(pending.went)
    }

    /// Finishes a way back that was cut short. Has to come before the project is read.
    pub fn recover(&self, dir: &Path, look: &dyn Fn() -> io::Result<Seen>) -> io::Result<Option<Recovered>> {
        if !self.dir.join(PENDING).exists() {
            return Ok(None);
        }
        let _alone = self.lock()?;
        self.finish_pending(dir, look)
    }

    fn finish_pending(&self, dir: &Path, look: &dyn Fn() -> io::Result<Seen>) -> io::Result<Option<Recovered>> {
        let pending: Pending = match fs::read(self.dir.join(PENDING)) {
            Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(None),
            text => serde_json::from_slice(&text?)?,
        };
        let mut rest = Vec::new();
        for step in &pending.steps {
            let now = hash_of(&path_of(dir, &step.file)?)?;
            if now == step.from {
                rest.push(step);
            } else if now != step.to {
                self.settle(pending.record, look)?;
                return Ok(Some(Recovered::LeftAlone(pending.went)));
            }
        }
        for step in rest {
            self.set(dir, &step.file, step.to.as_deref())?;
        }
        self.settle(pending.record, look)?;
        Ok(Some(Recovered::Finished(pending.went)))
    }

    fn settle(&self, record: Record, look: &dyn Fn() -> io::Result<Seen>) -> io::Result<()> {
        match record {
            Record::Add(mut entry) => {
                entry.after = Some(self.keep(&look()?)?);
                self.write(&entry)?;
            }
            Record::Remove(id) => match fs::remove_file(self.entry(id)) {
                Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
                _ => {}
            },
        }
        fs::remove_file(self.dir.join(PENDING))?;
        self.tidy()
    }

    /// Keeps what a file holds. `None` if there is no such file.
    fn keep_file(&self, dir: &Path, file: &str) -> io::Result<Option<String>> {
        let Some(content) = read(&path_of(dir, file)?)? else {
            return Ok(None);
        };
        let hash = hex(&Sha256::digest(&content));
        let object = self.object(&hash)?;
        if !object.exists() {
            put(&object, &content)?;
        }
        Ok(Some(hash))
    }

    /// Replaces a file of the project whole, or removes it.
    fn set(&self, dir: &Path, file: &str, to: Option<&str>) -> io::Result<()> {
        let path = path_of(dir, file)?;
        let Some(hash) = to else {
            return match fs::remove_file(&path) {
                Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
                _ => Ok(()),
            };
        };
        let content = self.content(hash)?;
        let folder = path.parent().unwrap_or(dir);
        fs::create_dir_all(folder)?;
        // A link could lead out of the project.
        if !folder.canonicalize()?.starts_with(dir.canonicalize()?) {
            return Err(broken("its folder is outside of the project"));
        }
        let new = tempfile::NamedTempFile::new_in(folder)?;
        io::Write::write_all(&mut new.as_file(), &content)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A temporary file is for the user alone, which a design need not be.
            let mode = fs::metadata(&path).map_or(0o644, |m| m.permissions().mode());
            new.as_file().set_permissions(fs::Permissions::from_mode(mode))?;
        }
        new.as_file().sync_all()?;
        new.persist(&path)?;
        if hash_of(&path)?.as_deref() != Some(hash) {
            return Err(broken("it holds something else after it was written"));
        }
        Ok(())
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(None),
        content => content.map(Some),
    }
}

fn hash_of(path: &Path) -> io::Result<Option<String>> {
    Ok(read(path)?.map(|content| hex(&Sha256::digest(&content))))
}

/// The names come from files that something else could have written.
fn path_of(dir: &Path, file: &str) -> io::Result<PathBuf> {
    let mut path = dir.to_owned();
    for part in file.split('/') {
        let mut parts = Path::new(part).components();
        if !matches!((parts.next(), parts.next()), (Some(Component::Normal(name)), None) if name == part) {
            return Err(broken("this is not the name of a file in the project"));
        }
        path.push(part);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Limits;
    use crate::{Snapshot, SourceFile};

    /// A project whose design is every `.d` file that the file `main.d` names, and itself.
    struct Bench {
        root: tempfile::TempDir,
        history: History,
    }

    impl Bench {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("project")).unwrap();
            let history = History::new(root.path().join("history"), Limits::default());
            let bench = Self { root, history };
            bench.write("main.d", "sub/a.d");
            bench.write("sub/a.d", "1");
            bench
        }

        fn dir(&self) -> PathBuf {
            self.root.path().join("project").canonicalize().unwrap()
        }

        fn write(&self, file: &str, text: &str) {
            let path = self.dir().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn read(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.dir().join(file)).ok()
        }

        fn look(&self) -> io::Result<Seen> {
            let main = fs::read_to_string(self.dir().join("main.d"))?;
            let names: Vec<_> = main.split_whitespace().chain(["main.d"]).collect();
            let source = |name: &&str| SourceFile {
                path: self.dir().join(name),
                relative: name.split('/').collect(),
                content: None,
            };
            let files: Vec<_> = names.iter().map(source).collect();
            let others = ["old.d", "sub/a.d"]
                .iter()
                .filter(|n| !names.contains(n) && self.read(n).is_some());
            Ok(Seen {
                snapshot: Snapshot::capture(&files).map_err(|e| io::Error::other(e.to_string()))?,
                gaps: vec![],
                others: others.map(PathBuf::from).collect(),
            })
        }

        fn turn(&self, conversation: &str, change: impl FnOnce()) -> u64 {
            let id = self.history.begin(conversation, &self.look().unwrap()).unwrap();
            change();
            self.history.finish(id, &self.look().unwrap()).unwrap().unwrap().id
        }

        fn back(&self, id: u64, anyway: bool) -> Result<Went, BackError> {
            self.history.go_back(id, &self.dir(), &|| self.look(), anyway)
        }

        fn last(&self) -> u64 {
            self.history.entries().last().unwrap().id
        }
    }

    #[test]
    fn goes_back_over_several_turns_and_forward_again() {
        let bench = Bench::new();
        let first = bench.turn("one", || bench.write("sub/a.d", "2"));
        let second = bench.turn("two", || {
            bench.write("main.d", "sub/a.d new/b.d");
            bench.write("new/b.d", "b");
        });
        let went = bench.back(first, false).unwrap();
        assert_eq!((went.turns, went.again, went.conversations.len()), (2, false, 2));
        assert_eq!(bench.read("sub/a.d").unwrap(), "1");
        assert_eq!(
            (bench.read("main.d").unwrap().as_str(), bench.read("new/b.d")),
            ("sub/a.d", None)
        );
        assert_eq!(active(&bench.history.entries()), HashSet::from([bench.last()]));
        assert!(matches!(bench.back(second, false), Err(BackError::Gone)));

        let went = bench.back(bench.last(), false).unwrap();
        assert_eq!((went.turns, went.again), (2, true));
        assert_eq!(bench.read("sub/a.d").unwrap(), "2");
        assert_eq!(bench.read("new/b.d").unwrap(), "b");
        assert_eq!(active(&bench.history.entries()), HashSet::from([first, second]));
        bench.back(second, false).unwrap();
        assert_eq!(
            (bench.read("sub/a.d").unwrap().as_str(), bench.read("new/b.d")),
            ("2", None)
        );
    }

    #[test]
    fn asks_about_later_changes_and_keeps_them() {
        let bench = Bench::new();
        let turn = bench.turn("one", || bench.write("sub/a.d", "2"));
        bench.write("sub/a.d", "mine");
        match bench.back(turn, false) {
            Err(BackError::Changed(files)) => assert_eq!(files, ["sub/a.d"]),
            other => panic!("{other:?}"),
        }
        assert_eq!(bench.read("sub/a.d").unwrap(), "mine");
        bench.back(turn, true).unwrap();
        assert_eq!(bench.read("sub/a.d").unwrap(), "1");
        // Also what was changed after going back is not lost by going forward.
        bench.write("sub/a.d", "mine too");
        assert!(matches!(bench.back(bench.last(), false), Err(BackError::Changed(_))));
        bench.back(bench.last(), true).unwrap();
        assert_eq!(bench.read("sub/a.d").unwrap(), "mine");
        bench.back(bench.last(), false).unwrap();
        assert_eq!(bench.read("sub/a.d").unwrap(), "mine too");
    }

    #[test]
    fn leaves_a_file_that_was_there_before_the_turn_used_it() {
        let bench = Bench::new();
        bench.write("old.d", "of the user");
        let turn = bench.turn("one", || bench.write("main.d", "sub/a.d old.d"));
        bench.back(turn, false).unwrap();
        assert_eq!(bench.read("old.d").unwrap(), "of the user");
        assert_eq!(bench.read("main.d").unwrap(), "sub/a.d");
    }

    #[test]
    fn brings_back_a_file_that_the_turn_took_out_of_the_design() {
        let bench = Bench::new();
        let turn = bench.turn("one", || {
            bench.write("main.d", "");
            bench.write("sub/a.d", "changed and not used any more");
        });
        bench.back(turn, false).unwrap();
        assert_eq!(bench.read("sub/a.d").unwrap(), "1");
        bench.back(bench.last(), false).unwrap();
        assert_eq!(bench.read("sub/a.d").unwrap(), "changed and not used any more");
    }

    /// What `go_back` has written down before it replaces the first file.
    fn interrupted(bench: &Bench) -> u64 {
        let turn = bench.turn("one", || {
            bench.write("main.d", "sub/a.d new.d");
            bench.write("sub/a.d", "2");
            bench.write("new.d", "n");
        });
        let mut entry = bench
            .history
            .next("one".into(), bench.history.entries()[0].after.clone().unwrap())
            .unwrap();
        entry.takes_back = vec![turn];
        let states = bench.history.entries().remove(0);
        let (before, after) = (states.before.files, states.after.unwrap().files);
        let step = |file: &String| Step {
            file: file.clone(),
            from: after.get(file).cloned(),
            to: before.get(file).cloned(),
        };
        let pending = Pending {
            steps: after.keys().map(step).collect(),
            record: Record::Add(entry),
            went: Went {
                conversations: BTreeSet::new(),
                turns: 1,
                again: false,
            },
        };
        put(&bench.history.dir.join(PENDING), &serde_json::to_vec(&pending).unwrap()).unwrap();
        turn
    }

    #[test]
    fn finishes_after_a_crash_at_any_point() {
        for done in 0..=3 {
            let bench = Bench::new();
            interrupted(&bench);
            for (file, text) in [("main.d", Some("sub/a.d")), ("new.d", None), ("sub/a.d", Some("1"))]
                .iter()
                .take(done)
            {
                match text {
                    Some(text) => bench.write(file, text),
                    None => fs::remove_file(bench.dir().join(file)).unwrap(),
                }
            }
            let recovered = bench.history.recover(&bench.dir(), &|| bench.look()).unwrap();
            assert!(matches!(recovered, Some(Recovered::Finished(_))), "{done}");
            assert_eq!(bench.read("sub/a.d").unwrap(), "1");
            assert_eq!(
                (bench.read("main.d").unwrap().as_str(), bench.read("new.d")),
                ("sub/a.d", None)
            );
            assert_eq!(bench.history.recover(&bench.dir(), &|| bench.look()).unwrap(), None);
            bench.back(bench.last(), false).unwrap();
            assert_eq!(
                (bench.read("sub/a.d").unwrap(), bench.read("new.d").unwrap()),
                ("2".into(), "n".into())
            );
        }
    }

    #[test]
    fn a_crash_does_not_cost_what_the_user_wrote_after_it() {
        let bench = Bench::new();
        interrupted(&bench);
        bench.write("sub/a.d", "mine");
        let recovered = bench.history.recover(&bench.dir(), &|| bench.look()).unwrap();
        assert!(matches!(recovered, Some(Recovered::LeftAlone(_))));
        assert_eq!(bench.read("sub/a.d").unwrap(), "mine");
        assert_eq!(bench.read("new.d").unwrap(), "n");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_replaced_leaves_all_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let bench = Bench::new();
        let turn = bench.turn("one", || {
            bench.write("main.d", "sub/a.d ");
            bench.write("sub/a.d", "2");
        });
        // The folder of the second file leads out of the project.
        let mode = fs::metadata(bench.dir().join("main.d")).unwrap().permissions().mode();
        fs::remove_file(bench.dir().join("sub/a.d")).unwrap();
        fs::remove_dir(bench.dir().join("sub")).unwrap();
        std::os::unix::fs::symlink(bench.root.path(), bench.dir().join("sub")).unwrap();
        fs::write(bench.root.path().join("a.d"), "2").unwrap();
        assert!(matches!(bench.back(turn, false), Err(BackError::Failed(_))));
        assert_eq!(bench.read("main.d").unwrap(), "sub/a.d ");
        assert_eq!(fs::read_to_string(bench.root.path().join("a.d")).unwrap(), "2");
        assert_eq!(
            fs::metadata(bench.dir().join("main.d")).unwrap().permissions().mode(),
            mode
        );
        assert_eq!(bench.history.recover(&bench.dir(), &|| bench.look()).unwrap(), None);
    }

    #[test]
    fn refuses_names_that_lead_elsewhere() {
        for name in ["../x", "/x", "a//b", "a/../b", ".", ""] {
            assert!(path_of(Path::new("/p"), name).is_err(), "{name}");
        }
        assert_eq!(path_of(Path::new("/p"), "a/b.c").unwrap(), Path::new("/p/a/b.c"));
    }
}
