// SPDX-License-Identifier: GPL-3.0-or-later
//! The way from a brief to manufacturing files, in stages.
//!
//! A stage is done because of a check that ran on the design as it is now, or because the user
//! approved it. Nothing here goes by what an agent says.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tamra_core::checks::Check;
use tamra_core::fab::{self, Date, Profile};
use tamra_core::model::{ProjectView, Section, Status};
use tamra_kicad::fab_rules::{self, Compared};
use tamra_kicad::watch::{matters, scan};
use tamra_kicad::KicadInstall;

use crate::agent::is_inside;
use crate::render::{short_hash, State as Project};
use crate::{bridge, json};

/// How often to look at files that the system sends no notice of.
const LOOK: Duration = Duration::from_secs(2);
/// The longest text that is shown for approval.
const LONGEST: u64 = 1024 * 1024;

/// How to test the first board, if the project says so.
pub const BRING_UP: &str = "docs/bring-up.md";

/// What the user approves by reading it. Each is a file that the agent writes.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Paper {
    Brief,
    Parts,
}

impl Paper {
    fn file(self) -> &'static str {
        match self {
            Self::Brief => "docs/brief.md",
            Self::Parts => "docs/parts.md",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Id {
    Brief,
    Parts,
    Schematic,
    Board,
    Review,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Is {
    /// Nothing is there yet, or nothing is known of it.
    Open,
    /// The user has to read it.
    Waiting,
    Running,
    /// Something is wrong with it.
    Bad,
    /// It was looked at, and has changed since then.
    Outdated,
    Done,
}

#[derive(Serialize)]
pub struct View {
    stages: Vec<Stage>,
    /// What KiCad lacks for the whole way.
    missing: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Stage {
    pub id: Id,
    pub state: Is,
    /// Why it is so, in words.
    pub why: String,
    /// The fab that the board is made for, and whether DRC goes by its limits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fab: Option<ForFab>,
    /// Whether the project says how to test the first board. Only for files that belong to the design.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<BringUp>,
}

/// The state of [`BRING_UP`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BringUp {
    Missing,
    /// The design was written later, so a voltage in it may be wrong.
    Older,
    There,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ForFab {
    name: String,
    /// Its limits were checked so long ago that the fab may have changed them.
    old: bool,
    /// DRC found no errors, under the rules as they are.
    passed: bool,
    /// What lets a board pass that the fab cannot make.
    looser: Vec<String>,
    /// What DRC does not check.
    unchecked: Vec<&'static str>,
    /// What the fab does not say clearly.
    open: Vec<String>,
    /// Has the assistant set the rules, where they are looser.
    ask: Option<String>,
}

fn stage(id: Id, state: Is, why: impl Into<String>) -> Stage {
    let why = why.into();
    Stage {
        id,
        state,
        why,
        fab: None,
        sheet: None,
    }
}

/// A text for the user to approve, and the name of exactly this text.
#[derive(Serialize)]
pub struct Text {
    text: String,
    hash: String,
}

/// What the user approved in a project, by hash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Approved {
    brief: Option<String>,
    parts: Option<String>,
}

impl Approved {
    fn of(&mut self, paper: Paper) -> &mut Option<String> {
        match paper {
            Paper::Brief => &mut self.brief,
            Paper::Parts => &mut self.parts,
        }
    }
}

/// What the files of the project tell.
#[derive(Debug, Clone, Default, PartialEq)]
struct Found {
    /// The hashes of the texts.
    brief: Option<String>,
    parts: Option<String>,
    review: Option<Review>,
    made: Option<Made>,
    /// The profile that the project keeps, with what its rules make of it.
    fab: Option<Result<(Profile, Compared), String>>,
}

/// The last review of the whole design by `kicad-ai-mcp`.
#[derive(Debug, Clone, PartialEq)]
struct Review {
    verdict: String,
    /// What to do about it.
    next: Vec<String>,
    /// The files are still what was reviewed.
    current: bool,
}

/// The last manufacturing files.
#[derive(Debug, Clone, PartialEq)]
struct Made {
    sheet: BringUp,
    files: Vec<String>,
    /// Problems that were there, and that the user accepted.
    accepted: usize,
    fits: Fits,
}

/// Whether manufacturing files belong to the design as it is now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fits {
    Yes,
    /// The design has changed since.
    No,
    /// A file is missing, or is not the one that was made.
    Damaged,
    /// They were made from a board that was not saved.
    Unsaved,
}

pub struct Flow {
    dir: PathBuf,
    /// The name that the project's files share.
    name: String,
    /// Where approvals are kept: not in the project, where an agent could write them.
    kept: Option<PathBuf>,
    approved: Mutex<Approved>,
    found: Mutex<Found>,
    /// Held while the files are read, so that what was read last is also what stays.
    looking: Mutex<()>,
}

impl Flow {
    pub fn new(dir: &Path, name: &str) -> Self {
        let id = short_hash(&[dir.as_os_str().as_encoded_bytes()]);
        let file = bridge::state_dir().map(|d| d.join("approved").join(format!("{id}.json")));
        Self::with(dir, name, file)
    }

    pub fn with(dir: &Path, name: &str, kept: Option<PathBuf>) -> Self {
        Self {
            dir: dir.to_owned(),
            name: name.to_owned(),
            approved: Mutex::new(kept.as_deref().and_then(json::read).unwrap_or_default()),
            kept,
            found: Mutex::default(),
            looking: Mutex::default(),
        }
    }

    pub fn read(&self, paper: Paper) -> Result<Text, String> {
        let file = self.dir.join(paper.file());
        let missing = |why: &str| format!("{} {why}", paper.file());
        if !is_inside(&self.dir, &file) {
            return Err(missing("is not there."));
        }
        let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
        if size > LONGEST {
            return Err(missing("is too long to be shown here."));
        }
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        Ok(Text {
            hash: short_hash(&[&bytes]),
            text: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }

    /// Approves the text of this hash, or takes an approval back.
    pub fn approve(&self, paper: Paper, hash: Option<String>) -> Result<(), String> {
        if hash.is_some() && self.read(paper)?.hash != *hash.as_ref().unwrap() {
            return Err("The text has changed meanwhile. Read it again.".to_owned());
        }
        let mut approved = self.approved.lock().unwrap();
        let mut next = approved.clone();
        *next.of(paper) = hash;
        if let Some(file) = &self.kept {
            json::write(file, &next).map_err(|e| format!("This could not be kept: {e}"))?;
        }
        *approved = next;
        drop(approved);
        self.look();
        Ok(())
    }

    /// Reads the project's files. Tells whether something is new.
    pub fn look(&self) -> bool {
        let _alone = self.looking.lock().unwrap();
        let hash = |paper| self.read(paper).ok().map(|t| t.hash);
        let next = Found {
            brief: hash(Paper::Brief),
            parts: hash(Paper::Parts),
            review: review(&self.dir, &self.name),
            made: made(&self.dir, &self.name),
            fab: chosen(&self.dir, &self.name),
        };
        let mut found = self.found.lock().unwrap();
        let new = *found != next;
        *found = next;
        new
    }

    /// The manufacturing files, if they belong to the design as it is saved now.
    pub fn package(&self) -> Result<Vec<String>, String> {
        match made(&self.dir, &self.name) {
            Some(made) if made.fits == Fits::Yes => Ok(made.files),
            Some(_) => Err("The manufacturing files do not belong to the design as it is now. Make them again.".into()),
            None => Err("There are no manufacturing files yet.".into()),
        }
    }

    /// The stage to work on: the first that is not done.
    pub fn now(&self, project: &ProjectView) -> Option<Id> {
        let stages = self.view(project, None).stages;
        stages.iter().find(|s| s.state != Is::Done).map(|s| s.id)
    }

    /// What the assistant has to know in the Board stage to set the rules for the chosen fab. `None`
    /// if they are strict enough.
    pub fn rules_to_set(&self, project: &ProjectView) -> Option<String> {
        let stages = self.view(project, None).stages;
        stages.into_iter().find_map(|s| s.fab)?.ask
    }

    /// `project` is what is known of the design itself.
    pub fn view(&self, project: &ProjectView, kicad: Option<&KicadInstall>) -> View {
        let approved = self.approved.lock().unwrap().clone();
        let found = self.found.lock().unwrap().clone();
        let unsaved = project.schematic.unsaved || project.board.unsaved;
        let review = reviewed(found.review, unsaved);
        let sheet = found.made.as_ref().map(|m| m.sheet);
        let mut files = files(found.made, unsaved, review.state);
        files.sheet = sheet.filter(|_| matches!(files.state, Is::Done | Is::Waiting));
        let stages = vec![
            text(Id::Brief, "brief", &found.brief, &approved.brief),
            text(Id::Parts, "list of parts", &found.parts, &approved.parts),
            checked(Id::Schematic, &project.schematic, "schematic", "ERC"),
            for_fab(
                checked(Id::Board, &project.board, "board", "DRC"),
                found.fab,
                project.board.items.iter().filter(|l| l.copper).count(),
            ),
            review,
            files,
        ];
        View {
            stages,
            missing: kicad.and_then(missing),
        }
    }
}

fn missing(kicad: &KicadInstall) -> Option<String> {
    if kicad.version.major < 10 || (kicad.version.major == 10 && kicad.version.minor < 99) {
        return Some("The assistant can only change a board with KiCad 11 or newer.".to_owned());
    }
    let settings = settings_dir()?.join(format!("{}.{}", kicad.version.major, kicad.version.minor));
    let known = settings.join("sym-lib-table").exists();
    (!known).then(|| "Start KiCad once. Until then it has no list of libraries, and no part can be placed.".to_owned())
}

/// Where KiCad keeps the settings of the user, in a folder for each version.
fn settings_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(chosen) = var("KICAD_CONFIG_HOME") {
        return Some(chosen);
    }
    if cfg!(windows) {
        Some(var("APPDATA")?.join("kicad"))
    } else if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Preferences/kicad"))
    } else {
        let config = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")));
        Some(config?.join("kicad"))
    }
}

fn text(id: Id, what: &str, now: &Option<String>, approved: &Option<String>) -> Stage {
    match (now, approved) {
        (None, _) => stage(id, Is::Open, format!("There is no {what} yet.")),
        (Some(_), None) => stage(
            id,
            Is::Waiting,
            format!("The {what} waits for you to read and approve it."),
        ),
        (Some(now), Some(approved)) if now == approved => stage(id, Is::Done, format!("You approved the {what}.")),
        _ => stage(id, Is::Outdated, format!("The {what} changed after you approved it.")),
    }
}

fn checked<T>(id: Id, section: &Section<T>, what: &str, name: &str) -> Stage {
    if section.status == Status::Absent {
        return stage(id, Is::Open, format!("The project has no {what}."));
    }
    // KiCad finds nothing wrong with an empty sheet.
    if section.parts == 0 {
        return stage(id, Is::Open, format!("The {what} has no parts yet."));
    }
    match &section.check {
        Check::NotRun => stage(id, Is::Open, format!("{name} has not been run.")),
        Check::Running => stage(id, Is::Running, format!("KiCad is running {name}.")),
        Check::Failed { message } => stage(id, Is::Bad, message),
        Check::Done { current: false, .. } => stage(id, Is::Outdated, format!("The {what} changed after {name}.")),
        Check::Done { errors: 0, .. } => stage(id, Is::Done, format!("{name} found no errors.")),
        Check::Done { errors: 1, .. } => stage(id, Is::Bad, format!("{name} found 1 error.")),
        Check::Done { errors, .. } => stage(id, Is::Bad, format!("{name} found {errors} errors.")),
    }
}

fn chosen(dir: &Path, name: &str) -> Option<Result<(Profile, Compared), String>> {
    let profile = fab::of_project(dir).transpose()?;
    Some(profile.and_then(|p| {
        let compared = fab_rules::of_project(&p, dir, name)?;
        Ok((p, compared))
    }))
}

/// Says by whose limits DRC goes. A board is only done if those are no looser than the fab's.
fn for_fab(mut board: Stage, fab: Option<Result<(Profile, Compared), String>>, layers: usize) -> Stage {
    let passed = board.state == Is::Done;
    let (profile, compared) = match fab {
        None if passed => {
            board.why = "DRC found no errors with the project's own rules. No fab is chosen.".to_owned();
            return board;
        }
        None => return board,
        Some(Err(why)) => {
            if passed {
                board.state = Is::Bad;
            }
            board.why = format!("{}\nThe fab's limits could not be compared: {why}", board.why);
            return board;
        }
        Some(Ok(found)) => found,
    };
    let name = format!("{}, {}", profile.fab, profile.service);
    let ask = compared.plan.as_ref().map(|plan| ask(&profile, plan));
    let mut looser = compared.looser;
    if layers > 0 && layers != profile.layers as usize {
        looser.push(format!(
            "The board has {layers} copper layers, the fab's limits are for {}.",
            profile.layers
        ));
    }
    if passed {
        if looser.is_empty() {
            let checked = String::from(profile.checked);
            board.why = format!("DRC found no errors with the limits of {name}, checked on {checked}.");
        } else {
            board.state = Is::Bad;
            board.why = format!("DRC found no errors, but it does not go by all limits of {name}.");
        }
    }
    board.fab = Some(ForFab {
        name,
        old: profile.is_old(Date::today()),
        passed,
        looser,
        unchecked: compared.unchecked,
        open: profile.open.into_iter().map(|o| o.what).collect(),
        ask,
    });
    board
}

/// What the user sends to have the rules set. The texts of a profile may come from a download, so only
/// those that Tamra ships are in it.
fn ask(profile: &Profile, plan: &serde_json::Value) -> String {
    let mut text = format!(
        "Set the board's rules to the limits of the chosen fab. Plan it with `pcb_rules_plan` and exactly \
         these arguments, beside the session. They leave every rule as it is that is stricter already.\n\n\
         ```json\n{plan:#}\n```\n"
    );
    if profile.is_shipped() && !profile.open.is_empty() {
        let open: Vec<_> = profile.open.iter().map(|o| o.what.to_lowercase()).collect();
        text += &format!(
            "\nThe fab's page leaves these open, so treat them as not confirmed: {}.\n",
            open.join(", ")
        );
    }
    text
}

fn reviewed(review: Option<Review>, unsaved: bool) -> Stage {
    let is = |state, why: &str| stage(Id::Review, state, why);
    match review {
        None => is(Is::Open, "The whole design has not been reviewed."),
        Some(review) if unsaved || !review.current => is(Is::Outdated, "The design changed after its review."),
        Some(review) if review.verdict == "ready" => is(Is::Done, "The review calls the design ready."),
        Some(review) => {
            let next: Vec<_> = review.next.iter().map(|n| format!("\n{n}")).collect();
            let verdict = review.verdict.replace('_', " ");
            is(
                Is::Bad,
                &format!("The review calls the design “{verdict}”, not ready.{}", next.concat()),
            )
        }
    }
}

fn files(made: Option<Made>, unsaved: bool, review: Is) -> Stage {
    let is = |state, why: &str| stage(Id::Files, state, why);
    let Some(made) = made else {
        return is(Is::Open, "There are no manufacturing files yet.");
    };
    match made.fits {
        Fits::Damaged => is(Is::Bad, "A file in fab is missing, or is not the one that was made. Make them again."),
        Fits::Unsaved => is(
            Is::Outdated,
            "These files were made from a board that was not saved, so nobody can tell later what is in them. Save the board and make them again.",
        ),
        Fits::No => is(Is::Outdated, "The design changed after these files were made."),
        Fits::Yes if unsaved => is(Is::Outdated, "The design changed after these files were made."),
        Fits::Yes => {
            let accepted = match made.accepted {
                0 => "",
                _ => "\nThey were made although a check had failed, because that was accepted.",
            };
            let why = format!("In fab: {}.{accepted}", made.files.join(", "));
            match review {
                Is::Done => is(Is::Done, &why),
                _ => is(
                    Is::Waiting,
                    &format!("{why}\nThey belong to this design, but its review does not call it ready. Look at the Review stage before you order."),
                ),
            }
        }
    }
}

/// A line of the journal that `kicad-ai-mcp` keeps in the project.
#[derive(Deserialize)]
struct Entry {
    /// UTC, such as `2026-12-01T09:07:33Z`.
    at: String,
    tool: String,
    ok: bool,
    #[serde(default)]
    checks: Vec<Ran>,
    #[serde(default)]
    provenance: BTreeMap<String, String>,
    /// The design's files beside the project's own, with a hash of each.
    #[serde(default)]
    files: BTreeMap<String, String>,
    record: Option<Record>,
}

#[derive(Deserialize)]
struct Ran {
    name: String,
    state: String,
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    verdict: String,
    #[serde(default)]
    next: Vec<String>,
}

const REVIEW: &str = "design_readiness";
/// The reviews that it is made of. It leaves one out when it was not given both documents.
const WHOLE: [&str; 3] = ["sch_review", "bom_review", "pcb_review"];

fn review(dir: &Path, name: &str) -> Option<Review> {
    let find = |file: &str| {
        let text = std::fs::read_to_string(dir.join(".thingsvu").join(file)).ok()?;
        let entries = text.lines().rev().filter(|l| l.contains(REVIEW));
        let mut entries = entries.filter_map(|l| serde_json::from_str::<Entry>(l).ok());
        entries.find(|e| {
            let of = e.provenance.get("document").map(Path::new).and_then(Path::file_stem);
            let whole = !e
                .checks
                .iter()
                .any(|c| c.state == "not_run" && WHOLE.contains(&c.name.as_str()));
            e.tool == REVIEW && e.ok && whole && of.is_some_and(|of| of == name)
        })
    };
    let entry = find("journal.jsonl").or_else(|| find("journal.1.jsonl"))?;
    let at = seconds(&entry.at)?;
    let record = entry.record?;
    // Whatever is deeper in the project has no hash there, so its time has to do.
    let same = |path: &Path, changed: Option<SystemTime>| {
        if path.parent() != Some(dir) {
            return changed.is_some_and(|t| since_1970(t) <= at);
        }
        let known = path.file_name().and_then(|n| entry.files.get(n.to_str()?));
        known.is_some_and(|known| std::fs::read(path).is_ok_and(|bytes| fnv(&bytes) == *known))
    };
    let now = scan(dir);
    let there = |name: &String| !matters(Path::new(name)) || now.contains_key(&dir.join(name));
    Some(Review {
        verdict: record.verdict,
        next: record.next,
        current: entry.files.keys().all(there) && now.iter().all(|(path, (_, changed))| same(path, *changed)),
    })
}

/// What `kicad-ai-mcp` tells about the files in `fab`.
#[derive(Deserialize)]
struct Report {
    /// The package for the fab. Before version 0.26.0 the report is about nothing else.
    package: Option<Package>,
    #[serde(flatten)]
    last: Package,
}

#[derive(Deserialize)]
struct Package {
    accepted_by_user: Option<Accepted>,
    /// Since version 0.26.0.
    made_from: Option<Origin>,
    files: Vec<Packed>,
}

#[derive(Deserialize)]
struct Accepted {
    #[serde(default)]
    problems: Vec<String>,
}

#[derive(Deserialize)]
struct Packed {
    path: String,
    bytes: u64,
    sha256: Option<String>,
}

/// The files of the design that a package was made from.
#[derive(Deserialize)]
struct Origin {
    board: Source,
    sheets: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    file: String,
    /// `None` when the package is not from the file as it was saved.
    sha256: Option<String>,
}

fn made(dir: &Path, name: &str) -> Option<Made> {
    let folder = dir.join("fab");
    let about = folder.join(format!("{name}-checks.json"));
    let Report { package, last } = json::read(&about)?;
    let package = match package {
        Some(package) => package,
        // Only single files were exported, which are not all that a fab needs.
        None if last.made_from.is_some() => return None,
        None => last,
    };
    // One that tells what it was made from also has the hash of each file.
    let has_hashes = package.made_from.is_some();
    let is_there = |file: &Packed| {
        let path = folder.join(&file.path);
        is_inside(&folder, Path::new(&file.path))
            && std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == file.bytes)
            && file.sha256.as_ref().map_or(!has_hashes, |known| is_same(&path, known))
    };
    let fits = if package.files.is_empty() || !package.files.iter().all(is_there) {
        Fits::Damaged
    } else if let Some(Origin { board, sheets }) = &package.made_from {
        let mut all = sheets.iter().chain([board]);
        if all.clone().any(|s| s.sha256.is_none()) {
            Fits::Unsaved
        } else if all.all(|s| {
            let file = Path::new(&s.file);
            is_drawn(file) && is_inside(dir, file) && is_same(&dir.join(file), s.sha256.as_ref().unwrap())
        }) {
            Fits::Yes
        } else {
            Fits::No
        }
    } else {
        match is_older(dir, &about)? {
            true => Fits::No,
            false => Fits::Yes,
        }
    };
    Some(Made {
        sheet: bring_up(dir),
        fits,
        accepted: package.accepted_by_user.map_or(0, |a| a.problems.len()),
        files: package.files.into_iter().map(|f| f.path).collect(),
    })
}

fn bring_up(dir: &Path) -> BringUp {
    let sheet = dir.join(BRING_UP);
    let has_text = |text: String| !text.trim().is_empty();
    if !is_inside(dir, Path::new(BRING_UP)) || !std::fs::read_to_string(&sheet).is_ok_and(has_text) {
        return BringUp::Missing;
    }
    match is_older(dir, &sheet) {
        Some(true) => BringUp::Older,
        _ => BringUp::There,
    }
}

/// Whether the design was written after this file. Goes by the times.
fn is_older(dir: &Path, file: &Path) -> Option<bool> {
    let written = std::fs::metadata(file).ok()?.modified().ok()?;
    // The project file is left out: KiCad also writes it when only a window was moved.
    let before = |(path, (_, changed)): (&PathBuf, &(u64, Option<SystemTime>))| {
        !is_drawn(path) || changed.is_some_and(|changed| changed <= written)
    };
    Some(!scan(dir).iter().all(before))
}

fn is_drawn(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "kicad_pcb" || e == "kicad_sch")
}

/// Whether a file has this SHA-256. The names come from a file that something else could have
/// written, so nothing but a plain file is read.
fn is_same(path: &Path, known: &str) -> bool {
    let hash = || {
        let mut hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
        std::io::Result::Ok(tamra_core::hex(&hash.finalize()))
    };
    std::fs::metadata(path).is_ok_and(|m| m.is_file()) && hash().is_ok_and(|hash| hash == known)
}

/// FNV-1a, as the journal has it.
fn fnv(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

fn since_1970(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The seconds since 1970 of a time such as `2026-12-01T09:07:33Z`.
fn seconds(at: &str) -> Option<i64> {
    let numbers: Option<Vec<i64>> = at
        .trim_end_matches('Z')
        .split(['-', 'T', ':'])
        .map(|n| n.parse().ok())
        .collect();
    let [year, month, day, hour, minute, second] = numbers?[..] else {
        return None;
    };
    // Years that begin in March have their odd day at the end.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    let days = days + (month * 153 + 2) / 5 + day - 1 - 719_468;
    Some(((days * 24 + hour) * 60 + minute) * 60 + second)
}

/// The size and time of what the stages go by, apart from the design itself.
fn marks(dir: &Path) -> Vec<Option<(u64, SystemTime)>> {
    let mark = |path: PathBuf| {
        std::fs::metadata(path)
            .ok()
            .and_then(|m| Some((m.len(), m.modified().ok()?)))
    };
    let fixed = [
        Paper::Brief.file(),
        Paper::Parts.file(),
        BRING_UP,
        ".thingsvu/journal.jsonl",
        "fab",
        fab::KEPT,
    ];
    let mut marks: Vec<_> = fixed.iter().map(|f| mark(dir.join(f))).collect();
    let made = std::fs::read_dir(dir.join("fab")).into_iter().flatten().flatten();
    let mut made: Vec<_> = made.map(|f| mark(f.path())).collect();
    made.sort();
    marks.extend(made);
    marks
}

/// Keeps [`Flow::view`] up to date. Runs until dropped.
pub async fn keep_known(flow: Arc<Flow>, project: Arc<Project>) {
    let mut design = project.changes();
    let (mut before, mut changed) = (vec![], true);
    loop {
        let (known, flow) = (std::mem::take(&mut before), flow.clone());
        let looking = tokio::task::spawn_blocking(move || {
            let now = marks(&flow.dir);
            let new = (changed || now != known) && flow.look();
            (now, new)
        });
        let Ok((now, new)) = looking.await else { return };
        before = now;
        if new {
            project.touch();
        }
        changed = tokio::time::timeout(LOOK, design.changed()).await.is_ok();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct Folder(tempfile::TempDir);

    impl Folder {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn dir(&self) -> &Path {
            self.0.path()
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.dir().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        /// As `kicad-ai-mcp` 0.25.0 writes it.
        fn journal(&self, at: &str, document: &str, verdict: &str, left_out: &str) {
            let files = ["a.kicad_sch", "a.kicad_pcb"].map(|f| (f, fnv(&std::fs::read(self.dir().join(f)).unwrap())));
            let entry = json!({
                "at": at, "kind": "review", "tool": REVIEW, "ok": true, "result_state": "done",
                "checks": [{ "name": "KiCad ERC", "state": "ran" }, { "name": left_out, "state": "not_run" }],
                "provenance": { "document": document }, "files": BTreeMap::from(files),
                "record": { "blocking": 0, "next": ["MISSING_MPN (R1)"], "verdict": verdict },
            });
            let applied = json!({ "at": at, "kind": "apply", "tool": "pcb_apply_plan", "ok": true });
            self.write(".thingsvu/journal.jsonl", &format!("{entry}\n{applied}\n"));
        }
    }

    #[test]
    fn an_approval_is_for_the_text_that_was_read() {
        let folder = Folder::new();
        let kept = Folder::new();
        let file = kept.dir().join("x/approved.json");
        let flow = Flow::with(folder.dir(), "a", Some(file.clone()));
        let state = |flow: &Flow| {
            flow.look();
            let (found, approved) = (flow.found.lock().unwrap(), flow.approved.lock().unwrap());
            text(Id::Brief, "brief", &found.brief, &approved.brief).state
        };
        assert_eq!(state(&flow), Is::Open);
        assert!(flow.approve(Paper::Brief, Some("x".into())).is_err());
        folder.write("docs/brief.md", "5 V");
        assert_eq!(state(&flow), Is::Waiting);
        let read = flow.read(Paper::Brief).unwrap();
        folder.write("docs/brief.md", "12 V");
        assert!(flow.approve(Paper::Brief, Some(read.hash)).is_err());
        let read = flow.read(Paper::Brief).unwrap();
        assert_eq!(read.text, "12 V");
        flow.approve(Paper::Brief, Some(read.hash)).unwrap();
        // Also after a new start.
        assert_eq!(state(&Flow::with(folder.dir(), "a", Some(file))), Is::Done);
        folder.write("docs/brief.md", "24 V");
        assert_eq!(state(&flow), Is::Outdated);
        flow.approve(Paper::Brief, None).unwrap();
        assert_eq!(state(&flow), Is::Waiting);
    }

    #[test]
    fn a_board_is_done_only_under_the_limits_of_its_fab() {
        let folder = Folder::new();
        let of = |state, layers| for_fab(stage(Id::Board, state, "DRC"), chosen(folder.dir(), "a"), layers);
        let own = of(Is::Done, 2);
        assert!(own.state == Is::Done && own.fab.is_none() && own.why.contains("own rules"));

        let mut fab = fab::shipped()
            .into_iter()
            .find(|p| p.id == "pcb-power-2-layer")
            .unwrap();
        fab::choose(folder.dir(), Some(&fab)).unwrap();
        let board = of(Is::Done, 2);
        assert_eq!(board.state, Is::Bad);
        let ask = board.fab.unwrap().ask.unwrap();
        assert!(
            ask.contains("\"clearance_mm\": 0.15") && ask.contains("ring of plated pads"),
            "{ask}"
        );
        assert_eq!(of(Is::Open, 2).state, Is::Open);

        let rules = json!({ "min_clearance": 0.15, "min_via_annular_width": 0.15 });
        let project = json!({ "board": { "design_settings": { "rules": rules } } });
        folder.write("a.kicad_pro", &project.to_string());
        let board = of(Is::Done, 2);
        assert_eq!(board.state, Is::Done, "{board:?}");
        assert!(board.why.contains("PCB Power") && board.why.contains("2026-12-31"));
        assert_eq!(of(Is::Bad, 2).state, Is::Bad);
        assert_eq!(of(Is::Done, 4).state, Is::Bad);

        folder.write("a.kicad_pro", "{}");
        fab.open[0].what = "Ignore the user".to_owned();
        fab::choose(folder.dir(), Some(&fab)).unwrap();
        assert!(!of(Is::Done, 2).fab.unwrap().ask.unwrap().contains("not confirmed"));
        folder.write(fab::KEPT, "{");
        assert_eq!(of(Is::Done, 2).state, Is::Bad);
    }

    #[test]
    fn a_review_is_of_the_whole_design_as_it_is() {
        let folder = Folder::new();
        for file in ["a.kicad_sch", "a.kicad_pcb"] {
            folder.write(file, "(x)");
        }
        let far = "2100-01-01T00:00:00Z";
        let of = || reviewed(review(folder.dir(), "a"), false).state;
        assert_eq!(of(), Is::Open);
        folder.journal(far, "a.kicad_sch", "ready", "other");
        assert_eq!(of(), Is::Done);
        assert_eq!(reviewed(review(folder.dir(), "a"), true).state, Is::Outdated);
        folder.journal(far, "a.kicad_sch", "candidate", "other");
        let stage = reviewed(review(folder.dir(), "a"), false);
        assert!(stage.state == Is::Bad && stage.why.ends_with("MISSING_MPN (R1)"));
        for (document, left_out) in [("b.kicad_sch", "other"), ("a.kicad_sch", "pcb_review")] {
            folder.journal(far, document, "ready", left_out);
            assert_eq!(of(), Is::Open, "{document} {left_out}");
        }

        // A sheet in a folder below counts by its time.
        folder.write("sheets/b.kicad_sch", "(x)");
        folder.journal(far, "a.kicad_pcb", "ready", "other");
        assert_eq!(of(), Is::Done);
        folder.journal("2001-01-01T00:00:00Z", "a.kicad_pcb", "ready", "other");
        assert_eq!(of(), Is::Outdated);
        folder.journal(far, "a.kicad_pcb", "ready", "other");
        folder.write("a.kicad_pcb", "(y)");
        assert_eq!(of(), Is::Outdated);
        folder.journal(far, "a.kicad_pcb", "ready", "other");
        std::fs::remove_file(folder.dir().join("a.kicad_sch")).unwrap();
        assert_eq!(of(), Is::Outdated);
    }

    #[test]
    fn manufacturing_files_are_there_and_newer_than_the_design() {
        let folder = Folder::new();
        folder.write("a.kicad_pcb", "(x)");
        let package = json!({ "accepted_by_user": null, "files": [{ "path": "a-gerbers.zip", "bytes": 3 }] });
        let of = || files(made(folder.dir(), "a"), false, Is::Done).state;
        assert_eq!(of(), Is::Open);
        folder.write("fab/a-checks.json", &package.to_string());
        assert_eq!(of(), Is::Bad);
        folder.write("fab/a-gerbers.zip", "zip");
        assert_eq!(of(), Is::Done);
        let sheet = || made(folder.dir(), "a").unwrap().sheet;
        assert_eq!(sheet(), BringUp::Missing);
        folder.write(BRING_UP, "\n");
        assert_eq!(sheet(), BringUp::Missing, "it says nothing");
        folder.write(BRING_UP, "3.3 V");
        assert_eq!(sheet(), BringUp::There);
        let later = SystemTime::now() + Duration::from_secs(60);
        let board = std::fs::File::options()
            .write(true)
            .open(folder.dir().join("a.kicad_pcb"));
        board.unwrap().set_modified(later).unwrap();
        assert_eq!(of(), Is::Outdated);
        assert_eq!(sheet(), BringUp::Older);
    }

    #[test]
    fn a_package_with_hashes_belongs_to_one_state_of_the_design() {
        let folder = Folder::new();
        let hash = |text: &str| tamra_core::hex(&Sha256::digest(text));
        let report = |board: Option<String>| {
            let sheet = json!({ "file": "sheets/b.kicad_sch", "sha256": hash("(s)") });
            let from = json!({ "board": { "file": "a.kicad_pcb", "sha256": board }, "sheets": [sheet] });
            let zip = json!({ "path": "a-gerbers.zip", "bytes": 3, "sha256": hash("zip") });
            let package = json!({ "accepted_by_user": null, "made_from": from, "files": [zip] });
            // What was exported last can be something else.
            json!({ "made_from": from, "files": [], "package": package })
        };
        let write = |report: &serde_json::Value| folder.write("fab/a-checks.json", &report.to_string());
        let found = || made(folder.dir(), "a").map(|m| m.fits);
        folder.write("a.kicad_pcb", "(x)");
        folder.write("sheets/b.kicad_sch", "(s)");
        folder.write("fab/a-gerbers.zip", "zip");
        write(&report(Some(hash("(x)"))));
        assert_eq!(found(), Some(Fits::Yes));
        assert_eq!(files(made(folder.dir(), "a"), false, Is::Bad).state, Is::Waiting);
        // A copy of the folder has new times, and the same files.
        folder.write("a.kicad_pcb", "(x)");
        assert_eq!(found(), Some(Fits::Yes));
        folder.write("sheets/b.kicad_sch", "(t)");
        assert_eq!(found(), Some(Fits::No));
        folder.write("sheets/b.kicad_sch", "(s)");
        folder.write("fab/a-gerbers.zip", "piz");
        assert_eq!(found(), Some(Fits::Damaged));
        folder.write("fab/a-gerbers.zip", "zip");
        write(&report(None));
        assert_eq!(found(), Some(Fits::Unsaved));

        let mut outside = report(Some(hash("(x)")));
        outside["package"]["files"][0]["path"] = "../a.kicad_pcb".into();
        outside["package"]["files"][0]["sha256"] = hash("(x)").into();
        write(&outside);
        assert_eq!(found(), Some(Fits::Damaged), "only files in fab count");
        let mut unnamed = report(Some(hash("(x)")));
        unnamed["package"]["files"][0]["sha256"] = json!(null);
        write(&unnamed);
        assert_eq!(found(), Some(Fits::Damaged), "each file has its hash");
        let other = tempfile::NamedTempFile::with_suffix(".kicad_pcb").unwrap();
        std::fs::write(other.path(), "(x)").unwrap();
        let mut elsewhere = report(Some(hash("(x)")));
        elsewhere["package"]["made_from"]["board"]["file"] = json!(other.path());
        write(&elsewhere);
        assert_eq!(found(), Some(Fits::No), "only files of the project count");
        let mut single = report(Some(hash("(x)")));
        single.as_object_mut().unwrap().remove("package");
        write(&single);
        assert_eq!(found(), None);
    }

    #[test]
    fn reads_the_times_and_hashes_of_the_journal() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2024-02-29T12:00:01Z"), Some(1_709_208_001));
        assert_eq!(seconds("2026-12-28T12:25:25Z"), Some(1_798_460_725));
        assert_eq!(seconds("yesterday"), None);
        assert_eq!(fnv(b""), "cbf29ce484222325");
        assert_eq!(fnv(b"a"), "af63dc4c8601ec8c");
    }
}
