// SPDX-License-Identifier: GPL-3.0-or-later
//! The way back: what a project's files held before and after each turn that changed them.
//!
//! Contents are kept once, under their SHA-256. An entry is a small file that names them. The
//! contents are written before the entry, so an entry never names something that is not there yet.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{hex, Snapshot};

/// A way back that is being taken.
pub(crate) const PENDING: &str = "pending.json";

/// What is kept of a project. The oldest goes first, and the newest entry always stays.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub entries: usize,
    pub bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 50,
            bytes: 500 * 1000 * 1000,
        }
    }
}

/// The files of a project at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The hash of each file, by its path in the project with `/` on every system.
    pub files: BTreeMap<String, String>,
    /// What belongs to the design and could not be kept, in words for the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<String>,
    /// Files that were there and no part of the design. Going back leaves them alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
}

/// A project as it was just found.
#[derive(Debug)]
pub struct Seen {
    pub snapshot: Snapshot,
    /// See [`State::gaps`].
    pub gaps: Vec<String>,
    /// See [`State::others`].
    pub others: Vec<PathBuf>,
}

/// A turn that changed the project, or that may have, or a way back that the user took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// Milliseconds since 1970.
    pub at: u64,
    pub conversation: String,
    pub before: State,
    /// Missing while the turn runs, and when Tamra ended during it.
    pub after: Option<State>,
    /// The entries that this one took back. A turn has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes_back: Vec<u64>,
}

/// What is kept of one project. Several Tamras can use it at the same time. All of it blocks.
#[derive(Debug)]
pub struct History {
    pub(crate) dir: PathBuf,
    limits: Limits,
}

impl History {
    /// `dir` belongs to this project alone. It is made when there is something to keep.
    pub fn new(dir: PathBuf, limits: Limits) -> Self {
        Self { dir, limits }
    }

    /// Keeps the state before a turn. What it returns names the entry.
    pub fn begin(&self, conversation: &str, before: &Seen) -> io::Result<u64> {
        let _alone = self.lock()?;
        let entry = self.next(conversation.to_owned(), self.keep(before)?)?;
        self.write(&entry)?;
        Ok(entry.id)
    }

    pub(crate) fn next(&self, conversation: String, before: State) -> io::Result<Entry> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Ok(Entry {
            // Also counts an entry that cannot be read, so that it is not replaced.
            id: self.ids()?.into_iter().max().unwrap_or(0) + 1,
            at: now.as_millis() as u64,
            conversation,
            before,
            after: None,
            takes_back: vec![],
        })
    }

    /// Replaces the state before a turn that has changed nothing so far.
    pub fn begin_again(&self, id: u64, before: &Seen) -> io::Result<()> {
        let _alone = self.lock()?;
        let mut entry = self.read(id)?;
        entry.before = self.keep(before)?;
        self.write(&entry)
    }

    /// Lets go of a turn that changed nothing.
    pub fn forget(&self, id: u64) -> io::Result<()> {
        let _alone = self.lock()?;
        fs::remove_file(self.entry(id))?;
        self.tidy()
    }

    /// Keeps the state after the turn, and lets go of what is over the limits. `None` if the turn
    /// changed nothing, and then there is no entry any more.
    pub fn finish(&self, id: u64, after: &Seen) -> io::Result<Option<Entry>> {
        let _alone = self.lock()?;
        let mut entry = self.read(id)?;
        let after = self.keep(after)?;
        let same = after.files == entry.before.files;
        if same {
            fs::remove_file(self.entry(id))?;
        } else {
            entry.after = Some(after);
            self.write(&entry)?;
        }
        self.tidy()?;
        Ok((!same).then_some(entry))
    }

    /// The oldest first. Those that cannot be read are left out.
    pub fn entries(&self) -> Vec<Entry> {
        let mut ids = self.ids().unwrap_or_default();
        ids.sort_unstable();
        ids.into_iter().filter_map(|id| self.read(id).ok()).collect()
    }

    /// What a file held. Fails when it is not what was once kept.
    pub fn content(&self, hash: &str) -> io::Result<Vec<u8>> {
        let content = fs::read(self.object(hash)?)?;
        if hex(&Sha256::digest(&content)) != hash {
            return Err(broken("a kept file is damaged"));
        }
        Ok(content)
    }

    /// How much space it takes, in bytes.
    pub fn size(&self) -> u64 {
        self.objects().unwrap_or_default().values().sum()
    }

    /// Lets go of everything.
    pub fn clear(&self) -> io::Result<()> {
        if !self.dir.exists() {
            return Ok(());
        }
        let _alone = self.lock()?;
        let _ = fs::remove_file(self.dir.join(PENDING));
        for name in ["entries", "objects"] {
            match fs::remove_dir_all(self.dir.join(name)) {
                Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
                _ => {}
            }
        }
        Ok(())
    }

    /// Waits for other Tamras, and for other threads of this one. Ends when the answer is dropped.
    pub(crate) fn lock(&self) -> io::Result<File> {
        private_dir(&self.dir)?;
        let file = File::create(self.dir.join("lock"))?;
        file.lock()?;
        Ok(file)
    }

    pub(crate) fn keep(&self, seen: &Seen) -> io::Result<State> {
        let snapshot = &seen.snapshot;
        let mut files = BTreeMap::new();
        for (path, hash) in snapshot.files() {
            let hash = hex(hash);
            let target = self.object(&hash)?;
            let source = snapshot.dir().join(path);
            // A length that differs is left over from a crash of the whole system.
            let is_there = fs::metadata(&target).is_ok_and(|m| fs::metadata(&source).is_ok_and(|s| s.len() == m.len()));
            if !is_there {
                put(&target, &fs::read(&source)?)?;
            }
            files.insert(name_of(path)?, hash);
        }
        // One whose name cannot be kept is no file of an entry either.
        let others = seen.others.iter().filter_map(|path| name_of(path).ok()).collect();
        Ok(State {
            files,
            gaps: seen.gaps.clone(),
            others,
        })
    }

    pub(crate) fn entry(&self, id: u64) -> PathBuf {
        self.dir.join("entries").join(format!("{id}.json"))
    }

    pub(crate) fn read(&self, id: u64) -> io::Result<Entry> {
        Ok(serde_json::from_slice(&fs::read(self.entry(id))?)?)
    }

    pub(crate) fn write(&self, entry: &Entry) -> io::Result<()> {
        put(&self.entry(entry.id), &serde_json::to_vec_pretty(entry)?)
    }

    pub(crate) fn object(&self, hash: &str) -> io::Result<PathBuf> {
        // It can come from a file that something else has written.
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(broken("this is not the name of a kept file"));
        }
        Ok(self.dir.join("objects").join(hash))
    }

    fn ids(&self) -> io::Result<Vec<u64>> {
        let names = names_in(&self.dir.join("entries"))?;
        Ok(names
            .iter()
            .filter_map(|n| n.strip_suffix(".json")?.parse().ok())
            .collect())
    }

    /// The size of each kept content.
    fn objects(&self) -> io::Result<HashMap<String, u64>> {
        let dir = self.dir.join("objects");
        let mut found = HashMap::new();
        for name in names_in(&dir)? {
            found.insert(name.clone(), fs::metadata(dir.join(name))?.len());
        }
        Ok(found)
    }

    pub(crate) fn tidy(&self) -> io::Result<()> {
        let mut ids = self.ids()?;
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let sizes = self.objects()?;
        let (mut used, mut bytes) = (HashSet::new(), 0);
        let mut is_full = false;
        for (count, id) in ids.into_iter().enumerate() {
            // One that a newer Tamra wrote: what it needs is not known, so nothing goes.
            let Ok(entry) = self.read(id) else { return Ok(()) };
            let states = [Some(&entry.before), entry.after.as_ref()];
            let hashes: HashSet<_> = states
                .into_iter()
                .flatten()
                .flat_map(|s| s.files.values().cloned())
                .collect();
            let more: u64 = hashes.difference(&used).filter_map(|h| sizes.get(h)).sum();
            is_full |= count > 0 && (count >= self.limits.entries || bytes + more > self.limits.bytes);
            if is_full {
                fs::remove_file(self.entry(id))?;
            } else {
                bytes += more;
                used.extend(hashes);
            }
        }
        for name in sizes.keys().filter(|name| !used.contains(*name)) {
            fs::remove_file(self.dir.join("objects").join(name))?;
        }
        Ok(())
    }
}

pub(crate) fn broken(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn name_of(path: &Path) -> io::Result<String> {
    let part = |c: Component| match c {
        Component::Normal(name) => name.to_str().map(str::to_owned),
        _ => None,
    };
    let parts: Option<Vec<_>> = path.components().map(part).collect();
    let parts = parts.ok_or_else(|| broken(&format!("{} has a name that cannot be kept", path.display())))?;
    Ok(parts.join("/"))
}

/// Nothing if the folder is not there.
fn names_in(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let names = entries.map(|e| Ok(e?.file_name().to_string_lossy().into_owned()));
    names.collect()
}

/// Writes a file whole or not at all, and waits until the disk has it.
pub(crate) fn put(target: &Path, content: &[u8]) -> io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    private_dir(dir)?;
    let mut new = tempfile::NamedTempFile::new_in(dir)?;
    new.write_all(content)?;
    new.as_file().sync_all()?;
    new.persist(target)?;
    Ok(())
}

fn private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::SourceFile;

    fn seen(files: &[(&str, &str)]) -> Seen {
        let source = |(name, text): &(&str, &str)| SourceFile {
            path: PathBuf::from("not read"),
            relative: name.split('/').collect(),
            content: Some((*text).into()),
        };
        Seen {
            snapshot: Snapshot::capture(&files.iter().map(source).collect::<Vec<_>>()).unwrap(),
            gaps: vec![],
            others: vec![],
        }
    }

    fn history(entries: usize, bytes: u64) -> (tempfile::TempDir, History) {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().join("history/x"), Limits { entries, bytes });
        (dir, history)
    }

    fn turn(history: &History, before: &str, after: &str) -> Option<Entry> {
        let id = history.begin("c", &seen(&[("a", before)])).unwrap();
        history.finish(id, &seen(&[("a", after)])).unwrap()
    }

    #[test]
    fn gives_back_what_the_files_held() {
        let (_dir, history) = history(50, 1000);
        let mut before = seen(&[("a.kicad_sch", "one"), ("sheets/b.kicad_sch", "same")]);
        before.gaps = vec!["a gap".into()];
        let id = history.begin("c", &before).unwrap();
        assert_eq!(history.entries()[0].after, None);
        let after = seen(&[("a.kicad_sch", "two"), ("sheets/b.kicad_sch", "same")]);
        let entry = history.finish(id, &after).unwrap().unwrap();
        assert_eq!(history.entries(), std::slice::from_ref(&entry));
        assert_eq!(entry.before.gaps, ["a gap"]);
        let text = |state: &State, name: &str| history.content(&state.files[name]).unwrap();
        assert_eq!(text(&entry.before, "a.kicad_sch"), b"one");
        assert_eq!(text(entry.after.as_ref().unwrap(), "a.kicad_sch"), b"two");
        assert_eq!(text(&entry.before, "sheets/b.kicad_sch"), b"same");
        assert_eq!(history.size(), 10, "what did not change is kept once");
    }

    #[test]
    fn a_turn_without_a_change_leaves_nothing() {
        let (_dir, history) = history(50, 1000);
        assert_eq!(turn(&history, "1", "1"), None);
        assert_eq!((history.entries().len(), history.size()), (0, 0));
    }

    #[test]
    fn a_turn_can_begin_again_or_be_forgotten() {
        let (_dir, history) = history(50, 1000);
        let id = history.begin("c", &seen(&[("a", "old")])).unwrap();
        history.begin_again(id, &seen(&[("a", "new")])).unwrap();
        let before = history.entries().remove(0).before;
        assert_eq!(history.content(&before.files["a"]).unwrap(), b"new");
        history.forget(id).unwrap();
        assert_eq!((history.entries().len(), history.size()), (0, 0));
    }

    #[test]
    fn lets_go_of_the_oldest_over_either_limit() {
        let (_dir, few) = history(2, 1000);
        for (before, after) in [("1", "2"), ("2", "3"), ("3", "4")] {
            turn(&few, before, after);
        }
        assert_eq!(few.entries().iter().map(|e| e.id).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(few.size(), 3);

        let (_dir, small) = history(50, 5);
        turn(&small, "11", "22");
        turn(&small, "22", "33");
        assert_eq!(small.entries().len(), 1);
        turn(&small, "33", "much too long");
        assert_eq!(small.entries().len(), 1, "the newest stays");
        assert_eq!(small.size(), 15);
    }

    #[test]
    fn keeps_everything_while_an_entry_cannot_be_read() {
        let (_dir, history) = history(1, 1000);
        turn(&history, "1", "2");
        fs::write(history.entry(1), "{\"id\": 1, \"new\": true}").unwrap();
        assert_eq!(turn(&history, "2", "3").unwrap().id, 2);
        assert!(history.entry(1).exists());
        assert_eq!(history.size(), 3);
    }

    #[test]
    fn notices_damage_and_names_that_are_none() {
        let (_dir, history) = history(50, 1000);
        let hash = turn(&history, "1", "2").unwrap().before.files["a"].clone();
        fs::write(history.object(&hash).unwrap(), "9").unwrap();
        assert!(history.content(&hash).is_err());
        assert!(history.content("../../x").is_err());
    }

    #[test]
    fn clears_and_starts_again() {
        let (_dir, history) = history(50, 1000);
        history.clear().unwrap();
        turn(&history, "1", "2");
        history.clear().unwrap();
        assert_eq!((history.entries().len(), history.size()), (0, 0));
        assert!(turn(&history, "1", "2").is_some());
    }

    #[test]
    fn several_at_once_each_get_an_entry() {
        let (_dir, history) = history(50, 1000);
        std::thread::scope(|scope| {
            for n in 0..8 {
                let history = &history;
                scope.spawn(move || turn(history, &n.to_string(), "x").unwrap());
            }
        });
        let entries = history.entries();
        assert_eq!(entries.len(), 8);
        for entry in entries {
            history.content(&entry.before.files["a"]).unwrap();
        }
    }
}
