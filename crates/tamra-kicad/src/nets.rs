// SPDX-License-Identifier: GPL-3.0-or-later
//! Which net each wire and label of a schematic is on. What touches what is worked out here; the
//! names, and which pins have them, come from KiCad's own netlist. Where the two do not agree, no
//! net is given.

use std::collections::{BTreeSet, HashMap};

use kicad_cli_runner::netlist::Netlist;
use kicad_domain::schematic::SchematicDesign;
use kicad_domain::Point;
use tamra_core::details::SchematicDetails;

/// Something that joins places that no wire joins.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Joint {
    /// A place on a sheet.
    At(usize, i64, i64),
    /// A name that counts on one sheet.
    Local(usize, String),
    /// A sheet's hierarchical label, and the pin of that name on its symbol.
    Port(usize, String),
    Global(String),
}

/// Everything that is joined, over all sheets.
#[derive(Default)]
pub struct Joints {
    ids: HashMap<Joint, usize>,
    parent: Vec<usize>,
}

/// What a power symbol names: its value, on its own sheet or on all.
pub struct Power {
    pub at: Point,
    pub name: String,
    pub local: bool,
}

impl Joints {
    fn id(&mut self, joint: Joint) -> usize {
        let next = self.parent.len();
        let id = *self.ids.entry(joint).or_insert(next);
        if id == next {
            self.parent.push(id);
        }
        id
    }

    fn root(&mut self, mut id: usize) -> usize {
        while self.parent[id] != id {
            self.parent[id] = self.parent[self.parent[id]];
            id = self.parent[id];
        }
        id
    }

    fn join(&mut self, a: Joint, b: Joint) {
        let (a, b) = (self.id(a), self.id(b));
        let (a, b) = (self.root(a), self.root(b));
        self.parent[a] = b;
    }

    /// Joins what one sheet joins. `below` gives the sheet that a sheet symbol, by its id, stands for.
    pub fn add_sheet(
        &mut self,
        sheet: usize,
        design: &SchematicDesign,
        power: &[Power],
        below: impl Fn(&str) -> Option<usize>,
    ) {
        let at = |p: Point| Joint::At(sheet, p.x.0, p.y.0);
        for wire in &design.wires {
            self.join(at(wire.start), at(wire.end));
        }
        // A wire's ends connect by being at the same place; along it, only junctions and labels do.
        let named = design
            .labels
            .iter()
            .map(|l| (l.position, Joint::Local(sheet, l.text.clone())))
            .chain(
                design
                    .hier_labels
                    .iter()
                    .map(|l| (l.position, Joint::Port(sheet, l.text.clone()))),
            )
            .chain(
                design
                    .global_labels
                    .iter()
                    .map(|l| (l.position, Joint::Global(l.text.clone()))),
            );
        let mut along: Vec<Point> = design.junctions.iter().map(|j| j.position).collect();
        for (place, name) in named {
            self.join(at(place), name);
            along.push(place);
        }
        for place in along {
            for wire in design.wires.iter().filter(|w| on_segment(place, w.start, w.end)) {
                self.join(at(place), at(wire.start));
            }
        }
        for p in power {
            let name = match p.local {
                true => Joint::Local(sheet, p.name.clone()),
                false => Joint::Global(p.name.clone()),
            };
            self.join(at(p.at), name);
        }
        for symbol in &design.sheets {
            let Some(child) = below(&symbol.id) else { continue };
            for pin in &symbol.pins {
                self.join(at(pin.position), Joint::Port(child, pin.name.clone()));
            }
        }
    }

    /// A number shared by all that is joined to this place.
    pub fn group(&mut self, sheet: usize, place: Point) -> usize {
        let id = self.id(Joint::At(sheet, place.x.0, place.y.0));
        self.root(id)
    }
}

fn on_segment(p: Point, a: Point, b: Point) -> bool {
    let (px, py) = (i128::from(p.x.0), i128::from(p.y.0));
    let (ax, ay, bx, by) = (a.x.0.into(), a.y.0.into(), b.x.0.into(), b.y.0.into());
    (bx - ax) * (py - ay) == (by - ay) * (px - ax)
        && (i128::min(ax, bx)..=i128::max(ax, bx)).contains(&px)
        && (i128::min(ay, by)..=i128::max(ay, by)).contains(&py)
}

/// Replaces the group numbers in `details` by nets. Without a netlist nothing has a net.
pub fn name(details: &mut SchematicDetails, netlist: Option<&Netlist>) {
    // `None` for parts that share a reference, such as those without a number yet, on different nets.
    let mut of_pin: HashMap<(&str, &str), Option<String>> = HashMap::new();
    for net in netlist.map(|n| n.nets.as_slice()).unwrap_or_default() {
        for node in &net.nodes {
            let name = unescaped(&net.name);
            of_pin
                .entry((&node.reference, &node.pin))
                .and_modify(|known| *known = known.take().filter(|known| *known == name))
                .or_insert_with(|| Some(name.clone()));
        }
    }
    let names: BTreeSet<String> = of_pin.values().flatten().cloned().collect();
    details.nets = names.into_iter().collect();
    let index: HashMap<&str, usize> = details.nets.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();

    // `None` for a group whose pins are on different nets.
    let mut of_group: HashMap<usize, Option<usize>> = HashMap::new();
    for part in details.sheets.values_mut().flat_map(|s| &mut s.parts) {
        for pin in &mut part.pins {
            let known = of_pin
                .get(&(part.reference.as_str(), pin.number.as_str()))
                .and_then(|name| Some(index[name.as_deref()?]));
            let group = std::mem::replace(&mut pin.net, known);
            if let (Some(group), Some(net)) = (group, known) {
                let agreed = of_group.entry(group).or_insert(Some(net));
                if *agreed != Some(net) {
                    *agreed = None;
                }
            }
        }
    }
    for sheet in details.sheets.values_mut() {
        let nets = sheet.wires.iter_mut().map(|w| &mut w.net);
        for net in nets.chain(sheet.labels.iter_mut().map(|l| &mut l.net)) {
            *net = net.and_then(|group| of_group.get(&group).copied().flatten());
        }
    }
}

/// A net's name as people see it. Files write some characters as words in braces.
pub fn unescaped(name: &str) -> String {
    const WORDS: [(&str, &str); 9] = [
        ("{slash}", "/"),
        ("{backslash}", "\\"),
        ("{space}", " "),
        ("{colon}", ":"),
        ("{dblquote}", "\""),
        ("{lt}", "<"),
        ("{gt}", ">"),
        ("{bar}", "|"),
        ("{brace}", "{"),
    ];
    if !name.contains('{') {
        return name.to_owned();
    }
    WORDS
        .iter()
        .fold(name.to_owned(), |name, (word, sign)| name.replace(word, sign))
}
