<div align="center">

<img src="https://raw.githubusercontent.com/bkrajendra/Tamra/main/docs/logo.svg" alt="Tamra logo: a leaf with circuit board tracks for veins, on a board with its layers below" width="140">

# Tamra

**ताम्र, copper. A fast, local, AI-first editor for KiCad projects.**

[![CI](https://github.com/bkrajendra/Tamra/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/bkrajendra/Tamra/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bkrajendra/Tamra?color=b8622f)](https://github.com/bkrajendra/Tamra/releases)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-b8622f)](LICENSE)
[![Written in Rust](https://img.shields.io/badge/written_in-Rust-b8622f?logo=rust)](https://www.rust-lang.org)
[![KiCad 11 recommended](https://img.shields.io/badge/KiCad-11_recommended-314cb0?logo=kicad)](https://www.kicad.org)

<img src="https://raw.githubusercontent.com/bkrajendra/Tamra/main/docs/product.webp" alt="One board in Tamra, shown as its schematic, its PCB layers and a realistic 3D view" width="100%">

</div>

Tamra opens KiCad projects in your browser. You see the schematic, the PCB and the board in 3D, and an AI assistant edits the design from the chat beside them. It works with your own Claude Code or Codex account. The KiCad windows do not have to be open.

## What you can do

- **Design by chat.** Describe a board or ask for a change. The assistant plans it, shows you the plan and waits for your approval before it touches the design. You can allow it more, or only let it look.
- **Go from an idea to manufacturing files.** Six stages lead from a brief through parts, schematic, board and review to the files in `fab`. You approve the brief and the parts. The other stages turn green only when a check has passed.
- **Follow every change live.** Changes show in the schematic and on the PCB before they are saved. What you save in KiCad shows too, and only the sheets and layers that changed are drawn again.
- **Undo, and get a second opinion.** See what each turn changed, before and after, and take it back. Another assistant can review the design in a private copy.
- **Inspect and check.** Pick a part or net and find it in the schematic, on the PCB and in the lists. Run KiCad's own ERC and DRC, and turn the board in 3D with a plain or realistic look.

You can also use Tamra without an assistant, just to view and check projects. That never changes your files.

This is an early version, and an AI assistant makes mistakes. Have an engineer review a design before you order it.

## Small, fast and local

Tamra is one program written in Rust, with the web interface inside it. The downloads are 6 to 14 MB, and there is no runtime or database to install. It starts in well under a second; the first drawings take as long as KiCad needs.

It listens on your own machine only, behind a key that is new on every start. Your projects stay on your computer unless you use an assistant: then your messages and what it reads from the project go to the company that makes it. Tamra never sees your password or sign-in token.

## Install

1. Get Tamra from the [newest release](https://github.com/bkrajendra/Tamra/releases/latest).

   | System | Install | Or run without installing |
   | --- | --- | --- |
   | Windows | `…windows-x64-setup.exe` | Unpack `…windows-x64.zip` and start `tamra.exe` |
   | macOS | Open `…macos-universal.dmg` and drag Tamra to Applications | Unpack `…macos-universal.tar.gz` and open `Tamra.app` |
   | Linux | `curl -fsSL https://github.com/bkrajendra/Tamra/releases/latest/download/install.sh \| sh` | Unpack `…linux-x64.tar.gz` or `…linux-arm64.tar.gz` and start `tamra` |

2. Start it. Tamra opens in your browser and shows what is there and what is missing:

   - [KiCad](https://www.kicad.org/download/) for your own projects. KiCad 11 is recommended. Without KiCad you can look at a sample board.
   - To design by chat, also `kicad-ai-mcp`, which Tamra can install for you, and [Claude Code](https://code.claude.com/docs/en/setup) or [Codex](https://learn.chatgpt.com/docs/codex/cli).

3. Press "Sign in…" beside your assistant, open or create a project, and press "Chat". The guide has [each step](docs/guide.md#connect-an-ai-assistant).

Installed and unpacked copies both update themselves when you agree to it. On Windows, Tamra is not signed yet: choose "More info" and "Run anyway" at the first start.

## Documentation

- [User guide](docs/guide.md): connecting an assistant, designing in the chat, viewing, and the command line
- [Adding a provider](docs/providers.md): how to write support for another AI assistant
- [AI workspace](docs/ai-workspace-spec.md) and [viewer](docs/spec.md): the specifications
- [Bridge](docs/bridge.md): how a design tool shows its changes in Tamra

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
