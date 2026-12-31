# Developing Tamra

The README tells how to build it. The web interface is built first, then placed inside the program.

| Folder | What it holds |
| --- | --- |
| `crates/tamra` | The program: command line, local server, drawings, bridge for design tools |
| `crates/tamra-core` | Snapshots and the data the browser sees, free of KiCad details |
| `crates/tamra-kicad` | Finding `kicad-cli`, reading KiCad projects, exporting SVG |
| `frontend` | The web interface |
| `packaging` | Icons, the installers for Windows and Linux, and what makes the program an app on macOS |

## Test

```sh
cargo test --workspace
cargo build -p tamra && node tests/update.mjs target/debug/tamra
node tests/agent.mjs target/debug/tamra
```

The second one lets Tamra update itself from a release made on the spot, and go back from a broken one. The third one has conversations with a fake agent, which only a debug build has. With `TAMRA_TEST_AGENT=1` set, such a build offers it in the API too, and does what the words in a prompt say: see `crates/tamra/src/agent/providers/fake.rs`.

`node tests/live/claude.mjs target/debug/tamra` has conversations with the Claude Code on your machine, on Linux or macOS. The script plays the model, so it needs no account and costs nothing. Run it after changing `providers/claude`, and with a new version of Claude Code. `tests/live/codex.mjs` does the same for Codex. [providers.md](providers.md) tells how to add another assistant.

CI runs on Linux and Windows. It runs on macOS only when the version in `Cargo.toml` changes, or when it is started by hand, because GitHub often has no Mac free. So run `cargo test --workspace` and `node tests/agent.mjs target/debug/tamra` on a Mac now and then, and always before a release.

`tests/live/bridge.py` checks live changes, and `tests/live/saves.py` saved files, with a real KiCad 11 and `kicad-ai-mcp` on a copy of a project. `tests/live/picking.py` needs only KiCad and checks nets, links and places against its output, `tests/live/checks.py` compares ERC and DRC with KiCad's own run, and `tests/live/scene.py` the board in 3D. `node tests/live/compare.mjs` changes a KiCad demo and checks what Tamra lists as changed. `node tests/live/fab.mjs` plants one fault for each limit of a fab and checks that DRC finds it. CI has no KiCad, so run them by hand after changing the bridge, how files are followed, or how projects are read.

`scripts/sample.mjs` records the sample board again, for when the data that the page reads changes.

## Release

Raise `version` in `Cargo.toml`, run `cargo build` so that `Cargo.lock` follows, and merge that to `main`. [package.yml](../.github/workflows/package.yml) then builds and tries out the files for all systems. If every one works, it signs them, tags the commit `v<version>` and publishes the release, which every Tamra then offers as an update. A version like `0.2.0-rc.1` becomes a pre-release, which is not offered. A version that has a tag is never released again. If a job fails, run the failed jobs again on GitHub.

To rehearse it, run the workflow by hand on `main`. That signs and notarises everything and leaves the files with the run, but publishes nothing unless you tick "publish".

The secrets are in the environment `release`, which only `main` may use:

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | A Developer ID Application certificate with its key, as base64 of a `.p12` file |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | The account for notarising, with an app-specific password |
| `UPDATE_KEY`, `UPDATE_KEY_PASSWORD` | The minisign key that signs the list of a release |

On a Mac, `scripts/apple-secrets.sh` keeps Apple's in the keychain for all projects. `check` tells whether they still work, and `push bkrajendra/Tamra release` sets them.

`KEYS` in `crates/tamra/src/fetch.rs` has the public half of the minisign key, and of a spare. Tamra takes updates that either of them signed. If the first key is lost, sign with the spare, and release a version that knows a new one.
