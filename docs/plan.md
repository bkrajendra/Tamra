# Tamra: plan to first useful release

All four steps are done, and 0.1.0 was released on 26 December 2026. This page is kept as a record of that release, in which Tamra only showed designs. Editing with an AI assistant came with 0.2.0 and is described in [ai-workspace-spec.md](ai-workspace-spec.md). The product specification is [spec.md](spec.md).

## Goal

Watch schematic and PCB changes appear in a browser while an AI agent makes them through `kicad-ai-mcp`, without opening KiCad. Tamra must also open any KiCad project by itself, and it never writes to the project. The first release is done when the ten points in section 22 of the spec hold.

## What we have

- **Spec:** `docs/spec.md`, version 1.0, complete enough to build from. 
- **Tamra repo:** a README and nothing else.
- **Reusable Rust code in `thingsvu-tools` 0.23.0:** KiCad file parsers, board and schematic models, `kicad-cli` discovery and process handling, and per-layer PCB SVG export. It has no schematic SVG or GLB export wrapper yet.
- **Live copy support:** sessions already have a `save_copy` call that writes the in-memory design to a folder. The MCP side needs a publisher around it, not a new capture mechanism.

## Steps

### 1. Prove the path end to end

Commit the spec, set up the repo and CI, then build the thinnest working `tamra open <project>`: detect KiCad, copy the project to a snapshot, export SVG, and show one schematic sheet and the PCB layers in the browser.

**Done when:** it opens a real project on your Mac with KiCad closed, and the source file hashes are unchanged.

### 2. Connect the live MCP bridge

Fix the versioned event contract, add the optional publisher to `thingsvu-tools`, and show applied but unsaved changes with an activity list. Views keep their position when an update arrives.

**Done when:** on the test project, an AI PCB edit appears before saving and an AI sub-sheet edit appears on save; a root-sheet edit on a small fixture appears before saving, and killing Tamra midway has no effect on the MCP result.

### 3. Make it a usable standalone viewer

Add sheet navigation, layer controls, basic properties, and refresh on saved changes. Each view shows whether it is saved, updating, stale or failed.

Parts are listed with their properties. Selecting them on the drawing came with step 4.

**Done when:** saving in KiCad updates only the affected view, and a half-written file never appears.

### 4. Add inspection depth and package it

In four parts, each a pull request:

1. Selection, net highlighting and cross-probing. Done.
2. ERC and DRC results. Done.
3. The 3D view. Done.
4. Builds for macOS, Windows and Linux. Done.

The nets of a schematic are named by KiCad's own netlist. Tamra only works out which wires touch which pins, and gives a wire no net where that does not agree with KiCad. Symbols and footprints are matched by the path KiCad records with the footprint, never by reference alone.

**Done when:** the section 22 checklist passes on all three platforms.

## Changes I suggest to the spec

| Spec says | Suggestion | Why |
| --- | --- | --- |
| Phase 0 defines the bridge protocol and full model first | Define each contract in the step that first uses it | A contract written before any rendering works will probably be rewritten |
| Eight Rust crates | Start with three: app, core, KiCad adapter | Split later, when a boundary proves useful |
| PixiJS for PCB 2D | Begin with SVG and overlays, and add PixiJS only if a measured board is slow | The spec already makes SVG the fidelity path |
| Unsaved changes are visible for any schematic | Limit this to the root sheet at first, and label unsaved sub-sheets as not shown | KiCad’s copy command writes only the root sheet, according to the `thingsvu-tools` compatibility notes, section 17.5 |

## Main risks

- **KiCad version.** Unsaved live updates need KiCad 11 or a 10.99 nightly. KiCad 10 works through saved files only.
- **KiCad on your Mac.** `/Applications/KiCad` exists, but `kicad-ai-mcp` missed it on 23 December because a macOS permission prompt outlasted its 30-second check. Tamra tries again after such a timeout and says why an install was skipped.
- **Export time.** Every 2D update waits for `kicad-cli`. On `thingsvu-node`, with an M1 Mac and KiCad 11.0.0-rc1, the seven sheets take about 0.9 s and the 26 board layers about 1.0 s. Larger boards are not measured yet.

## Decisions made

1. **Licence.** Tamra starts as open source under GPL-3.0-or-later, matching `thingsvu-tools`. Selling it later stays possible. A closed or dual-licensed version needs you to hold the copyright, so outside contributions should come with a contributor agreement from the start.
2. **Order.** The live MCP bridge comes straight after step 1, ahead of the full standalone viewer.
3. **Test project.** `bkrajendra/thingsvu-node`. Its root sheet holds only six sub-sheets, so unsaved schematic edits can’t be shown on it yet: they appear after a save, while unsaved PCB edits (142 footprints) can appear live. Changes go on a branch and never to `main`.
