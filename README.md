# Tamra

Tamra (ताम्र, copper) shows a KiCad project in your browser. It runs on your own machine, never writes to the project, and does not need the KiCad windows to be open.

This is an early version. It shows the schematic sheets and the PCB layers of a project, lists the parts and properties of each, highlights parts and nets in both, and follows what you save in KiCad and what an AI assistant changes through `kicad-ai-mcp`. What comes next is in [docs/plan.md](docs/plan.md), and the full design is in [docs/spec.md](docs/spec.md).

## Install

Download the archive for your system from the [releases](https://github.com/bkrajendra/Tamra/releases): macOS (Apple silicon and Intel), Windows x64, or Linux x64 or arm64. Each holds one program, `tamra`, that needs nothing else but KiCad: unpack it and put it on your `PATH`.

The programs are not signed by a known publisher. macOS refuses to open one that a browser downloaded until you run `xattr -d com.apple.quarantine tamra`, and Windows asks before the first start. Compare the archive with its `.sha256` file first.

## Use

You need KiCad 10 or newer, because its `kicad-cli` makes the drawings.

```sh
tamra open                        # starts without a project, to choose one in the browser
tamra open path/to/project        # a folder, .kicad_pro, .kicad_sch, or .kicad_pcb
tamra serve path/to/project       # prints the address and starts no browser
```

`--port <n>` chooses the port and `--kicad-cli <path>` the KiCad to use; otherwise Tamra takes the newest one it finds. `TAMRA_LOG=debug` logs more. Ctrl+C stops Tamra and removes its temporary files.

The address holds a key that is new on every start, so other pages in your browser cannot read the project. Open the full address as printed.

Tamra redraws what you save, usually within two seconds, and only the sheets and layers that changed. Your view stays where it is. While a file is half-written or KiCad cannot draw it, the last good drawing stays, marked "Out of date" with the reason. Changes you have not saved in the KiCad window do not show.

"Open project" in the File menu, or Ctrl+O (⌘O), opens another project in the same window. It lists the folders of your computer and the KiCad projects in them, and takes a typed path. The projects opened last are in the File menu, behind the project's name, and on the start page. Every page of the same Tamra shows the same project; start a second Tamra to see two at once.

The left panel has the sheets, the layers, or what is shown in 3D. The right one has "Details" with the title block, the board's figures and stackup and the parts, "Checks", and "Activity" with what an AI assistant did. Both can be hidden in the View menu, where the light or dark theme is chosen too. In the sheet list, the up and down arrows go from sheet to sheet. "Keyboard shortcuts" in the Help menu lists the keys.

Click a part, pin, wire, pad or track to pick it. The panel then shows what it is, lists its pins and nets, and has buttons that bring its counterpart into view on the PCB or on the right sheet. Parts and nets can also be found by name in the panel. A net is highlighted on the layers you have on. Escape clears the choice.

"Checks" shows what KiCad's own rule checks find: ERC for the schematic, DRC for the board, which also compares it with the schematic. They run when you press "Run", on what is shown, with unsaved changes included. Pick a finding to go to the place. Results are marked "Out of date" once the design changes; a change in a library is not noticed. Zones are checked as they were last filled.

"3D" shows the board as KiCad exports it, to turn with the mouse. It is made when you open the view, which takes some seconds, and again after changes while the view is open. Models that KiCad did not find are listed under "Details". Parts, silkscreen, solder mask, copper and the board itself can be hidden. A change in the file of a 3D model is not noticed: use "Make again" after one.

### Watch an AI assistant work

Tamra can show each change that [`kicad-ai-mcp`](https://github.com/bkrajendra/thingsvu-tools) applies, before it is saved. This is off by default. Turn it on with `"viewer": true` in the server's `config.json`, or with `--viewer` in its arguments, and restart the assistant. Then start Tamra on the same project. The dot beside "AI" turns green within five seconds of the assistant opening it.

- Unsaved changes need KiCad 11 or 10.99. With KiCad 10, changes show as they are written to the files.
- KiCad gives out only the first sheet of an unsaved schematic. Changes on other sheets show once they are saved.
- The label over the drawing's upper right corner says whether you see saved files, unsaved changes, or something out of date.

[docs/bridge.md](docs/bridge.md) describes the protocol, for other tools.

## Build

You need stable Rust and Node.js 22 or newer, and [pnpm](https://pnpm.io/installation). The web interface is built first, then placed inside the program.

```sh
cd frontend && pnpm install --frozen-lockfile && pnpm build && cd ..
cargo build --release
cargo test --workspace
```

`tests/live/bridge.py` checks live changes, and `tests/live/saves.py` saved files, with a real KiCad 11 and `kicad-ai-mcp` on a copy of a project. `tests/live/picking.py` needs only KiCad and checks nets, links and places against its output, `tests/live/checks.py` compares ERC and DRC with KiCad's own run, and `tests/live/scene.py` the board in 3D. CI has no KiCad, so run them by hand after changing the bridge, how files are followed, or how projects are read.

| Folder | What it holds |
| --- | --- |
| `crates/tamra` | The program: command line, local server, drawings, bridge for design tools |
| `crates/tamra-core` | Snapshots and the data the browser sees, free of KiCad details |
| `crates/tamra-kicad` | Finding `kicad-cli`, reading KiCad projects, exporting SVG |
| `frontend` | The web interface |

## Licence

GPL-3.0-or-later. Tamra links crates from [thingsvu-tools](https://github.com/bkrajendra/thingsvu-tools), which has the same licence.
