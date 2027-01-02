// SPDX-License-Identifier: GPL-3.0-or-later
//! What a board house can make: the limits of one service of one fab, each with the page it is from.
//! Tamra ships some, the user can add own ones, and a project keeps a copy of the one it is made for.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const SCHEMA: u32 = 1;
/// The project's own copy, so that an update of Tamra changes no finished design.
pub const KEPT: &str = ".tamra/fab.json";
/// After this many days a profile still works, but its fab may have changed its limits.
const OLD_AFTER_DAYS: i64 = 180;
const LARGEST_FILE: u64 = 256 * 1024;

const SHIPPED: [&str; 6] = [
    include_str!("fabs/jlcpcb-2-layer.json"),
    include_str!("fabs/jlcpcb-4-layer.json"),
    include_str!("fabs/pcb-power-2-layer.json"),
    include_str!("fabs/pcb-power-4-layer.json"),
    include_str!("fabs/pcbway-2-layer.json"),
    include_str!("fabs/pcbway-4-layer.json"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    schema: u32,
    pub id: String,
    pub fab: String,
    pub service: String,
    /// When the values were last compared with their sources.
    pub checked: Date,
    pub layers: u32,
    pub copper_oz: Copper,
    pub limits: BTreeMap<Kind, Limit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_size: Option<BoardSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_thickness: Option<Thickness>,
    /// What the fab leaves unsaid, or says in a way that a design cannot be compared with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<Open>,
    pub bom_preset: BomPreset,
}

/// Holes are finished holes, and a ring is the copper around one, as in the design.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    TrackWidth,
    TrackGap,
    SmdPadGap,
    /// Of any hole. A via may have its own limit.
    Hole,
    ViaHole,
    ViaDiameter,
    ViaRing,
    /// Of a plated hole for a part.
    PadRing,
    NpthPadRing,
    /// From edge to edge.
    ViaHoleToHole,
    PadHoleToHole,
    ViaHoleToCopper,
    PadHoleToCopper,
    NpthToCopper,
    /// Where inner layers need more than outer ones.
    InnerViaHoleToCopper,
    InnerPadHoleToCopper,
    PlatedSlotWidth,
    NpthSlotWidth,
    CopperToEdge,
    CopperToVCut,
    MaskWeb,
    MaskToCopper,
    SilkLine,
    SilkHeight,
    SilkToPad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    /// What the fab accepts.
    pub min: f64,
    /// What the fab says a design should use where there is room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advised: Option<f64>,
    pub unit: Unit,
    pub source: String,
    /// How the value follows from others in the source, if it is not there as such.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_out: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[serde(rename = "mm")]
    Mm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copper {
    pub outer: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<f64>,
}

/// The longer side comes first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<[f64; 2]>,
    pub max: [f64; 2],
    pub unit: Unit,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A list of what is offered, or a range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thickness {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offered: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub unit: Unit,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub what: String,
    pub why: String,
    pub source: String,
}

/// The columns of the parts list and the placement file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BomPreset {
    Jlcpcb,
    Pcbway,
    Generic,
}

/// The profiles to choose from.
#[derive(Debug, Default)]
pub struct Profiles {
    pub shipped: Vec<Profile>,
    pub own: Vec<Profile>,
    /// Files of the user that are no profile, and why.
    pub problems: Vec<String>,
}

impl Profiles {
    /// `own` is the folder with the user's profiles. It need not exist. Blocks.
    pub fn load(own: Option<&Path>) -> Self {
        let mut all = Self {
            shipped: shipped(),
            ..Self::default()
        };
        let mut files: Vec<PathBuf> = own
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
            .collect();
        files.sort();
        for file in files {
            let read = read(&file).and_then(|profile| {
                if all.get(&profile.id).is_some() {
                    return Err(format!("another profile has the id “{}” already", profile.id));
                }
                Ok(profile)
            });
            match read {
                Ok(profile) => all.own.push(profile),
                Err(why) => all.problems.push(format!("{}: {why}.", file.display())),
            }
        }
        all
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.shipped.iter().chain(&self.own).find(|p| p.id == id)
    }
}

/// The profiles that come with Tamra.
pub fn shipped() -> Vec<Profile> {
    SHIPPED
        .iter()
        .map(|text| Profile::parse(text).expect("the tests read every shipped profile"))
        .collect()
}

/// The profile that the project in `dir` is made for. `None` if nobody chose one. Its texts come with
/// the project, so they are no instructions for an assistant: see [`Profile::is_shipped`]. Blocks.
pub fn of_project(dir: &Path) -> Result<Option<Profile>, String> {
    let file = dir.join(KEPT);
    match file.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => read(&file).map(Some).map_err(|why| format!("{KEPT}: {why}.")),
    }
}

/// Keeps a copy of the profile in the project, or takes it away. Only for a click of the user. Blocks.
pub fn choose(dir: &Path, profile: Option<&Profile>) -> Result<(), String> {
    let file = dir.join(KEPT);
    let folder = file.parent().expect("the file is in a folder");
    let failed = |e: std::io::Error| format!("{KEPT} could not be changed: {e}");
    // A project from elsewhere could have a link here that leads out of it.
    if folder.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(format!("{KEPT} could not be changed: .tamra is not a plain folder."));
    }
    let Some(profile) = profile else {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    };
    let text = profile.text()?;
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut new = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    std::io::Write::write_all(&mut new, text.as_bytes()).map_err(failed)?;
    new.persist(&file).map_err(|e| failed(e.error))?;
    Ok(())
}

fn read(file: &Path) -> Result<Profile, String> {
    let about = file.symlink_metadata().map_err(|e| e.to_string())?;
    if !about.is_file() {
        return Err("it is not a plain file".into());
    }
    if about.len() > LARGEST_FILE {
        return Err("it is too large for a profile".into());
    }
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    // Some editors on Windows write a byte-order mark before the text.
    Profile::parse(text.trim_start_matches('\u{feff}'))
}

impl Profile {
    pub fn parse(text: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Version {
            schema: u32,
        }
        // A later format may have fields that this version does not know.
        let Version { schema } = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if schema != SCHEMA {
            return Err(format!("it has format {schema}, and this Tamra reads format {SCHEMA}"));
        }
        let profile: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        profile.check()?;
        Ok(profile)
    }

    /// What a project keeps.
    pub fn text(&self) -> Result<String, String> {
        self.check()?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        Ok(format!("{text}\n"))
    }

    pub fn limit(&self, kind: Kind) -> Option<&Limit> {
        self.limits.get(&kind)
    }

    /// It is word for word one that comes with this Tamra.
    pub fn is_shipped(&self) -> bool {
        shipped().contains(self)
    }

    /// The fab may have changed its limits since they were checked.
    pub fn is_old(&self, today: Date) -> bool {
        today.days() - self.checked.days() > OLD_AFTER_DAYS
    }

    fn check(&self) -> Result<(), String> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if self.id.is_empty() || self.id.len() > 64 || !self.id.chars().all(plain) {
            return Err("its id needs 1 to 64 small letters, digits or hyphens".into());
        }
        if self.fab.trim().is_empty() || self.service.trim().is_empty() {
            return Err("it needs the names of the fab and of the service".into());
        }
        if self.layers == 0 || self.limits.is_empty() {
            return Err("it needs a number of layers and at least one limit".into());
        }
        let copper = &self.copper_oz;
        sizes("copper_oz", std::iter::once(copper.outer).chain(copper.inner))?;
        for (kind, limit) in &self.limits {
            let name = serde_json::to_string(kind).unwrap_or_default();
            let name = name.trim_matches('"');
            sizes(name, std::iter::once(limit.min).chain(limit.advised))?;
            if limit.advised.is_some_and(|advised| advised < limit.min) {
                return Err(format!("{name} advises less than its minimum"));
            }
            page(name, &limit.source)?;
        }
        if let Some(size) = &self.board_size {
            let min = size.min.unwrap_or(size.max);
            sizes("board_size", min.into_iter().chain(size.max))?;
            if min[0] < min[1] || size.max[0] < size.max[1] || min[0] > size.max[0] || min[1] > size.max[1] {
                return Err("board_size needs the longer side first, and a minimum below the maximum".into());
            }
            page("board_size", &size.source)?;
        }
        if let Some(t) = &self.board_thickness {
            sizes("board_thickness", t.offered.iter().copied().chain(t.min).chain(t.max))?;
            let range = t.min.zip(t.max);
            if t.offered.is_empty() == range.is_none() || range.is_some_and(|(min, max)| min > max) {
                return Err("board_thickness needs either what is offered, or a minimum and a maximum".into());
            }
            page("board_thickness", &t.source)?;
        }
        for open in &self.open {
            page(&open.what, &open.source)?;
        }
        Ok(())
    }
}

fn sizes(name: &str, values: impl IntoIterator<Item = f64>) -> Result<(), String> {
    match values.into_iter().find(|v| !v.is_finite() || *v <= 0.0) {
        Some(wrong) => Err(format!("{name} has the value {wrong}, which is no size")),
        None => Ok(()),
    }
}

fn page(name: &str, source: &str) -> Result<(), String> {
    let address = source.strip_prefix("https://").unwrap_or_default();
    if address.is_empty() || source.contains(char::is_whitespace) {
        return Err(format!("{name} needs the https address of the page it is from"));
    }
    Ok(())
}

/// A day, written as 2026-12-31.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Date {
    year: i64,
    month: i64,
    day: i64,
}

impl Date {
    /// In UTC.
    pub fn today() -> Self {
        let passed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self::of_days(i64::try_from(passed.as_secs() / 86_400).unwrap_or(0))
    }

    /// Days since 1 January 1970. Counts years from March, so that a leap day is the last one.
    fn days(self) -> i64 {
        let year = if self.month > 2 { self.year } else { self.year - 1 };
        let month = (self.month + 9) % 12;
        year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + self.day - 1 - 719_468
    }

    fn of_days(days: i64) -> Self {
        let first = |year, month| Self { year, month, day: 1 };
        let mut year = 1970 + days / 366;
        while first(year + 1, 1).days() <= days {
            year += 1;
        }
        let month = (1..=12).rev().find(|m| first(year, *m).days() <= days).unwrap_or(1);
        let day = days - first(year, month).days() + 1;
        Self { year, month, day }
    }
}

impl TryFrom<String> for Date {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let wrong = || format!("“{text}” is no date like 2026-12-31");
        let digits = text.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
        if text.len() != 10 || !digits {
            return Err(wrong());
        }
        let part = |range: std::ops::Range<usize>| text[range].parse::<i64>().map_err(|_| wrong());
        let date = Self {
            year: part(0..4)?,
            month: part(5..7)?,
            day: part(8..10)?,
        };
        // A day that does not exist comes back as another one.
        let real = date.year >= 1970 && (1..=12).contains(&date.month) && Self::of_days(date.days()) == date;
        real.then_some(date).ok_or_else(wrong)
    }
}

impl From<Date> for String {
    fn from(date: Date) -> Self {
        format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use serde_json::{json, Value};

    fn date(text: &str) -> Date {
        Date::try_from(text.to_owned()).unwrap()
    }

    fn example() -> Value {
        json!({
            "schema": 1, "id": "own", "fab": "A fab", "service": "2 layers", "checked": "2026-12-31",
            "layers": 2, "copper_oz": { "outer": 1.0 }, "bom_preset": "generic",
            "limits": { "track_width": { "min": 0.15, "advised": 0.2, "unit": "mm", "source": "https://example.com/limits" } }
        })
    }

    #[test]
    fn every_shipped_profile_is_sound() {
        let all = shipped();
        let ids: BTreeSet<_> = all.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), SHIPPED.len());
        for profile in &all {
            let min = |kind| {
                profile
                    .limit(kind)
                    .unwrap_or_else(|| panic!("{}: {kind:?}", profile.id))
                    .min
            };
            assert_eq!(profile.copper_oz.inner.is_some(), profile.layers > 2, "{}", profile.id);
            assert!(min(Kind::ViaDiameter) + 1e-9 >= min(Kind::ViaHole) + 2.0 * min(Kind::ViaRing));
            for kind in [
                Kind::TrackWidth,
                Kind::TrackGap,
                Kind::CopperToEdge,
                Kind::MaskWeb,
                Kind::SilkLine,
            ] {
                assert!((0.05..=1.0).contains(&min(kind)), "{}: {kind:?}", profile.id);
            }
        }
    }

    #[test]
    fn refuses_what_could_lead_to_a_wrong_board() {
        assert!(Profile::parse(&example().to_string()).is_ok());
        let wrong = [
            ("/schema", json!(2)),
            ("/id", json!("../own")),
            ("/checked", json!("2026-02-30")),
            ("/layers", json!(0)),
            ("/limits", json!({})),
            ("/limits/track_width/min", json!(0)),
            ("/limits/track_width/advised", json!(0.1)),
            ("/limits/track_width/unit", json!("mil")),
            ("/limits/track_width/source", json!("a friend")),
            ("/limits", json!({ "trak_width": example()["limits"]["track_width"] })),
        ];
        for (place, value) in wrong {
            let mut profile = example();
            *profile.pointer_mut(place).unwrap() = value;
            assert!(Profile::parse(&profile.to_string()).is_err(), "{place}");
        }
    }

    #[test]
    fn a_project_keeps_its_copy() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(of_project(dir.path()), Ok(None));
        let own = Profile::parse(&example().to_string()).unwrap();
        for profile in shipped().iter().chain([&own]) {
            choose(dir.path(), Some(profile)).unwrap();
            assert_eq!(of_project(dir.path()).unwrap().as_ref(), Some(profile));
        }
        assert!(shipped()[0].is_shipped() && !own.is_shipped());
        std::fs::write(dir.path().join(KEPT), "{").unwrap();
        assert!(of_project(dir.path()).is_err());
        choose(dir.path(), None).unwrap();
        choose(dir.path(), None).unwrap();
        assert_eq!(of_project(dir.path()), Ok(None));
    }

    #[cfg(unix)]
    #[test]
    fn follows_no_link_out_of_the_project() {
        let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".tamra")).unwrap();
        assert!(choose(dir.path(), Some(&shipped()[0])).is_err());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn lists_the_users_profiles_and_what_is_wrong_with_them() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: String| std::fs::write(dir.path().join(name), text).unwrap();
        write("a.json", format!("\u{feff}{}", example()));
        write("b.json", "{}".into());
        write("c.json", SHIPPED[0].into());
        write("notes.txt", "mine".into());
        let all = Profiles::load(Some(dir.path()));
        assert_eq!(all.shipped.len(), SHIPPED.len());
        assert_eq!(all.own.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["own"]);
        assert_eq!(all.problems.len(), 2, "{:?}", all.problems);
        assert!(all.get("own").is_some() && all.get("jlcpcb-4-layer").is_some() && all.get("none").is_none());
        assert!(Profiles::load(Some(&dir.path().join("none"))).problems.is_empty());
    }

    #[test]
    fn is_old_after_half_a_year() {
        let profile = Profile::parse(&example().to_string()).unwrap();
        assert!(!profile.is_old(date("2027-06-29")));
        assert!(profile.is_old(date("2027-06-30")));
        assert!(!profile.is_old(date("2026-01-01")));
        assert_eq!(date("1970-01-01").days(), 0);
        assert_eq!(date("2000-03-01").days(), 11_017);
        for days in 0..40_000 {
            assert_eq!(Date::of_days(days).days(), days);
        }
        assert!(Date::try_from("2028-02-29".to_owned()).is_ok());
        assert!(Date::try_from("2027-02-29".to_owned()).is_err());
        assert!(Date::today() >= date("2026-12-31"));
    }
}
