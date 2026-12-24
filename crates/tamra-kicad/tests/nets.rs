// SPDX-License-Identifier: GPL-3.0-or-later
//! Nets, links and places, read from a project with a sheet used twice.

use std::path::Path;

use kicad_cli_runner::netlist::Netlist;
use tamra_core::details::{BoardDetails, Details, Part, SchematicDetails};
use tamra_kicad::{nets, Project, Unsaved};

const LIBRARY: &str = r##"(lib_symbols
  (symbol "Device:R" (property "Reference" "R" (at 0 0 0))
    (symbol "R_0_1" (rectangle (start -1 -2.54) (end 1 2.54)))
    (symbol "R_1_1" (pin passive line (at 0 3.81 270) (length 1.27) (name "~") (number "1"))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "~") (number "2"))))
  (symbol "Amp:Dual" (property "Reference" "U" (at 0 0 0))
    (symbol "Dual_1_1" (pin input line (at -5.08 0 0) (length 2.54) (name "IN") (number "1")))
    (symbol "Dual_2_1" (pin input line (at -5.08 0 0) (length 2.54) (name "IN") (number "2"))))
  (symbol "power:GND" (power global) (property "Reference" "#PWR" (at 0 0 0))
    (symbol "GND_1_1" (pin power_in line (at 0 0 270) (length 0) (name "~") (number "1"))))
  (symbol "power:PWR_FLAG" (power global) (property "Reference" "#FLG" (at 0 0 0))
    (symbol "PWR_FLAG_1_1" (pin power_out line (at 0 0 90) (length 0) (name "~") (number "1")))))"##;

fn symbol(id: &str, library: &str, value: &str, at: &str, unit: u32, references: &[(&str, &str)]) -> String {
    let instances: String = references
        .iter()
        .map(|(path, reference)| format!(r#"(path "{path}" (reference "{reference}") (unit {unit}))"#))
        .collect();
    format!(
        r#"(symbol (lib_id "{library}") (at {at}) (unit {unit}) (uuid "{id}")
        (property "Reference" "{}" (at 0 0 0)) (property "Value" "{value}" (at 0 0 0))
        (instances (project "amp" {instances})))"#,
        references[0].1
    )
}

fn wire(from: &str, to: &str) -> String {
    format!(r#"(wire (pts (xy {from}) (xy {to})) (uuid "w-{from}"))"#)
}

fn sheet_symbol(id: &str, name: &str, x: u32) -> String {
    format!(
        r#"(sheet (at {x} 40) (size 20 20) (uuid "{id}") (property "Sheetname" "{name}" (at 0 0 0))
        (property "Sheetfile" "stage.kicad_sch" (at 0 0 0)) (pin "SIG" input (at {x} 50 180) (uuid "p-{id}")))"#
    )
}

/// `R1` drives the pins of both stages. In each stage, a resistor goes from the pin to ground, and
/// one half of `U1` hangs on a label.
fn write(dir: &Path) {
    let root = [
        symbol("r1", "Device:R", "1k", "20 53.81 0", 1, &[("/root", "R1")]),
        wire("20 50", "30 50"),
        wire("30 50", "70 50"),
        // Crosses the first without a junction, so it is another net.
        wire("25 45", "25 55"),
        sheet_symbol("s1", "A", 30),
        sheet_symbol("s2", "B", 70),
    ];
    let both = |a, b| [("/root/s1", a), ("/root/s2", b)];
    let stage = [
        r#"(hierarchical_label "SIG" (shape input) (at 10 10 180) (uuid "h1"))"#.to_owned(),
        wire("10 10", "50 10"),
        r#"(junction (at 30 10) (uuid "j1"))"#.to_owned(),
        wire("30 10", "30 20"),
        symbol("r2", "Device:R", "2k", "30 23.81 0", 1, &both("R2", "R3")),
        symbol("g1", "power:GND", "GND", "30 27.62 0", 1, &both("#PWR1", "#PWR2")),
        symbol(
            "f1",
            "power:PWR_FLAG",
            "PWR_FLAG",
            "50 10 0",
            1,
            &both("#FLG1", "#FLG2"),
        ),
        symbol(
            "f2",
            "power:PWR_FLAG",
            "PWR_FLAG",
            "30 27.62 0",
            1,
            &both("#FLG3", "#FLG4"),
        ),
        symbol("u1", "Amp:Dual", "Dual", "85.08 10 0", 1, &both("U1", "U2")),
        symbol("u2", "Amp:Dual", "Dual", "85.08 30 0", 2, &both("U1", "U2")),
        r#"(label "OUT" (at 80 10 0) (uuid "l1"))"#.to_owned(),
        r#"(label "OUT" (at 60 40 0) (uuid "l2"))"#.to_owned(),
        wire("55 40", "65 40"),
    ];
    let sheet = |id: &str, items: String| {
        format!(r#"(kicad_sch (version 20260306) (generator "eeschema") (uuid "{id}") (paper "A4") {LIBRARY} {items})"#)
    };
    std::fs::write(dir.join("amp.kicad_pro"), "{}").unwrap();
    std::fs::write(dir.join("amp.kicad_sch"), sheet("root", root.concat())).unwrap();
    std::fs::write(dir.join("stage.kicad_sch"), sheet("stage", stage.concat())).unwrap();
    std::fs::write(
        dir.join("amp.kicad_pcb"),
        r#"(kicad_pcb (version 20260206) (generator "pcbnew") (general (thickness 1.6)) (paper "A4")
        (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
        (footprint "R:0603" (layer "F.Cu") (uuid "f1") (at 20 30 90) (path "/s1/r2")
          (property "Reference" "R2" (at 0 0 0)) (property "Value" "2k" (at 0 0 0))
          (fp_rect (start -2 -1) (end 2 1) (layer "F.CrtYd"))
          (pad "1" smd roundrect (at -1 0 90) (size 0.8 0.9) (layers "F.Cu" "F.Mask") (net "/A{slash}B") (pinfunction "IN"))
          (pad "2" thru_hole circle (at 1 0 90) (size 1.5 1.5) (drill 0.8) (layers "*.Cu") (net "GND")))
        (footprint "Logo:X" (layer "F.Cu") (uuid "f2") (at 5 5 90) (property "Reference" "X1" (at 0 0 0))
          (fp_text user "far away" (at 50 50) (layer "F.SilkS"))
          (fp_poly (pts (xy 0 0) (xy 3 0) (xy 3 1)) (layer "F.SilkS")) (fp_circle (center 0 0) (end 1 0) (layer "F.SilkS")))
        (segment (start 20 31) (end 30 31) (width 0.25) (layer "F.Cu") (net "/A{slash}B") (uuid "t1"))
        (arc (start 30 31) (mid 32 32) (end 33 34) (width 0.25) (layer "F.Cu") (net "/A{slash}B") (uuid "t2"))
        (via (at 33 34) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "GND") (uuid "v1"))
        (zone (net "GND") (layer "B.Cu") (uuid "z1") (polygon (pts (xy 0 0) (xy 9 0) (xy 9 9)))
          (filled_polygon (layer "B.Cu") (pts (xy 1 1) (xy 8 1) (arc (start 8 2) (mid 7 5) (end 8 8))))))"#,
    )
    .unwrap();
}

const NETLIST: &str = r#"(export (version "E") (nets
  (net (name "/IN") (node (ref "R1") (pin "1")) (node (ref "R2") (pin "1")) (node (ref "R3") (pin "1")))
  (net (name "GND") (node (ref "R2") (pin "2")) (node (ref "R3") (pin "2")))
  (net (name "/A/OUT") (node (ref "U1") (pin "1"))) (net (name "/B/OUT") (node (ref "U2") (pin "1")))
  (net (name "unconnected-(R1-Pad2)") (node (ref "R1") (pin "2")))))"#;

fn read() -> (SchematicDetails, BoardDetails) {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path());
    let loaded = Project::locate(dir.path()).unwrap().load(&Unsaved::default()).unwrap();
    let schematic = loaded.sheets.unwrap().unwrap().details;
    let board = loaded.layers.unwrap().unwrap().details;
    match (schematic, board) {
        (Some(Details::Schematic(schematic)), Some(Details::Board(board))) => (schematic, board),
        other => panic!("{other:?}"),
    }
}

fn part<'a>(details: &'a SchematicDetails, sheet: &str, id: &str) -> &'a Part {
    let parts = &details.sheets[sheet].parts;
    parts.iter().find(|p| p.id == id).unwrap()
}

#[test]
fn wires_and_labels_have_the_net_that_kicad_gives_their_pins() {
    let (mut details, _) = read();
    nets::name(&mut details, Some(&Netlist::parse(NETLIST).unwrap()));
    let name = |net: Option<usize>| net.map(|n| details.nets[n].as_str());
    let wires = |sheet: &str| {
        details.sheets[sheet]
            .wires
            .iter()
            .map(|w| name(w.net))
            .collect::<Vec<_>>()
    };
    assert_eq!(wires("/root"), [Some("/IN"), Some("/IN"), None]);
    // Through the sheet pins; and through a label's name to a wire that touches no pin.
    assert_eq!(wires("/root/s1"), [Some("/IN"), Some("/IN"), Some("/A/OUT")]);
    assert_eq!(wires("/root/s2"), [Some("/IN"), Some("/IN"), Some("/B/OUT")]);
    let labels = |sheet: &str| {
        let labels = details.sheets[sheet].labels.iter();
        labels.map(|l| (l.text.as_str(), name(l.net))).collect::<Vec<_>>()
    };
    // The two flags do not join what they mark.
    assert_eq!(
        labels("/root/s1"),
        [
            ("OUT", Some("/A/OUT")),
            ("OUT", Some("/A/OUT")),
            ("SIG", Some("/IN")),
            ("GND", Some("GND"))
        ]
    );
    let r2 = part(&details, "/root/s1", "r2");
    assert_eq!((name(r2.pins[0].net), name(r2.pins[1].net)), (Some("/IN"), Some("GND")));
    assert_eq!((r2.pins[0].at_mm, r2.pins[0].name.as_str()), ([30.0, 20.0], ""));
    assert_eq!(r2.outline[0], [29.0, 20.0]);
    assert_eq!(r2.outline[2], [31.0, 27.62]);
}

#[test]
fn no_net_is_given_where_kicad_does_not_agree() {
    let (mut details, _) = read();
    let split = NETLIST.replacen(r#"(node (ref "R3") (pin "1"))"#, "", 1).replacen(
        "(nets",
        r#"(nets (net (name "/OTHER") (node (ref "R3") (pin "1")))"#,
        1,
    );
    nets::name(&mut details, Some(&Netlist::parse(&split).unwrap()));
    assert_eq!(details.sheets["/root"].wires[0].net, None);
    let pin = part(&details, "/root/s2", "r2").pins[0].net.unwrap();
    assert_eq!(details.nets[pin], "/OTHER", "KiCad's word on a pin stands");

    // Two parts with one reference: nobody can tell whose pin the netlist means.
    let (mut details, _) = read();
    let twice = NETLIST.replacen("(nets", r#"(nets (net (name "/OTHER") (node (ref "R3") (pin "1")))"#, 1);
    nets::name(&mut details, Some(&Netlist::parse(&twice).unwrap()));
    assert_eq!(part(&details, "/root/s2", "r2").pins[0].net, None);

    let (mut details, _) = read();
    nets::name(&mut details, None);
    assert!(details.nets.is_empty());
    let sheets = details.sheets.values();
    assert!(sheets.flat_map(|s| &s.wires).all(|w| w.net.is_none()));
    assert!(part(&details, "/root/s1", "r2").pins.iter().all(|p| p.net.is_none()));
}

#[test]
fn symbols_and_footprints_are_linked_by_the_path_that_kicad_records() {
    let (details, board) = read();
    assert_eq!(part(&details, "/root", "r1").links, ["/r1"]);
    // The same symbol on the two uses of its sheet is two parts.
    assert_eq!(part(&details, "/root/s1", "r2").links, ["/s1/r2"]);
    assert_eq!(part(&details, "/root/s2", "r2").links, ["/s2/r2"]);
    let half = part(&details, "/root/s1", "u2");
    assert_eq!(
        (half.unit, &half.links[..]),
        (Some(2), &["/s1/u2".to_owned(), "/s1/u1".to_owned()][..])
    );
    let links: Vec<_> = board
        .parts
        .iter()
        .map(|p| (p.reference.as_str(), p.links.len()))
        .collect();
    assert_eq!(links, [("R2", 1), ("X1", 0)]);
    assert_eq!(board.parts[0].links, ["/s1/r2"]);
}

#[test]
fn copper_has_its_place_and_net() {
    let (_, board) = read();
    assert_eq!(board.nets, ["/A/B", "GND"]);
    let r2 = &board.parts[0];
    // Turned a quarter: the courtyard's long side stands up.
    assert_eq!(r2.outline, [[19.0, 32.0], [19.0, 28.0], [21.0, 28.0], [21.0, 32.0]]);
    let (one, two) = (&r2.pins[0], &r2.pins[1]);
    assert_eq!((one.at_mm, one.net, one.name.as_str()), ([20.0, 31.0], Some(0), "IN"));
    let (a, b) = (one.pad.as_ref().unwrap(), two.pad.as_ref().unwrap());
    assert_eq!(
        (a.size_mm, a.corner_mm, &a.layers[..]),
        ([0.8, 0.9], 0.2, &["F.Cu".to_owned()][..])
    );
    assert_eq!((b.corner_mm, b.layers.len()), (0.75, 2));
    assert_eq!(board.tracks[0].points, [[20.0, 31.0], [30.0, 31.0]]);
    assert_eq!(board.tracks[1].points, [[30.0, 31.0], [32.0, 32.0], [33.0, 34.0]]);
    assert_eq!((board.vias[0].net, board.vias[0].diameter_mm), (Some(1), 0.6));
    assert_eq!(board.vias[0].layers, ["F.Cu", "B.Cu"]);
    // A logo has no courtyard or pads, only its shapes.
    assert_eq!(board.parts[1].outline, [[4.0, 6.0], [4.0, 2.0], [6.0, 2.0], [6.0, 6.0]]);
    assert_eq!((board.fills[0].net, board.fills[0].points.len()), (Some(1), 5));
}
