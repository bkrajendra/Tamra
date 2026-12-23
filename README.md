# Tamra

Tamra (ताम्र, copper) shows a KiCad project in your browser. It runs on your own machine, never writes to the project, and does not need the KiCad windows to be open.

This is an early version: it shows the schematic sheets and the PCB layers of a project once, when it starts. What comes next is in [docs/plan.md](docs/plan.md), and the full design is in [docs/spec.md](docs/spec.md).

## Use

You need KiCad 10 or newer, because its `kicad-cli` makes the drawings.

```sh
tamra open path/to/project        # a folder, .kicad_pro, .kicad_sch, or .kicad_pcb
tamra serve path/to/project       # prints the address and starts no browser
```

`--port <n>` chooses the port and `--kicad-cli <path>` the KiCad to use; otherwise Tamra takes the newest one it finds. `TAMRA_LOG=debug` logs more. Ctrl+C stops Tamra and removes its temporary files.

The address holds a key that is new on every start, so other pages in your browser cannot read the project. Open the full address as printed.

## Build

You need stable Rust and Node.js 22 or newer, and [pnpm](https://pnpm.io/installation). The web interface is built first, then placed inside the program.

```sh
cd frontend && pnpm install --frozen-lockfile && pnpm build && cd ..
cargo build --release
cargo test --workspace
```

| Folder | What it holds |
| --- | --- |
| `crates/tamra` | The program: command line, local server, export state |
| `crates/tamra-core` | Snapshots and the data the browser sees, free of KiCad details |
| `crates/tamra-kicad` | Finding `kicad-cli`, reading KiCad projects, exporting SVG |
| `frontend` | The web interface |

## Licence

GPL-3.0-or-later. Tamra links crates from [thingsvu-tools](https://github.com/bkrajendra/thingsvu-tools), which has the same licence.
