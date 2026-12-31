// SPDX-License-Identifier: GPL-3.0-or-later
//! What is different between two states of a design, for people to read. Connections and parts come
//! first. What only looks different on a sheet is kept apart.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use serde_json::Value;

use crate::details::{BoardDetails, Part, Pin, SchematicDetails, SheetDetails};

/// Places closer than this are the same place.
const SAME_MM: f64 = 0.0005;

/// Filled copper that changed by less only flows around something else a bit differently.
const SAME_MM2: f64 = 0.01;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicChanges {
    /// `None` if the connections of one of the two are not known, as without KiCad's netlist.
    pub connections: Option<Connections>,
    pub parts: Vec<PartChange>,
    /// Sheets by their ids.
    pub sheets_added: Vec<String>,
    pub sheets_removed: Vec<String>,
    /// What only looks different, by sheet.
    pub drawing: Vec<DrawingChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardChanges {
    pub connections: Connections,
    pub parts: Vec<PartChange>,
    pub moved: Vec<Move>,
    /// The board itself: its size, thickness, layers and finish.
    pub board: Vec<Change>,
    pub copper: Vec<CopperChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub added: Vec<Net>,
    pub removed: Vec<Net>,
    pub renamed: Vec<Renamed>,
    /// Pins of parts that are in both states.
    pub pins: Vec<PinChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Net {
    pub name: String,
    /// E.g. `U1.3`.
    pub pins: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Renamed {
    pub before: String,
    pub after: String,
}

/// Where to look for something, in the state that the entry's `id` or `part` is from.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The sheet's id. `None` on a board.
    pub sheet: Option<String>,
    /// The side of the board.
    pub layer: Option<String>,
    pub at_mm: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PinChange {
    /// The id of its part, in the newer state.
    pub part: String,
    pub reference: String,
    pub number: String,
    pub name: String,
    /// The net it was on, by its older name. `None` for no connection.
    pub before: Option<String>,
    pub after: Option<String>,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartChange {
    /// Its id in the newer state, or in the older one if it is gone.
    pub id: String,
    pub reference: String,
    pub value: String,
    pub place: Place,
    #[serde(flatten)]
    pub what: PartWhat,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum PartWhat {
    Added,
    Removed,
    Changed { changes: Vec<Change> },
}

/// A property, and what it was and is. `None` if there was or is none.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub property: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub id: String,
    pub reference: String,
    pub distance_mm: f64,
    /// Counter-clockwise, over -180 up to 180.
    pub turned_deg: f64,
    /// The side it is on now, if it changed sides.
    pub side: Option<String>,
    pub place: Place,
}

/// What one net gained and lost on the board.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopperChange {
    pub net: String,
    pub tracks_added: usize,
    pub tracks_removed: usize,
    pub vias_added: usize,
    pub vias_removed: usize,
    pub length_before_mm: f64,
    pub length_after_mm: f64,
    /// Filled areas over all layers.
    pub area_before_mm2: f64,
    pub area_after_mm2: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingChange {
    pub sheet: String,
    /// References of the symbols that moved or turned.
    pub symbols: Vec<String>,
    pub wires: usize,
    pub labels: usize,
    /// The page and its title block.
    pub page: Vec<Change>,
}

impl SchematicChanges {
    /// Whether the circuit is the same, however it is drawn. `None` if that is not known.
    pub fn same_circuit(&self) -> Option<bool> {
        let connections = self.connections.as_ref()?;
        Some(connections.is_empty() && self.parts.is_empty())
    }
}

impl Connections {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

pub fn schematics(before: &SchematicDetails, after: &SchematicDetails) -> SchematicChanges {
    let all = |details: &'_ SchematicDetails| -> Vec<Part> {
        details.sheets.values().flat_map(|s| s.parts.iter().cloned()).collect()
    };
    let (old, new) = (all(before), all(after));
    // Two uses of a sheet share the ids of its symbols, but not their paths.
    let pairs = Pairs::of(&old, &new, |p| path(p).to_owned());
    let sheets: HashMap<&str, &str> = [before, after]
        .into_iter()
        .flat_map(|details| &details.sheets)
        .flat_map(|(id, sheet)| sheet.parts.iter().map(move |p| (path(p), id.as_str())))
        .collect();
    let on_sheet = |part: &Part| Place {
        sheet: sheets.get(path(part)).map(|id| (*id).to_owned()),
        layer: None,
        at_mm: part.at_mm,
    };
    let known = |parts: &[Part], nets: &[String]| !nets.is_empty() || parts.iter().all(|p| p.pins.is_empty());
    let connections = (known(&old, &before.nets) && known(&new, &after.nets))
        .then(|| connections(&pairs, &before.nets, &after.nets, Missing::Unknown, &on_sheet));
    let only_in = |a: &SchematicDetails, b: &SchematicDetails| -> Vec<String> {
        a.sheets
            .keys()
            .filter(|id| !b.sheets.contains_key(*id))
            .cloned()
            .collect()
    };
    let drawing = after.sheets.iter().filter_map(|(id, sheet)| {
        let change = drawing(id, before.sheets.get(id)?, sheet);
        let nothing = DrawingChange {
            sheet: id.clone(),
            ..DrawingChange::default()
        };
        (change != nothing).then_some(change)
    });
    SchematicChanges {
        connections,
        parts: part_changes(&pairs, &on_sheet),
        sheets_added: only_in(after, before),
        sheets_removed: only_in(before, after),
        drawing: drawing.collect(),
    }
}

/// A symbol's own path, which tells apart the uses of a sheet.
fn path(symbol: &Part) -> &str {
    symbol.links.first().unwrap_or(&symbol.id)
}

fn on_board(part: &Part) -> Place {
    Place {
        sheet: None,
        layer: part.layer.clone(),
        at_mm: part.at_mm,
    }
}

pub fn boards(before: &BoardDetails, after: &BoardDetails) -> BoardChanges {
    let pairs = Pairs::of(&before.parts, &after.parts, |p| p.id.clone());
    let moved = pairs.both.iter().filter_map(|(old, new)| {
        let distance = distance(old.at_mm, new.at_mm);
        let turned = turn(old.rotation_deg, new.rotation_deg);
        let side = new.layer.clone().filter(|_| old.layer != new.layer);
        (distance > SAME_MM || turned.abs() > 0.01 || side.is_some()).then(|| Move {
            id: new.id.clone(),
            reference: new.reference.clone(),
            distance_mm: distance,
            turned_deg: turned,
            side,
            place: on_board(new),
        })
    });
    let mut board = Changes::default();
    let size = |b: &BoardDetails| b.size_mm.map(|[w, h]| format!("{} x {} mm", number(w), number(h)));
    board.add("Size", size(before), size(after));
    let thickness = |b: &BoardDetails| b.thickness_mm.map(|t| format!("{} mm", number(t)));
    board.add("Thickness", thickness(before), thickness(after));
    let layers = |b: &BoardDetails| (b.copper_layers > 0).then(|| b.copper_layers.to_string());
    board.add("Copper layers", layers(before), layers(after));
    let stackup = |b: &BoardDetails| {
        let layers = b
            .stackup
            .iter()
            .map(|l| format!("{} {} mm", l.name, number(l.thickness_mm)));
        (!b.stackup.is_empty()).then(|| layers.collect::<Vec<_>>().join(", "))
    };
    board.add("Stackup", stackup(before), stackup(after));
    board.add("Finish", before.finish.clone(), after.finish.clone());
    let zones = |b: &BoardDetails| (b.zones > 0).then(|| b.zones.to_string());
    board.add("Zones", zones(before), zones(after));
    BoardChanges {
        connections: connections(&pairs, &before.nets, &after.nets, Missing::Nothing, &on_board),
        parts: part_changes(&pairs, &on_board),
        moved: moved.collect(),
        board: board.0,
        copper: copper(before, after),
    }
}

/// Every setting that differs, by its path, e.g. `board.design_settings.rules.min_clearance`.
pub fn settings(before: &Value, after: &Value) -> Vec<Change> {
    fn leaves(at: String, value: &Value, all: &mut BTreeMap<String, String>) {
        let below = |key: &str| {
            if at.is_empty() {
                key.to_owned()
            } else {
                format!("{at}.{key}")
            }
        };
        match value {
            Value::Object(entries) => entries.iter().for_each(|(k, v)| leaves(below(k), v, all)),
            Value::Array(entries) => {
                for (i, entry) in entries.iter().enumerate() {
                    // An entry that has a name, such as a net class, keeps it when others come and go.
                    let name = entry.get("name").and_then(Value::as_str).map(str::to_owned);
                    leaves(below(&name.unwrap_or_else(|| (i + 1).to_string())), entry, all);
                }
            }
            Value::Null => {}
            Value::String(text) => drop(all.insert(at, text.clone())),
            other => drop(all.insert(at, other.to_string())),
        }
    }
    let read = |value| {
        let mut all = BTreeMap::new();
        leaves(String::new(), value, &mut all);
        all
    };
    let mut changes = Changes::default();
    changes.add_all(&read(before), &read(after));
    changes.0
}

/// The parts of two states, matched by id and then by reference.
struct Pairs<'a> {
    both: Vec<(&'a Part, &'a Part)>,
    gone: Vec<&'a Part>,
    new: Vec<&'a Part>,
}

impl<'a> Pairs<'a> {
    fn of(before: &'a [Part], after: &'a [Part], id: impl Fn(&Part) -> String) -> Self {
        let mut both = vec![];
        let (gone, new) = matched(before.iter().collect(), after.iter().collect(), &mut both, |p| {
            Some(id(p))
        });
        // A part that was drawn again has a new id, and is still the same part to people.
        let (gone, new) = matched(gone, new, &mut both, |p| {
            (!p.reference.is_empty() && !p.reference.ends_with('?')).then(|| (p.reference.clone(), p.unit))
        });
        both.sort_by_cached_key(|(_, new)| natural(&new.reference));
        Self { both, gone, new }
    }
}

/// Moves the pairs with the same key to `both`, and gives the rest. A key that is there twice in one
/// state says nothing.
fn matched<'a, K: std::hash::Hash + Eq>(
    before: Vec<&'a Part>,
    after: Vec<&'a Part>,
    both: &mut Vec<(&'a Part, &'a Part)>,
    key: impl Fn(&Part) -> Option<K>,
) -> (Vec<&'a Part>, Vec<&'a Part>) {
    let index = |parts: &[&'a Part]| {
        let mut by_key: HashMap<K, Option<usize>> = HashMap::new();
        for (i, part) in parts.iter().enumerate() {
            if let Some(key) = key(part) {
                by_key.entry(key).and_modify(|known| *known = None).or_insert(Some(i));
            }
        }
        by_key
    };
    let (old, new) = (index(&before), index(&after));
    let pairs: HashMap<usize, usize> = old
        .into_iter()
        .filter_map(|(key, i)| Some((i?, (*new.get(&key)?)?)))
        .collect();
    both.extend(pairs.iter().map(|(&i, &j)| (before[i], after[j])));
    let taken: BTreeSet<usize> = pairs.values().copied().collect();
    let rest = |parts: Vec<&'a Part>, is_taken: &dyn Fn(usize) -> bool| {
        let parts = parts.into_iter().enumerate();
        parts.filter(|(i, _)| !is_taken(*i)).map(|(_, p)| p).collect()
    };
    (
        rest(before, &|i| pairs.contains_key(&i)),
        rest(after, &|i| taken.contains(&i)),
    )
}

/// What a pin without a net means.
#[derive(Clone, Copy, PartialEq)]
enum Missing {
    /// KiCad's netlist gives a net to every pin, so the pin could not be told apart.
    Unknown,
    /// Pads of a board may have no net.
    Nothing,
}

/// The net of a pin by its index, `Some(None)` for no connection and `None` if it is not known.
fn net_of(pin: &Pin, nets: &[String], missing: Missing) -> Option<Option<usize>> {
    match pin.net {
        None if missing == Missing::Unknown => None,
        None => Some(None),
        Some(net) => Some(Some(net).filter(|n| nets.get(*n).is_some_and(|name| !is_nothing(name)))),
    }
}

/// KiCad's names for a pin that is connected to nothing.
fn is_nothing(net: &str) -> bool {
    net.is_empty() || net.starts_with("unconnected-(")
}

/// KiCad made this name from one of the net's pins, so it says nothing about the net.
fn is_made_up(net: &str) -> bool {
    net.starts_with("Net-(")
}

fn connections(
    pairs: &Pairs,
    old_nets: &[String],
    new_nets: &[String],
    missing: Missing,
    place: &dyn Fn(&Part) -> Place,
) -> Connections {
    // The pins of each net. Pins are the same in both states if their parts and numbers are.
    type Pins = BTreeMap<usize, BTreeSet<(usize, String)>>;
    let pins_of = |parts: &[&Part], nets: &[String]| {
        let mut all = Pins::new();
        for (i, part) in parts.iter().enumerate() {
            for pin in &part.pins {
                if let Some(Some(net)) = net_of(pin, nets, missing) {
                    all.entry(net).or_default().insert((i, pin.number.clone()));
                }
            }
        }
        all
    };
    let kept = pairs.both.len();
    let old_parts: Vec<&Part> = pairs
        .both
        .iter()
        .map(|p| p.0)
        .chain(pairs.gone.iter().copied())
        .collect();
    let new_parts: Vec<&Part> = pairs
        .both
        .iter()
        .map(|p| p.1)
        .chain(pairs.new.iter().copied())
        .collect();
    let (old, new) = (pins_of(&old_parts, old_nets), pins_of(&new_parts, new_nets));
    let same = same_nets(&old, &new, old_nets, new_nets, kept);

    let list = |net: usize, pins: &BTreeSet<(usize, String)>, parts: &[&Part], names: &[String]| {
        let mut pins: Vec<String> = pins
            .iter()
            .map(|(i, n)| format!("{}.{n}", parts[*i].reference))
            .collect();
        pins.sort_by_cached_key(|pin| natural(pin));
        pins.dedup();
        Net {
            name: names[net].clone(),
            pins,
        }
    };
    let still: BTreeSet<usize> = same.values().copied().collect();
    let mut found = Connections {
        added: new
            .iter()
            .filter(|(net, _)| !still.contains(net))
            .map(|(net, pins)| list(*net, pins, &new_parts, new_nets))
            .collect(),
        removed: old
            .iter()
            .filter(|(net, _)| !same.contains_key(net))
            .map(|(net, pins)| list(*net, pins, &old_parts, old_nets))
            .collect(),
        renamed: same
            .iter()
            .map(|(a, b)| (&old_nets[*a], &new_nets[*b]))
            .filter(|(a, b)| a != b && !(is_made_up(a) && is_made_up(b)))
            .map(|(before, after)| Renamed {
                before: before.clone(),
                after: after.clone(),
            })
            .collect(),
        pins: vec![],
    };

    let name = |net: Option<usize>, nets: &[String]| net.map(|n| nets[n].clone());
    for (old, new) in &pairs.both {
        let numbers = |part: &Part, nets: &[String]| {
            let mut all: BTreeMap<String, (String, Option<Option<usize>>)> = BTreeMap::new();
            for pin in &part.pins {
                // Pads that share a number are one connection.
                let net = net_of(pin, nets, missing);
                let entry = all.entry(pin.number.clone()).or_insert_with(|| (pin.name.clone(), net));
                if let (Some(None), Some(Some(_))) = (entry.1, net) {
                    entry.1 = net;
                }
            }
            all
        };
        let (was, is) = (numbers(old, old_nets), numbers(new, new_nets));
        let all: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
        for number in all {
            // A pin that the part does not have is connected to nothing.
            let before = was.get(number).map_or(Some(None), |p| p.1);
            let after = is.get(number).map_or(Some(None), |p| p.1);
            let (Some(before), Some(after)) = (before, after) else {
                continue;
            };
            if before.and_then(|net| same.get(&net).copied()) == after && before.is_some() == after.is_some() {
                continue;
            }
            found.pins.push(PinChange {
                part: new.id.clone(),
                reference: new.reference.clone(),
                number: number.clone(),
                name: is
                    .get(number)
                    .or(was.get(number))
                    .map(|p| p.0.clone())
                    .unwrap_or_default(),
                before: name(before, old_nets),
                after: name(after, new_nets),
                place: place(new),
            });
        }
    }
    found
        .pins
        .sort_by_cached_key(|p| (natural(&p.reference), natural(&p.number)));
    found
}

/// Which net of the newer state each net of the older one is.
fn same_nets(
    old: &BTreeMap<usize, BTreeSet<(usize, String)>>,
    new: &BTreeMap<usize, BTreeSet<(usize, String)>>,
    old_names: &[String],
    new_names: &[String],
    kept: usize,
) -> BTreeMap<usize, usize> {
    let mut same = BTreeMap::new();
    let mut taken = BTreeSet::new();
    // A name that somebody gave is the net, whatever is connected to it.
    let given: HashMap<&str, usize> = new
        .keys()
        .map(|n| (new_names[*n].as_str(), *n))
        .filter(|(name, _)| !is_made_up(name))
        .collect();
    for net in old.keys() {
        if let Some(other) = given.get(old_names[*net].as_str()) {
            same.insert(*net, *other);
            taken.insert(*other);
        }
    }
    // The rest is matched by the pins they share, the most first.
    let mut of_pin: HashMap<&(usize, String), usize> = HashMap::new();
    for (net, pins) in new.iter().filter(|(net, _)| !taken.contains(*net)) {
        of_pin.extend(pins.iter().filter(|(part, _)| *part < kept).map(|pin| (pin, *net)));
    }
    let mut shared: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (net, pins) in old.iter().filter(|(net, _)| !same.contains_key(*net)) {
        for other in pins.iter().filter_map(|pin| of_pin.get(pin)) {
            *shared.entry((*net, *other)).or_default() += 1;
        }
    }
    let mut candidates: Vec<_> = shared.into_iter().collect();
    candidates.sort_by_key(|((a, b), count)| (std::cmp::Reverse(*count), old_names[*a] != new_names[*b]));
    for ((a, b), count) in candidates {
        // At least half of its pins, or it is another net that got one of them.
        if count * 2 >= old[&a].len() && !same.contains_key(&a) && taken.insert(b) {
            same.insert(a, b);
        }
    }
    same
}

fn part_changes(pairs: &Pairs, place: &dyn Fn(&Part) -> Place) -> Vec<PartChange> {
    let whole = |part: &Part, what| PartChange {
        id: part.id.clone(),
        reference: part.reference.clone(),
        value: part.value.clone(),
        place: place(part),
        what,
    };
    let mut all: Vec<PartChange> = pairs.new.iter().map(|p| whole(p, PartWhat::Added)).collect();
    all.extend(pairs.gone.iter().map(|p| whole(p, PartWhat::Removed)));
    for (old, new) in &pairs.both {
        let mut changes = Changes::default();
        let text = |text: &str| Some(text.to_owned()).filter(|t| !t.is_empty());
        changes.add("Reference", text(&old.reference), text(&new.reference));
        changes.add("Value", text(&old.value), text(&new.value));
        changes.add("Library", text(&old.library), text(&new.library));
        let fitted = |part: &Part| Some(if part.not_fitted { "no" } else { "yes" }.to_owned());
        changes.add("Fitted", fitted(old), fitted(new));
        changes.add_all(&old.fields, &new.fields);
        if !changes.0.is_empty() {
            all.push(whole(new, PartWhat::Changed { changes: changes.0 }));
        }
    }
    all.sort_by_cached_key(|p| natural(&p.reference));
    // The units of one part have the same fields, and come and go together.
    all.dedup_by(|b, a| a.reference == b.reference && !a.reference.ends_with('?') && a.what == b.what);
    all
}

fn copper(before: &BoardDetails, after: &BoardDetails) -> Vec<CopperChange> {
    type Shape = (String, i64, Vec<[i64; 2]>);
    #[derive(Default)]
    struct Copper {
        tracks: BTreeMap<Shape, usize>,
        vias: BTreeMap<Shape, usize>,
        length: f64,
        area: f64,
    }
    let read = |board: &BoardDetails| {
        let mut nets: BTreeMap<String, Copper> = BTreeMap::new();
        let name = |net: Option<usize>| net.and_then(|n| board.nets.get(n)).cloned().unwrap_or_default();
        for track in &board.tracks {
            let copper = nets.entry(name(track.net)).or_default();
            let mut points: Vec<[i64; 2]> = track.points.iter().map(|p| p.map(grid)).collect();
            // A track has no direction.
            if points.last() < points.first() {
                points.reverse();
            }
            let shape = (track.layer.clone(), grid(track.width_mm), points);
            *copper.tracks.entry(shape).or_default() += 1;
            copper.length += length(&track.points);
        }
        for via in &board.vias {
            let shape = (via.layers.join(" "), grid(via.diameter_mm), vec![via.at_mm.map(grid)]);
            *nets.entry(name(via.net)).or_default().vias.entry(shape).or_default() += 1;
        }
        for fill in &board.fills {
            nets.entry(name(fill.net)).or_default().area += area(&fill.points);
        }
        nets
    };
    let more = |a: &BTreeMap<Shape, usize>, b: &BTreeMap<Shape, usize>| -> usize {
        a.iter()
            .map(|(shape, n)| n.saturating_sub(b.get(shape).copied().unwrap_or(0)))
            .sum()
    };
    let (old, new) = (read(before), read(after));
    let nothing = Copper::default();
    let nets: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    nets.into_iter()
        .filter_map(|net| {
            let (a, b) = (old.get(net).unwrap_or(&nothing), new.get(net).unwrap_or(&nothing));
            let change = CopperChange {
                net: net.clone(),
                tracks_added: more(&b.tracks, &a.tracks),
                tracks_removed: more(&a.tracks, &b.tracks),
                vias_added: more(&b.vias, &a.vias),
                vias_removed: more(&a.vias, &b.vias),
                length_before_mm: a.length,
                length_after_mm: b.length,
                area_before_mm2: a.area,
                area_after_mm2: b.area,
            };
            let moved = change.tracks_added + change.tracks_removed + change.vias_added + change.vias_removed;
            (moved > 0 || (a.area - b.area).abs() > SAME_MM2).then_some(change)
        })
        .collect()
}

fn drawing(id: &str, before: &SheetDetails, after: &SheetDetails) -> DrawingChange {
    let old: HashMap<&str, &Part> = before.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let moved = after.parts.iter().filter(|new| {
        old.get(new.id.as_str()).is_some_and(|old| {
            distance(old.at_mm, new.at_mm) > SAME_MM || turn(old.rotation_deg, new.rotation_deg).abs() > 0.01
        })
    });
    let wires = |sheet: &SheetDetails| {
        counted(sheet.wires.iter().map(|w| {
            let mut ends = w.ends.map(|p| p.map(grid));
            ends.sort_unstable();
            ends
        }))
    };
    let labels = |sheet: &SheetDetails| counted(sheet.labels.iter().map(|l| (l.text.clone(), l.at_mm.map(grid))));
    let mut page = Changes::default();
    let mut text = |property: &str, a: &str, b: &str| {
        let some = |t: &str| Some(t.to_owned()).filter(|t| !t.is_empty());
        page.add(property, some(a), some(b));
    };
    text("Page", &before.paper, &after.paper);
    text("Title", &before.title, &after.title);
    text("Date", &before.date, &after.date);
    text("Revision", &before.revision, &after.revision);
    text("Company", &before.company, &after.company);
    text("Comments", &before.comments.join(" / "), &after.comments.join(" / "));
    let mut symbols: Vec<String> = moved.map(|p| p.reference.clone()).collect();
    symbols.sort_by_cached_key(|r| natural(r));
    DrawingChange {
        sheet: id.to_owned(),
        symbols,
        wires: apart(&wires(before), &wires(after)),
        labels: apart(&labels(before), &labels(after)),
        page: page.0,
    }
}

fn counted<T: Ord>(all: impl Iterator<Item = T>) -> BTreeMap<T, usize> {
    let mut counts = BTreeMap::new();
    for one in all {
        *counts.entry(one).or_default() += 1;
    }
    counts
}

/// How many are only in one of the two. One that moved is gone here and new there, and counts once.
fn apart<T: Ord>(a: &BTreeMap<T, usize>, b: &BTreeMap<T, usize>) -> usize {
    let only = |a: &BTreeMap<T, usize>, b: &BTreeMap<T, usize>| -> usize {
        a.iter()
            .map(|(k, n)| n.saturating_sub(b.get(k).copied().unwrap_or(0)))
            .sum()
    };
    only(a, b).max(only(b, a))
}

#[derive(Default)]
struct Changes(Vec<Change>);

impl Changes {
    fn add(&mut self, property: &str, before: Option<String>, after: Option<String>) {
        if before != after {
            self.0.push(Change {
                property: property.to_owned(),
                before,
                after,
            });
        }
    }

    fn add_all(&mut self, before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) {
        let properties: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        for property in properties {
            self.add(property, before.get(property).cloned(), after.get(property).cloned());
        }
    }
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// From one direction to another the short way.
fn turn(from: f64, to: f64) -> f64 {
    let turn = (to - from).rem_euclid(360.0);
    if turn > 180.0 {
        turn - 360.0
    } else {
        turn
    }
}

/// In steps of 0.1 µm, so that places can be compared.
fn grid(mm: f64) -> i64 {
    (mm * 10_000.0).round() as i64
}

/// Without the noise of a calculation at its end.
fn number(value: f64) -> String {
    ((value * 10_000.0).round() / 10_000.0).to_string()
}

/// The length of a track, or of the arc through three points.
fn length(points: &[[f64; 2]]) -> f64 {
    let [a, b, c] = points else {
        return points.windows(2).map(|p| distance(p[0], p[1])).sum();
    };
    let (ab, bc, ca) = (distance(*a, *b), distance(*b, *c), distance(*c, *a));
    let twice = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
    if twice < 1e-9 {
        return ab + bc;
    }
    // The angle at the circle's centre over each half is twice the one at the far corner.
    let radius = ab * bc * ca / (2.0 * twice);
    let half = |chord: f64| 2.0 * radius * (chord / (2.0 * radius)).min(1.0).asin();
    // Through the middle point, so neither half is more than a half circle.
    half(ab) + half(bc)
}

fn area(points: &[[f64; 2]]) -> f64 {
    let next = points.iter().cycle().skip(1);
    let twice: f64 = points.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    twice.abs() / 2.0
}

/// A key that puts R2 before R10.
fn natural(text: &str) -> Vec<(String, u64)> {
    let mut parts = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(digits);
        let end = tail.find(|c: char| !c.is_ascii_digit()).unwrap_or(tail.len());
        let (digits, tail) = tail.split_at(end);
        parts.push((word.to_owned(), digits.parse().unwrap_or(0)));
        rest = tail;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details::{Fill, Label, Track, Via, Wire};
    use serde_json::json;

    fn part(reference: &str, value: &str, nets: &[Option<usize>]) -> Part {
        let pins = nets.iter().enumerate().map(|(i, net)| Pin {
            number: (i + 1).to_string(),
            name: String::new(),
            net: *net,
            at_mm: [0.0, 0.0],
            pad: None,
        });
        Part {
            id: format!("id-{reference}"),
            reference: reference.into(),
            value: value.into(),
            unit: None,
            library: "Device:R".into(),
            layer: Some("F.Cu".into()),
            at_mm: [10.0, 10.0],
            rotation_deg: 0.0,
            not_fitted: false,
            fields: BTreeMap::new(),
            links: vec![format!("/id-{reference}")],
            outline: vec![],
            pins: pins.collect(),
        }
    }

    fn sheet(nets: &[&str], parts: Vec<Part>) -> SchematicDetails {
        SchematicDetails {
            nets: nets.iter().map(|n| n.to_string()).collect(),
            sheets: BTreeMap::from([(
                "/root".to_owned(),
                SheetDetails {
                    parts,
                    ..SheetDetails::default()
                },
            )]),
        }
    }

    fn board(parts: Vec<Part>) -> BoardDetails {
        BoardDetails {
            size_mm: Some([45.0, 28.0]),
            thickness_mm: Some(1.6),
            copper_layers: 2,
            stackup: vec![],
            finish: None,
            nets: vec!["GND".into(), "SDA".into()],
            tracks: vec![],
            vias: vec![],
            zones: 1,
            fills: vec![],
            parts,
        }
    }

    fn pins(connections: &Connections) -> Vec<String> {
        let net = |n: &Option<String>| n.clone().unwrap_or("-".into());
        let pins = connections.pins.iter();
        pins.map(|p| format!("{}.{} {} {}", p.reference, p.number, net(&p.before), net(&p.after)))
            .collect()
    }

    #[test]
    fn finds_a_swapped_pair_of_pins() {
        let nets = ["SCL", "SDA"];
        let u1 = || part("U1", "MCU", &[Some(0), Some(1)]);
        let before = sheet(&nets, vec![u1(), part("U2", "SHT40", &[Some(0), Some(1)])]);
        let after = sheet(&nets, vec![u1(), part("U2", "SHT40", &[Some(1), Some(0)])]);
        let found = schematics(&before, &after);
        let connections = found.connections.as_ref().unwrap();
        assert_eq!(pins(connections), ["U2.1 SCL SDA", "U2.2 SDA SCL"]);
        assert!(connections.added.is_empty() && connections.removed.is_empty() && connections.renamed.is_empty());
        assert!(found.parts.is_empty());
        assert_eq!(found.same_circuit(), Some(false));
    }

    #[test]
    fn tells_a_new_name_from_a_new_net() {
        // The net between R1 and U1 gets a name, and R2 comes onto it.
        let before = sheet(
            &["GND", "Net-(R1-Pad2)", "unconnected-(U1-Pad2)"],
            vec![
                part("R1", "10k", &[Some(0), Some(1)]),
                part("U1", "MCU", &[Some(1), Some(2)]),
            ],
        );
        let after = sheet(
            &["EN", "GND", "Net-(R2-Pad1)"],
            vec![
                part("R1", "10k", &[Some(1), Some(0)]),
                part("U1", "MCU", &[Some(0), Some(2)]),
                part("R2", "1k", &[Some(2), Some(0)]),
            ],
        );
        let found = schematics(&before, &after);
        let connections = found.connections.unwrap();
        let renamed = &connections.renamed[..];
        assert!(matches!(renamed, [r] if r.before == "Net-(R1-Pad2)" && r.after == "EN"));
        assert_eq!(connections.added.len(), 1);
        assert_eq!(connections.added[0].pins, ["R2.1", "U1.2"]);
        assert_eq!(pins(&connections), ["U1.2 - Net-(R2-Pad1)"]);
        assert!(matches!(&found.parts[..], [p] if p.reference == "R2" && p.what == PartWhat::Added));
    }

    #[test]
    fn names_that_kicad_makes_up_are_no_change() {
        // Another number for R1 changes the name of its net too.
        let before = sheet(
            &["GND", "Net-(R1-Pad2)"],
            vec![part("R1", "10k", &[Some(0), Some(1)]), part("U1", "MCU", &[Some(1)])],
        );
        let mut r7 = part("R7", "10k", &[Some(0), Some(1)]);
        r7.id = "id-R1".into();
        r7.links = vec!["/id-R1".into()];
        let after = sheet(&["GND", "Net-(R7-Pad2)"], vec![r7, part("U1", "MCU", &[Some(1)])]);
        let found = schematics(&before, &after);
        assert!(found.connections.unwrap().is_empty());
        let PartWhat::Changed { changes } = &found.parts[0].what else {
            panic!()
        };
        assert_eq!(changes[0].property, "Reference");
    }

    #[test]
    fn a_tidied_sheet_is_the_same_circuit() {
        let make = |at, wire: [[f64; 2]; 2]| {
            let mut r1 = part("R1", "10k", &[Some(0)]);
            r1.at_mm = at;
            let mut all = sheet(&["GND"], vec![r1]);
            let page = all.sheets.get_mut("/root").unwrap();
            page.wires.push(Wire {
                net: Some(0),
                ends: wire,
            });
            page.labels.push(Label {
                net: Some(0),
                text: "GND".into(),
                at_mm: at,
            });
            all
        };
        let before = make([10.0, 10.0], [[0.0, 0.0], [5.0, 0.0]]);
        let found = schematics(&before, &make([20.0, 10.0], [[0.0, 0.0], [9.0, 0.0]]));
        assert_eq!(found.same_circuit(), Some(true));
        let [drawing] = &found.drawing[..] else { panic!() };
        assert_eq!(drawing.symbols, ["R1"]);
        assert_eq!((drawing.wires, drawing.labels), (1, 1));
        // A wire drawn from the other end is the same wire.
        let turned = make([10.0, 10.0], [[5.0, 0.0], [0.0, 0.0]]);
        assert!(schematics(&before, &turned).drawing.is_empty());
    }

    #[test]
    fn says_so_if_the_connections_are_not_known() {
        let before = sheet(&["GND"], vec![part("R1", "10k", &[Some(0)])]);
        let after = sheet(&[], vec![part("R1", "22k", &[None])]);
        let found = schematics(&before, &after);
        assert_eq!(found.connections, None);
        assert_eq!(found.same_circuit(), None);
        assert_eq!(found.parts.len(), 1);
    }

    #[test]
    fn lists_a_changed_part_once_with_all_that_changed() {
        let unit = |n: u32, value: &str, mpn: &str| {
            let mut unit = part("U1", value, &[]);
            unit.unit = Some(n);
            unit.id = format!("unit-{n}");
            unit.links = vec![format!("/unit-{n}")];
            unit.fields.insert("MPN".into(), mpn.into());
            unit
        };
        let before = sheet(&[], vec![unit(1, "LM358", "A"), unit(2, "LM358", "A")]);
        let after = sheet(&[], vec![unit(1, "LM2904", "B"), unit(2, "LM2904", "B")]);
        let found = schematics(&before, &after);
        let [change] = &found.parts[..] else {
            panic!("{:?}", found.parts)
        };
        let PartWhat::Changed { changes } = &change.what else {
            panic!()
        };
        assert_eq!(
            changes.iter().map(|c| c.property.as_str()).collect::<Vec<_>>(),
            ["Value", "MPN"]
        );
    }

    #[test]
    fn a_part_that_was_drawn_again_is_the_same_part() {
        let before = sheet(&["GND"], vec![part("R1", "10k", &[Some(0)])]);
        let mut again = part("R1", "10k", &[Some(0)]);
        again.id = "other".into();
        again.links = vec!["/other".into()];
        let found = schematics(&before, &sheet(&["GND"], vec![again]));
        assert_eq!(found.same_circuit(), Some(true));
    }

    #[test]
    fn finds_what_moved_on_the_board() {
        let before = board(vec![part("U1", "", &[Some(1)]), part("R2", "", &[None])]);
        let mut u1 = part("U1", "", &[Some(1)]);
        u1.at_mm = [13.0, 14.0];
        u1.rotation_deg = 270.0;
        let mut r2 = part("R2", "", &[Some(0)]);
        r2.layer = Some("B.Cu".into());
        let mut after = board(vec![u1, r2]);
        after.size_mm = Some([45.0, 30.0]);
        let found = boards(&before, &after);
        let [r2, u1] = &found.moved[..] else { panic!() };
        assert_eq!((u1.distance_mm, u1.turned_deg, &u1.side), (5.0, -90.0, &None));
        assert_eq!(r2.side.as_deref(), Some("B.Cu"));
        assert_eq!(pins(&found.connections), ["R2.1 - GND"]);
        assert!(matches!(&found.board[..], [c] if c.after.as_deref() == Some("45 x 30 mm")));
        assert!(found.parts.is_empty() && found.copper.is_empty());
    }

    #[test]
    fn counts_copper_by_net() {
        let track = |net, points: &[[f64; 2]]| Track {
            net: Some(net),
            layer: "F.Cu".into(),
            width_mm: 0.2,
            points: points.to_vec(),
        };
        let mut before = board(vec![]);
        before.tracks = vec![track(0, &[[0.0, 0.0], [3.0, 4.0]]), track(1, &[[0.0, 0.0], [1.0, 0.0]])];
        let mut after = board(vec![]);
        // The first is only drawn from its other end. The second became a half circle.
        after.tracks = vec![
            track(0, &[[3.0, 4.0], [0.0, 0.0]]),
            track(1, &[[-1.0, 0.0], [0.0, 1.0], [1.0, 0.0]]),
        ];
        after.vias.push(Via {
            net: Some(1),
            layers: vec!["F.Cu".into(), "B.Cu".into()],
            at_mm: [1.0, 0.0],
            diameter_mm: 0.6,
        });
        let [sda] = &boards(&before, &after).copper[..] else {
            panic!()
        };
        assert_eq!(
            (sda.net.as_str(), sda.tracks_added, sda.tracks_removed, sda.vias_added),
            ("SDA", 1, 1, 1)
        );
        assert!((sda.length_after_mm - std::f64::consts::PI).abs() < 1e-9);
        after.tracks = before.tracks.clone();
        after.vias.clear();
        after.fills.push(Fill {
            net: Some(0),
            layer: "B.Cu".into(),
            points: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 3.0], [0.0, 3.0]],
        });
        let [gnd] = &boards(&before, &after).copper[..] else {
            panic!()
        };
        assert_eq!((gnd.net.as_str(), gnd.area_after_mm2), ("GND", 6.0));
    }

    #[test]
    fn lists_settings_by_their_place() {
        let before = json!({ "rules": { "min_clearance": 0.2 }, "classes": [{ "name": "Default", "w": 0.2 }] });
        let after = json!({
            "rules": { "min_clearance": 0.1 },
            "classes": [{ "name": "Power", "w": 0.5 }, { "name": "Default", "w": 0.2 }],
        });
        let found: Vec<_> = settings(&before, &after)
            .into_iter()
            .map(|c| (c.property, c.before.unwrap_or_default(), c.after.unwrap_or_default()))
            .collect();
        let row = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
        assert_eq!(
            found,
            [
                row("classes.Power.name", "", "Power"),
                row("classes.Power.w", "", "0.5"),
                row("rules.min_clearance", "0.2", "0.1"),
            ]
        );
    }

    #[test]
    fn sorts_as_people_count() {
        let mut all = ["R10", "R2", "C1", "R2.10", "R2.9"];
        all.sort_by_cached_key(|r| natural(r));
        assert_eq!(all, ["C1", "R2", "R2.9", "R2.10", "R10"]);
    }
}
