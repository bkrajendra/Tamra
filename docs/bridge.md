# Viewer bridge, version 1

How a design tool shows its changes in a running Tamra. `kicad-ai-mcp` is the first such tool. Here it is called the publisher.

Two rules hold throughout:

- **The bridge only informs.** Tamra never asks a publisher to change anything, and a publisher never waits for Tamra before it answers its own user.
- **Every event carries a whole document, not a difference.** A lost or merged event therefore cannot leave Tamra with a wrong drawing, only an older one until the next event.

## Finding Tamra

Each running Tamra keeps one file, `<instanceId>.json`, in its registration folder:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Tamra\viewers` |
| macOS, Linux | `~/.local/state/tamra/viewers` |

`TAMRA_VIEWERS_DIR` overrides the folder on every system. On macOS and Linux only the user can read the folder and its files. On Windows they get the protection of the user's profile.

```json
{
  "protocol": "tamra.viewer.bridge/v1",
  "instanceId": "5f0c…",
  "port": 53124,
  "credential": "9ab1…",
  "project": { "dir": "/home/me/mixer", "name": "mixer" }
}
```

`project.dir` is the canonical path of the project's folder, and `project.name` is the file name its `.kicad_pro`, `.kicad_sch` and `.kicad_pcb` share. A publisher only contacts a Tamra that shows the project it has open.

One Tamra shows one project at a time, and its user can open another. Tamra then removes the file and writes a new one, with another `instanceId` and credential for the new project. The old credential is refused with 401 from that moment, so a publisher that gets 401 looks in the folder again.

Tamra removes its file when it stops. A file left by a crash is removed by the next Tamra to start, once nothing answers on its port.

## Requests

All requests are `POST` with a JSON body to `http://127.0.0.1:<port>`. The address is always loopback; the file only names the port. Each request needs `Authorization: Bearer <credential>`. This credential is separate from the key in the browser's address. A request with an `Origin` header is refused, because no web page may use the bridge. Bodies may be up to 64 MiB.

| Status | Meaning |
| --- | --- |
| 200 | Accepted |
| 401 | Wrong or missing credential |
| 403 | The request came from a web page |
| 404 | The publisher is not attached; attach, then send the current state |
| 409 | Another protocol version; the body names Tamra's. Stop, and do not guess |

### `/bridge/v1/attach`

```json
{
  "protocol": "tamra.viewer.bridge/v1",
  "publisherId": "c1d2…",
  "client": { "name": "kicad-ai-mcp", "version": "0.24.0" }
}
```

The answer is `{ "instanceId": "5f0c…", "acknowledged": 0 }`. A publisher must compare `instanceId` with the file before it sends any design: another program may have taken the port of a Tamra that crashed.

Attaching again is harmless and serves as the heartbeat. Send it every 5 seconds. After 30 seconds without a request, Tamra marks the publisher as lost, keeps the last drawing, and says that it may be out of date.

After attaching for the first time, a publisher sends the state of every document with unsaved changes.

### `/bridge/v1/events`

[`tests/fixtures/bridge/event.json`](../tests/fixtures/bridge/event.json) is a complete example that the tests of both programs read.

| Field | Meaning |
| --- | --- |
| `sequence` | Starts at 1 for each publisher and Tamra, and grows. A number at or below the last one accepted is acknowledged and otherwise ignored |
| `document` | `schematic` (the project's root sheet) or `board` |
| `state` | How the open document compares with its file, see below |
| `operations` | What was done since the last event, oldest first; may be empty |
| `missed` | How many operations were left out because too many came at once |

| `state.is` | Meaning | What Tamra shows |
| --- | --- | --- |
| `unsaved` | `content` is the document as it is in the tool now | `content`, marked as unsaved |
| `saved` | The file holds everything | The file |
| `reverted` | Closed or read again, so unsaved changes are gone | The file |
| `unavailable` | There are unsaved changes, but `message` says why they cannot be had | The last drawing, marked as out of date |

An operation has `tool`, `summary`, `status` (`verified`, `applied` or `failed`), `objects` and `at` (UTC). A plan that was only proposed is not an operation. `failed` is for one that began to change the design.

The answer is `{ "acknowledged": 7 }`.

### `/bridge/v1/detach`

`{ "publisherId": "c1d2…" }`. Tamra goes back to the files for anything this publisher had unsaved.

## Limits

- KiCad's copy command writes only the root sheet, so unsaved changes on other sheets cannot be sent. They show once saved. Some `kicad-ai-mcp` edits of those sheets are saved as they are applied, and so show at once.
- Unsaved changes need KiCad 11 or 10.99. With KiCad 10 the publisher changes the files directly, so every change arrives as `saved`.

## What differs from the specification

[Section 8 of the specification](spec.md) sketched more than this version needs. Attaching also serves as the health check. A snapshot travels inside its event, so the two cannot disagree. There are no deltas, and so no base revisions. The browser gets its updates as server-sent events, because nothing flows the other way.
