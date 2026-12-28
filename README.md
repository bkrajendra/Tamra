<div align="center">

<img src="https://raw.githubusercontent.com/bkrajendra/Tamra/main/docs/logo.svg" alt="Tamra logo: a leaf with circuit board tracks for veins, on a board with its layers below" width="140">

# Tamra

**ताम्र, copper. A fast, local viewer and AI editor for KiCad projects.**

[![CI](https://github.com/bkrajendra/Tamra/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/bkrajendra/Tamra/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bkrajendra/Tamra?color=b8622f)](https://github.com/bkrajendra/Tamra/releases)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-b8622f)](LICENSE)
[![Written in Rust](https://img.shields.io/badge/written_in-Rust-b8622f?logo=rust)](https://www.rust-lang.org)
[![KiCad 11 recommended](https://img.shields.io/badge/KiCad-11_recommended-314cb0?logo=kicad)](https://www.kicad.org)

<img src="https://raw.githubusercontent.com/bkrajendra/Tamra/main/docs/product.webp" alt="One board in Tamra, shown as its schematic, its PCB layers and a realistic 3D view" width="100%">

</div>

Tamra shows a KiCad project in your browser. It runs on your own machine and does not need the KiCad windows to be open. Viewing never changes a project; an AI assistant changes it only when you ask, and asks before each change unless you allow more.

- **Small.** One program written in Rust, with the web interface inside it. Each download is under 10 MB, and there is no runtime or database to install.
- **Fast.** Tamra itself starts in well under a second; the first drawings take as long as KiCad needs. After a save, only the sheets and layers that changed are drawn again.
- **Local.** It listens on your own machine only, behind a key that is new on every start.

This is an early version. It shows the schematic sheets and the PCB layers of a project, lists the parts and properties of each, highlights parts and nets in both, and follows what you save in KiCad and what an AI assistant changes through `kicad-ai-mcp`. The design is in [docs/spec.md](docs/spec.md). In its chat you design with your own Claude Code or Codex, from a first prompt to manufacturing files, as described in [docs/ai-workspace-spec.md](docs/ai-workspace-spec.md). An engineer has to review a design before it is ordered.

## Install

1. Get Tamra from the [newest release](https://github.com/bkrajendra/Tamra/releases/latest).

   | System | Install | Or run without installing |
   | --- | --- | --- |
   | Windows | `…windows-x64-setup.exe` | Unpack `…windows-x64.zip` and start `tamra.exe` |
   | macOS | Open `…macos-universal.dmg` and drag Tamra to Applications | Unpack `…macos-universal.tar.gz` and open `Tamra.app` |
   | Linux | `curl -fsSL https://github.com/bkrajendra/Tamra/releases/latest/download/install.sh \| sh` | Unpack `…linux-x64.tar.gz` or `…linux-arm64.tar.gz` and start `tamra` |

2. Start it. Tamra opens in your browser and shows what else is needed. To view, that is only [KiCad](https://www.kicad.org/download/), and KiCad 11 is recommended. The chat also needs Claude Code or Codex. Without it you can look at a sample board.

Both kinds update themselves when you agree to it. On Windows, Tamra is not signed yet: choose "More info" and "Run anyway" at the first start.

[docs/guide.md](docs/guide.md) tells what Tamra can do, from the command line too.

## Build it yourself

You need stable Rust, Node.js 22 or newer, and [pnpm](https://pnpm.io/installation).

```sh
cd frontend && pnpm install --frozen-lockfile && pnpm build && cd ..
cargo build --release
target/release/tamra
```

[docs/developing.md](docs/developing.md) has the tests, the folders and how a release is made.

## Licence

GPL-3.0-or-later. Tamra links crates from [thingsvu-tools](https://github.com/bkrajendra/thingsvu-tools), which has the same licence.
