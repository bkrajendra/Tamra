# Tamra: viewing and live updates

> This was written for the first release, when Tamra only showed designs. Since 0.2.0 an AI assistant can also edit them from Tamra's chat. [ai-workspace-spec.md](ai-workspace-spec.md) describes that part, and is the rule wherever the two differ about changing a project. "The viewer" below means the part of Tamra that opens, draws and checks a design.

**Product and system implementation specification**  
**Status:** Built, first released in 0.1.0  
**Specification version:** 1.0  
**Target:** Standalone Tamra binary with optional integration to `thingsvu-tools` / `kicad-ai-mcp`  
**Initial source format:** KiCad  
**Primary use case:** Visually inspect schematic and PCB changes as an AI agent applies them through the MCP server, without opening the KiCad desktop application.

---

## 1. Product definition

Tamra (ताम्र) means copper. The name reflects the conductive material at the heart of printed circuit boards. Tamra is a standalone, local-first application for opening, inspecting and live-viewing electronic design projects. Its first supported source format is KiCad.

The application is delivered as an independent executable. It starts a local application host, serves a browser-based interface on loopback, and opens the user's default browser. The executable owns project loading, snapshot management, rendering orchestration, filesystem watching, integration with the MCP event bridge, and the local API.

The viewer is a consumer of design state, not an EDA engine and not a second KiCad session manager. `kicad-ai-mcp` remains the system that plans and applies engineering changes. KiCad and its command-line tools remain the authority for interpreting and validating KiCad designs. The viewer presents a faithful, inspectable representation of the current design state.

### 1.1 Core product principles

1. **Independent operation.** The viewer must open and inspect KiCad projects without an AI agent, MCP client, or KiCad GUI running.
2. **Optional MCP integration.** When `kicad-ai-mcp` is available, the viewer receives live design updates, including applied changes that have not yet been saved to disk.
3. **MCP independence.** The MCP server must remain fully usable when the viewer is not installed, configured, running, or reachable.
4. **Viewing changes nothing.** The viewer does not modify KiCad files or change an active KiCad session. Changes come from the AI workspace, where an agent's tools edit the design under the access level that the user chose ([ai-workspace-spec.md](ai-workspace-spec.md)).
5. **KiCad fidelity.** Use KiCad's own export and validation capabilities where they provide more faithful output than an independently implemented renderer.
6. **Incremental user experience.** Update the affected view as soon as a committed change is available. Avoid reloading the application, losing camera state, or flashing the entire workspace.
7. **Explicit state provenance.** Clearly distinguish an applied but unsaved design, a saved design, a stale view, and a render that has not completed.
8. **Local-first security.** Project files and generated artifacts remain on the local machine. No cloud service or telemetry is required.
9. **Format separation.** KiCad is the first format adapter. Viewer UI and rendering contracts must not depend directly on KiCad-specific data structures.
10. **No false validation.** A rendering success is not an ERC/DRC pass. Validation status is shown only when the corresponding KiCad check actually ran.

### 1.2 Initial product capabilities

- Open a KiCad project folder, `.kicad_pro`, root `.kicad_sch`, or `.kicad_pcb` file.
- Discover and display project schematic hierarchy and PCB documents.
- Render schematic pages in 2D.
- Render PCB in 2D with selectable layers.
- Render PCB in interactive 3D when the installed KiCad CLI supports an appropriate export.
- Refresh after file changes made by other applications.
- Receive updates from `kicad-ai-mcp` immediately after successful operations.
- Display AI operation activity and correlate operations with visible design changes.
- Inspect component, footprint, pad, net, track, via, zone, sheet, and layer information where model data is available.
- Cross-probe related schematic and PCB objects where a stable association can be established.
- Display ERC/DRC findings only when they are supplied by a completed check.
- Preserve zoom, pan, selected item, visible layers, and active panel across routine updates.
- Run without writing to the user's source project.

### 1.3 Non-goals for the initial release

- Editing schematics or PCBs by hand in the viewer. Editing through an AI assistant came with 0.2.0.
- Replacing KiCad's schematic editor, PCB editor, rule engine, or file format.
- Implementing a complete new electrical design engine.
- Implementing ERC or DRC independently.
- Replacing KiCad's 3D model resolver or manufacturing exporters.
- Supporting Altium, EasyEDA, Eagle, LibrePCB, Gerber, or CircuitJSON as initial source formats.
- Cloud project storage, multi-user collaboration, remote access, accounts, or hosted workspaces.
- Treating AI-generated previews or plans as committed design state.

---

## 2. System context and responsibilities

### 2.1 System boundaries

The product has three principal runtime components:

- **AI agent and MCP client:** decides what operation to request and invokes MCP tools.
- **`kicad-ai-mcp`:** owns KiCad sessions, applies operations, verifies changes, and optionally publishes viewer events and immutable snapshots.
- **EDA Viewer binary:** opens projects independently, watches files, receives optional MCP updates, generates/view assets, and presents the design through a local web UI.

KiCad CLI is an external executable used for export and validation. It is not embedded into the viewer and is discovered at runtime.

### 2.2 Responsibility matrix

| Responsibility | Owner | Notes |
|---|---|---|
| Plan a schematic or PCB operation | MCP/domain engine | Existing responsibility |
| Apply a design operation | MCP session provider / KiCad | Existing responsibility |
| Verify an applied operation | MCP and KiCad | Existing verification flow |
| Publish a successful operation event | Optional MCP viewer publisher | New, non-blocking integration |
| Create a coherent snapshot of unsaved session state | MCP session provider | New integration capability, reusing existing snapshot support where possible |
| Open a project without MCP | Viewer | Required |
| Detect external saved-file changes | Viewer filesystem watcher | Required |
| Parse a source snapshot for viewer inspection | Viewer KiCad adapter | Reuse existing `kicad-sexpr` and domain crates where practical |
| Generate SVG/GLB display assets | Viewer export orchestrator + KiCad CLI | Use isolated snapshots |
| Maintain browser state, selection, camera and layers | Frontend | Required |
| Display AI activity and design revision | Viewer | Driven by MCP events |
| Validate ERC/DRC | KiCad CLI, requested by MCP or viewer | Viewer must not invent results |

### 2.3 Architecture overview

```mermaid
flowchart TB
    Agent[AI Agent / MCP Client]
    MCP[thingsvu-tools: kicad-ai-mcp\nExisting MCP server]
    MCPPub[Optional Viewer Publisher\nEvents + immutable snapshots]
    KiCad[KiCad IPC session / file provider]
    Files[(KiCad project files)]
    CLI[KiCad CLI]

    subgraph Viewer[Tamra viewer binary]
      Ingest[Local Bridge Ingress]
      Watcher[Filesystem Watcher]
      Snapshot[Snapshot Manager]
      Adapter[KiCad Project Adapter]
      Export[Export Orchestrator]
      Cache[(Local Artifact Cache)]
      API[Axum REST + WebSocket]
      Web[Embedded React Web Application]
    end

    Agent <-->|MCP stdio| MCP
    MCP --> KiCad
    KiCad <--> Files
    MCP --> MCPPub
    MCPPub -->|Authenticated loopback HTTP| Ingest
    Files --> Watcher
    Watcher --> Snapshot
    Ingest --> Snapshot
    Snapshot --> Adapter
    Snapshot --> Export
    Adapter --> Cache
    Export --> CLI
    CLI --> Cache
    Cache --> API
    API <--> Web
    Files -. read-only .-> Adapter
```

### 2.4 Source-of-truth rules

The source of truth depends on the active mode:

| Mode | Authoritative source | Viewer behavior |
|---|---|---|
| Standalone file mode | Files on disk | Parse stable snapshots and render them |
| Standalone watch mode | Files on disk | Watch and refresh after external writes settle |
| MCP-attached mode, saved file provider | MCP-confirmed revision and files on disk | Consume MCP snapshot/event, then reconcile with disk |
| MCP-attached mode, headless/live API provider | MCP-owned in-memory KiCad session | Consume immutable snapshot exported from that session; do not assume disk is current |
| KiCad GUI changes saved to disk | Files on disk | Detect by watcher and refresh |
| KiCad GUI changes not saved to disk and not mediated by MCP | Not observable through file watching alone | Show last known saved revision; do not claim to show unsaved GUI state |

The viewer must never assume that a file watcher observes in-memory KiCad changes. It must never assume that a successful MCP operation has been saved to disk unless the session reports that state.

---

## 3. Architecture considerations and design rationale

The following principles guide the implementation. They capture proven approaches for browser-based engineering visualization and local CAD applications without making the product dependent on any particular external viewer or toolkit.

### 3.1 Browser-native engineering visualization

Interactive engineering drawings can be rendered effectively in the browser when rendering is treated as a dedicated subsystem rather than ordinary page content.

**Design implications:**

- Use SVG where vector fidelity, text layout, accessibility and precise object overlays matter, particularly for schematic pages and exported PCB layers.
- Use Canvas/WebGL for dense interactive board scenes where large numbers of primitives, spatial indexing, batching and efficient picking are required.
- Keep the rendering implementation separate from the semantic design model. A renderer must not become the canonical source of electrical or mechanical meaning.
- Keep the viewer's model and renderer contracts owned by Tamra. External rendering libraries may be evaluated as implementation dependencies, but the product must not depend on another application's private APIs or unstable embedding interfaces.
- Preserve a clear mapping from rendered primitives to source objects so selection, property inspection, cross-probing and diagnostics work consistently.

### 3.2 Adapter architecture and normalized design model

A sustainable EDA viewer separates source-format parsing from the application model, rendering scene, interaction indexes and UI state.

**Design implications:**

- Keep KiCad-specific parsing and source details inside a dedicated adapter.
- Convert source data into a versioned normalized model for documents, components, pins, pads, nets, tracks, vias, zones, layers and diagnostics.
- Keep source-native extensions available where normalization would otherwise lose fidelity or format-specific detail.
- Separate schematic rendering, PCB 2D rendering and PCB 3D scene construction. They have different geometry, performance and interaction requirements.
- Run expensive parsing, geometry preparation and asset processing off the browser main thread.
- Design the adapter boundary so additional EDA formats can be introduced later without redesigning the workspace or live-update protocol.

### 3.3 Local, snapshot-driven rendering

A local viewer should not parse or export directly from files that another process may be changing. Snapshot isolation is necessary for consistency, reliable refresh and safe export orchestration.

**Design implications:**

- Create immutable snapshots before parsing or invoking external exporters.
- Use temporary workspaces for command-line exports and publish artifacts only after successful completion and validation.
- Re-render only the affected sheet, document or PCB artifact when possible.
- Keep the last valid render visible while a new revision is being prepared, with an unmistakable stale/updating indicator.
- Let the viewer be independently useful for project inspection, with live MCP synchronization as an optional capability.
- Use a single local executable to manage project state, snapshots, watchers, exports, API services and the embedded web interface.

### 3.4 KiCad IPC API

KiCad's official developer documentation describes IPC as request/reply communication and does not provide asynchronous change notifications to external clients. KiCad 11 adds headless API-server support and expanded API capabilities compared with earlier versions.

**Design implications:**

- Do not build live viewer synchronization around KiCad IPC notifications.
- The MCP server must publish events after its own successful operations.
- The filesystem watcher remains necessary for changes not made through MCP.
- Probe actual installed capabilities. Do not infer support solely from a version string.

### 3.5 KiCad CLI exports

KiCad CLI supports schematic SVG export, PCB SVG export with layer selection, design-rule checks and multiple board export formats. GLB/3D export availability and supported options vary by installed build and must be detected at runtime.

**Design implications:**

- Use KiCad CLI as the initial high-fidelity renderer for schematic SVG and PCB layer SVG.
- Use KiCad CLI GLB export for 3D when the installed build supports it.
- Keep 3D export asynchronous and independently refreshed from 2D.
- Treat CLI subcommands and options as runtime capabilities, not compile-time assumptions.
- Keep a future native 2D renderer possible, but require visual comparison against KiCad output before it becomes the default fidelity path.

## 4. Technology stack

### 4.1 Runtime and backend

| Concern | Technology | Requirement |
|---|---|---|
| Executable | Rust binary | Main product executable |
| Async runtime | Tokio | File, process, bridge and API tasks |
| Local HTTP API | Axum | REST API and WebSocket endpoint |
| HTTP middleware | Tower / tower-http | Static files, compression, tracing and request controls |
| Serialization | Serde + serde_json | Versioned bridge and API contracts |
| Filesystem watcher | `notify` | Recursive project change detection |
| CLI process management | `std::process::Command` or existing `kicad-cli-runner` patterns | Fixed executable and argument arrays; never a shell command string |
| Logging | `tracing` | Structured logs; no design content in default logs |
| Cache | Filesystem content-addressed cache | Generated models and exports; no database required initially |

The viewer is a Rust host that serves a locally compiled web application. It must not require Node.js at runtime.

### 4.2 Frontend

| Concern | Technology | Requirement |
|---|---|---|
| Application UI | React + TypeScript | Main workspace |
| Build system | Vite | Static frontend build embedded in the binary |
| UI components | shadcn/ui + Tailwind CSS | Application shell and inspection panels |
| Server state | TanStack Query | Project, documents, properties, diagnostics and API requests |
| UI/view state | Zustand | Active document, selection, camera, layers and panels |
| Schematic 2D | SVG | Crisp geometry, text and per-item overlays |
| PCB 2D | PixiJS / WebGL | GPU rendering and large-scene interaction; SVG exports remain the initial fidelity path |
| PCB 3D | Three.js + GLTFLoader | GLB scene rendering |
| Large parsing/geometry tasks | Web Workers | Keep the UI responsive |
| Live state | WebSocket | Server-to-browser event stream |

Use direct Three.js APIs initially. React Three Fiber may be adopted if it simplifies component management without compromising scene lifecycle and performance. Do not use Three.js for schematic rendering.

### 4.3 Why a local web application instead of an embedded desktop WebView

The required deliverable is a standalone binary with a web interface. The binary should host the web application over loopback and open the system browser. This avoids adding a second application shell and allows the same frontend to be used during development and in the shipped product.

A future desktop shell may be added without changing the viewer API. It is not required for the initial implementation.

### 4.4 Runtime packaging

- Build the frontend as static assets.
- Embed the static assets in the Rust executable using an embedded-assets crate or equivalent build-time mechanism.
- The installed runtime must not require npm, a development server, or a network connection.
- `tamra open <path>` starts the backend and opens the browser.
- `tamra serve <path> --no-browser` starts without opening a browser.
- Default listener is `127.0.0.1` on an available port. The selected URL is printed to stderr or a native console, not to MCP stdout.
- Provide `--port` for a preferred port and `--listen` only as an explicit advanced option. Non-loopback binding is disabled by default and must display a security warning.

---

## 5. High-level component design

### 5.1 Viewer process

The viewer process owns these components:

1. CLI and configuration loader.
2. Project/session registry.
3. KiCad version and CLI capability detector.
4. Filesystem watcher.
5. Snapshot manager.
6. KiCad source adapter.
7. Semantic model builder and revision manager.
8. Export orchestrator.
9. Artifact cache.
10. MCP bridge ingress.
11. REST/WebSocket application API.
12. Embedded frontend asset server.

Each component must have a clear interface and independent unit tests. The backend must not keep mutable project state inside HTTP route handlers.

### 5.2 Project manager

A project session represents one opened source project or board/schematic file. It owns:

- Stable viewer session ID (UUID).
- Canonical source path.
- Project root path, when available.
- Source format and format version.
- KiCad CLI executable and capability profile.
- Document inventory.
- Current authoritative revision and snapshot hash.
- Current visible/active frontend documents, which remain UI state.
- Watcher registrations.
- Last known save state and source provenance.
- MCP attachment state, if attached.
- Cache namespace and cleanup policy.

One viewer process may open multiple project sessions. The viewer must not assume one process equals one project.

### 5.3 KiCad project adapter

The KiCad adapter is responsible for:

- Discovering `.kicad_pro`, root `.kicad_sch`, hierarchical sheets and `.kicad_pcb` files.
- Parsing supported KiCad file versions.
- Reading project-local libraries and referenced 3D models needed for inspection/export.
- Producing a normalized viewer model.
- Producing a document inventory and capability report.
- Reporting unsupported or partially parsed elements.

Reuse existing `thingsvu-tools` parsing and domain logic where practical. The current repository already contains:

- `kicad-sexpr` parsing for schematic and PCB files, including `pcb.rs` and `pcb_detail.rs`.
- `kicad-domain` board and schematic/domain models.
- `kicad-session` providers and snapshot/session behavior.
- `kicad-cli-runner` for safe KiCad CLI invocation and export wrappers.
- `mech-model` as a KiCad-independent mechanical representation.

Do not fork those parsers or create a competing board data model without a concrete missing capability. The viewer-facing DTO must nevertheless remain versioned and independent of the internal Rust structs.

### 5.4 Export orchestrator

The export orchestrator:

- Accepts an immutable snapshot identifier and requested artifacts.
- Runs KiCad CLI with fixed argument arrays, no shell expansion.
- Applies per-operation timeouts and cancellation.
- Writes only to the viewer cache/temp namespace.
- Records command, CLI version, capability, source snapshot hash, output path, output hash and duration.
- Rejects incomplete or stale outputs.
- Publishes artifact-ready events when the output has been fully written and validated.

The export orchestrator must not write to the user's project directory.

### 5.5 Artifact cache

Generated exports and normalized model snapshots are stored in an application cache, not adjacent to source files.

Recommended structure:

```text
<user-cache>/tamra/
  projects/<project-key>/
    snapshots/<revision-or-hash>/
      manifest.json
      source/
      model/
      schematic/<sheet-id>.svg
      pcb/layers/<layer-id>.svg
      pcb/board.glb
      diagnostics/
    current.json
  runtime/
    viewer-<instance-id>.json
  logs/
```

Requirements:

- Content-addressed artifacts should be reused when the source and export options are unchanged.
- Incomplete export directories must never become visible as completed revisions.
- Write artifacts to a temporary directory and atomically rename the completed directory/manifest into place.
- Apply a configurable size limit and least-recently-used cleanup.
- Do not remove the current snapshot or a snapshot currently being loaded by the frontend.
- Never cache secrets, KiCad API tokens, or MCP transport credentials with design assets.

---

## 6. Project loading and snapshot isolation

### 6.1 Supported inputs

Initial inputs:

- Project directory containing `.kicad_pro`.
- `.kicad_pro` file.
- Root `.kicad_sch` file.
- `.kicad_pcb` file.

For a standalone board or schematic, the viewer should provide the available views and indicate when a full project context is absent. It must not fabricate missing hierarchy or project metadata.

### 6.2 Project discovery

The adapter should:

1. Canonicalize and validate the selected path.
2. Determine whether the input is a directory, project, schematic, or board.
3. Find the corresponding project root and associated files without scanning outside the root unless a referenced absolute model/library path requires it.
4. Walk the hierarchical schematic tree from the root sheet.
5. Identify the project PCB and project-local library/model paths.
6. Build a document inventory with per-file hashes and parser/export capabilities.
7. Create the initial immutable snapshot.

Do not follow arbitrary symlinks outside the selected project root during recursive discovery. Explicitly referenced external assets may be resolved under the asset policy in Section 14.

### 6.3 Snapshot isolation

All parsing and exports must operate on a stable immutable snapshot, never on a file that may be in the middle of being written.

For standalone/file-watch mode:

1. Receive one or more filesystem notifications.
2. Coalesce duplicate events.
3. Wait until relevant files are stable using size/mtime checks and a bounded settle timeout.
4. Copy the changed files and required project context into a temporary snapshot directory.
5. Compute hashes and construct a manifest.
6. Parse and export from that snapshot.
7. Atomically publish the new revision only after all required initial artifacts are ready.

For MCP-attached mode:

- The MCP session provider is responsible for creating a coherent snapshot of the state it just committed.
- Reuse existing snapshot/copy facilities in `kicad-session` where possible.
- The viewer receives the immutable snapshot payload or snapshot bundle through the local bridge.
- Do not assume the underlying project files represent the current in-memory state.
- The snapshot manifest must identify whether the state is unsaved, saved, or unknown.

A snapshot must be internally consistent across schematic hierarchy, PCB, project settings and required local assets. If a complete snapshot cannot be made, report the missing document or capability and keep the previous valid revision visible.

### 6.4 Snapshot manifest

The manifest must include at least:

```json
{
  "schema": "tamra.viewer.snapshot/v1",
  "projectId": "uuid",
  "revision": 43,
  "baseRevision": 42,
  "source": {
    "format": "kicad",
    "projectPath": "project/demo.kicad_pro",
    "kicadVersion": "10.99.0",
    "provider": "mcp-headless"
  },
  "state": {
    "modified": true,
    "savedToDisk": false,
    "consistency": "coherent"
  },
  "documents": [
    {
      "documentId": "board-main",
      "kind": "pcb",
      "path": "demo.kicad_pcb",
      "sha256": "..."
    }
  ],
  "createdAt": "2026-12-23T12:00:00Z"
}
```

The example is illustrative. Actual paths must be project-relative wherever possible. A snapshot's project identity is not the same as its revision identity.

---

## 7. Live update architecture

### 7.1 Three update mechanisms

#### A. MCP event bridge (authoritative for MCP-applied changes)

After a successful operation, `kicad-ai-mcp` publishes an event containing the operation result, document identity, monotonically increasing revision and a reference or payload for an immutable design snapshot.

The event is emitted only after the operation has been committed and the existing MCP verification step has completed. A plan that has only been generated is not an applied change. A failed or rolled-back operation must not be represented as a successful design update.

The MCP publisher is optional and best-effort. An unavailable viewer, full event queue, timeout or bridge error must never fail or roll back an MCP design operation.

#### B. Filesystem watcher (external saved changes)

The viewer recursively watches relevant project files and refreshes after external changes settle. Watch `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, project-local libraries, and relevant model assets. Ignore lock files, backup files, temporary files, viewer cache, `.git`, and unrelated build outputs.

The watcher must handle atomic file replacement, rename events, bursts, duplicate notifications and dropped platform events. Periodic low-frequency reconciliation may be used as a recovery check, not as the primary update mechanism.

#### C. Snapshot reconciliation

On bridge reconnect, a revision gap, inconsistent file state, or explicit refresh, the viewer requests/receives a full project snapshot. It then rebuilds its document model and artifacts, preserving frontend state where the selected object still exists.

### 7.2 MCP event lifecycle

The event lifecycle should distinguish:

- `session.attached`
- `operation.started`
- `operation.plan_ready` (optional, preview only)
- `operation.applied`
- `operation.verified`
- `operation.failed`
- `document.snapshot_available`
- `document.saved`
- `session.detached`
- `session.resync_required`

A plan preview, when available, is shown as an overlay/ghost state and must never be merged into the committed design model before apply succeeds.

### 7.3 Revision model

- Each viewer project session has a stable `projectId`.
- Each attached MCP session has a stable `mcpSessionId`.
- Each document has a monotonic `documentRevision`.
- Each project snapshot has a monotonic `projectRevision` within the publishing session or a content hash for cross-session reconciliation.
- Each event has a unique `eventId` and sequence number.
- The viewer applies a delta only when its `baseRevision` matches the current revision.
- If the base revision does not match, reject the delta and request a full snapshot.
- Events are idempotent by `eventId`.
- If two sources change the same project, the viewer must prefer an explicitly attached MCP authoritative revision while attached, then reconcile disk state after save/detach. It must not silently overwrite an unsaved MCP snapshot with an older disk copy.

### 7.4 Delivery and backpressure

- MCP publisher uses a bounded asynchronous queue.
- Event publication has a short timeout and never blocks the MCP tool response indefinitely.
- Queue overflow marks the session as requiring a full resync. Do not silently drop an event and continue applying deltas.
- Viewer bridge acknowledges accepted event IDs and the highest accepted revision.
- Duplicate events are acknowledged but not applied twice.
- On disconnect, the viewer displays a connection-lost/stale indicator but keeps the last valid model visible.
- On reconnect, the viewer asks for a full snapshot unless the event history proves there is a contiguous replay path.

### 7.5 Update granularity

Initial version:

- Use full document snapshot updates for each successful relevant MCP document transaction if delta generation is not reliable.
- Keep the snapshot immutable and cache by content hash.
- Re-render only affected documents and only the necessary export artifacts.
- Do not reload unaffected schematic sheets or the full application.

Later version:

- Publish semantic object deltas using stable KiCad UUIDs.
- Use upsert/delete records for changed objects.
- Maintain a periodic full-snapshot reconciliation path.

Correctness is more important than minimizing payload size in the first release.

---

## 8. MCP integration contract

### 8.1 Integration must remain optional

The MCP server must continue to support its normal stdio MCP transport independently. It must not write HTTP, WebSocket, debug or viewer messages to stdout. It must not require the viewer executable or its Rust/React dependencies.

Viewer integration is enabled only through explicit configuration or an explicit viewer helper invocation. Default behavior when integration is disabled is identical to the existing MCP behavior.

### 8.2 Preferred integration shape

Add a small optional viewer publisher component to the MCP server. It should be isolated behind an interface similar to:

```rust
#[async_trait]
pub trait ViewerPublisher: Send + Sync {
    async fn publish_operation(&self, event: ViewerOperationEvent) -> Result<()>;
    async fn publish_snapshot(&self, snapshot: ViewerSnapshotBundle) -> Result<()>;
    async fn attach_status(&self, session: ViewerSessionDescriptor) -> Result<ViewerAttachStatus>;
}
```

Use a no-op implementation when viewer integration is disabled. Errors from the publisher are logged and surfaced in viewer integration status, but do not alter an already committed design operation's result.

The actual trait and module names may follow the existing MCP code style.

### 8.3 Snapshot capture from active sessions

The MCP session layer must expose a read-only snapshot capture operation for the viewer publisher. It should reuse existing `kicad-session` provider logic and existing KiCad API copy/export support where possible.

The snapshot must represent the committed in-memory state, not merely the last saved source file. For KiCad provider modes that cannot supply an in-memory snapshot, the publisher must report `snapshot_unavailable` and the viewer may fall back to the last saved disk snapshot. It must not report a newer rendered revision until it has that revision's snapshot.

The viewer publisher must be invoked after the existing operation apply/verify boundary. Avoid sprinkling viewer-specific logic through every individual MCP tool handler if a common successful-transaction boundary is available.

### 8.4 Optional MCP helper tools

Add an optional viewer toolset, not a mandatory replacement for core design tools. Initial helper tools:

| Tool | Behavior | Must not do |
|---|---|---|
| `viewer_open` | Open or focus the standalone viewer for the active project and attach the current MCP session, subject to explicit configuration | Modify design files |
| `viewer_status` | Report whether a viewer is installed, running, attached, current, stale or needs resync | Fail if no viewer is installed |

The helper toolset should only be exposed when viewer integration is configured, or return a clear actionable unavailable response. Do not make all existing MCP tools depend on the helper toolset.

No `viewer_apply`, `viewer_edit`, or direct design mutation operation is included in this specification.

### 8.5 Process launch policy

If `viewer_open` is supported:

- The viewer executable path must be configured or safely resolved from a known installation path.
- Do not search arbitrary directories or execute a filename from the project.
- Launch only the configured viewer binary with the canonical project path as an argument.
- Never pass shell command strings.
- Use an explicit allow/deny policy for automatic launch.
- A failed launch must not affect MCP session state.

### 8.6 Viewer bridge discovery

When the viewer starts, it creates a per-user runtime registration file containing:

- Protocol version.
- Viewer instance ID.
- Process ID and process start time.
- Loopback address and port.
- Random high-entropy bridge credential.
- Expiry/heartbeat information.
- Open project IDs and canonical project-path hashes.

The registration file must be created with user-only permissions where supported. Stale registrations must be pruned after verifying process identity/liveness. Do not store bridge credentials in the project directory or source-controlled configuration.

### 8.7 Local bridge transport

Initial transport:

- MCP publisher to viewer: authenticated HTTP POST over loopback.
- Viewer backend to browser: same-origin WebSocket.
- Viewer API to browser: same-origin REST.

The viewer binds to loopback only by default. The bridge requires an authorization token separate from any browser session credential. Validate request origin and content type. Do not enable wildcard CORS. Rate-limit and cap message/body sizes.

A future Unix domain socket / Windows named-pipe transport may replace or complement the loopback HTTP ingress without changing the event schema.

### 8.8 Versioned event envelope

All bridge messages use a versioned envelope:

```json
{
  "protocol": "tamra.viewer.bridge/v1",
  "eventId": "uuid",
  "sequence": 87,
  "projectId": "uuid",
  "mcpSessionId": "uuid",
  "documentId": "board-main",
  "documentRevision": 43,
  "projectRevision": 108,
  "type": "document.snapshot_available",
  "createdAt": "2026-12-23T12:00:00Z",
  "payload": {
    "snapshotId": "sha256:...",
    "state": "modified-unsaved",
    "changedPaths": ["demo.kicad_pcb"]
  }
}
```

The example is illustrative. `protocol` identifies the contract version; `eventId` makes retries idempotent; sequence/revision fields provide ordering and gap detection.

### 8.9 Bridge endpoints

Initial local bridge API:

| Endpoint | Method | Purpose |
|---|---|---|
| `/bridge/v1/health` | GET | Authenticated bridge health and protocol compatibility |
| `/bridge/v1/attach` | POST | Attach MCP session and identify project/document set |
| `/bridge/v1/events` | POST | Publish one or more versioned MCP events |
| `/bridge/v1/snapshots` | POST | Upload an immutable project/document snapshot bundle |
| `/bridge/v1/detach` | POST | Detach MCP session |

The exact HTTP status and response schemas must be documented and tested. A protocol mismatch must fail closed and request an upgrade or fallback, not silently misinterpret payloads.

---

## 9. Normalized viewer model

### 9.1 Separation of concerns

Maintain three distinct representations:

1. **Source snapshot:** immutable KiCad project files plus manifest.
2. **Semantic viewer model:** normalized project, schematic and PCB entities for search, selection, cross-probing and properties.
3. **Render artifacts/scenes:** SVG layer exports, GLB model and any raster fallback.

Do not use the rendered SVG as the only source of semantic information. Do not treat a renderer-specific geometry structure as the canonical source model.

### 9.2 Model schema

Use a versioned viewer schema such as `tamra.viewer.model/v1`.

Top-level model:

```json
{
  "schema": "tamra.viewer.model/v1",
  "projectId": "uuid",
  "revision": 43,
  "units": "nm",
  "coordinateSystem": "kicad-board",
  "documents": [],
  "assets": [],
  "diagnostics": []
}
```

Use integer nanometres for canonical geometry values wherever practical. This avoids accumulating floating-point conversion error between KiCad's internal geometry and JavaScript. Convert to millimetres only for display and measurement formatting. Include an explicit coordinate system, axis orientation and origin convention. Never let a frontend component infer the axis direction.

### 9.3 Stable identity

- Use KiCad UUID/KIID values as stable item IDs when available.
- For legacy identifiers, use stable source identifiers such as timestamps where supported.
- If a synthetic ID is necessary, mark it as synthetic and make its generation deterministic from source document identity and semantic object identity.
- Do not use current array index as the primary object identity.
- Include document ID and hierarchical sheet instance path where a symbol/instance may appear more than once.
- Keep reference designator, value and net name as attributes, not as the sole identity.

### 9.4 Schematic model requirements

The model should represent, where present:

- Project schematic hierarchy and sheet paths.
- Sheet UUID, name, file path, page number and page settings.
- Symbol instances, library IDs, UUIDs, references, values, fields, unit numbers and orientation/mirroring.
- Pin numbers, names, positions, types and instance association.
- Wires, buses, bus entries, junctions and no-connect markers.
- Local, global and hierarchical labels.
- Power symbols and power flags.
- Text, text boxes, graphics, image references and title block information.
- Netlist/connectivity information, including pin-to-net associations, when available from KiCad or the existing model.
- Links between component instances and PCB footprints when the project data supports them.

The viewer must preserve and display hierarchical sheet navigation. Unsupported schematic elements should be reported as incomplete rendering/model coverage rather than silently omitted without an indication.

### 9.5 PCB model requirements

The model should represent, where present:

- Board outline, cutouts, edge geometry and board dimensions.
- Copper layer stack, layer types, layer order and enabled state.
- Footprints, references, values, UUIDs, placement, rotation, side, lock and DNP state.
- Pads, pad number, local/board location, shape, size, drill, layers, net and pad attributes.
- Tracks and arcs, width, layer, net, lock state and stable IDs.
- Vias, diameter, drill, span, net and via type where available.
- Zones, layer set, net, priority, outline and fill status.
- Footprint graphics and text, including reference/value fields.
- Board drawings, dimensions, keepouts and text on relevant layers.
- 3D model references, transforms, offsets, rotations and scale.
- Nets and net classes where available.
- Ratsnest/unrouted connection information when available.
- DRC findings with rule ID, severity, location, affected object IDs and message when produced by KiCad.

The semantic model may initially have less geometry detail than KiCad's renderer. The exported SVG/GLB remains the fidelity path for the complete visual representation. Model coverage gaps must be visible in diagnostics.

### 9.6 Cross-probing

The viewer should support:

- Selecting a schematic symbol and highlighting its linked PCB footprint when association exists.
- Selecting a PCB footprint and locating the corresponding schematic symbol/instance.
- Selecting a net and highlighting connected schematic pins, PCB pads and tracks where connectivity is available.
- Selecting a pad and displaying its net, pin/component association, layer and dimensions.

If mapping is ambiguous or missing, show the association as unavailable. Never infer component mapping solely from a matching reference string when the project has duplicate hierarchical instances or unresolved references.

---

## 10. Rendering design

### 10.1 Rendering pipeline overview

```mermaid
flowchart LR
    Snapshot[Immutable KiCad snapshot]
    Parse[KiCad adapter + semantic model]
    SchSVG[Per-sheet schematic SVG]
    PcbSVG[Per-layer PCB SVG]
    GLB[PCB GLB]
    Schematic[Schematic viewer]
    Board2D[PCB 2D viewer]
    Board3D[PCB 3D viewer]
    Snapshot --> Parse
    Snapshot --> SchSVG
    Snapshot --> PcbSVG
    Snapshot --> GLB
    Parse --> Schematic
    Parse --> Board2D
    Parse --> Board3D
    SchSVG --> Schematic
    PcbSVG --> Board2D
    GLB --> Board3D
```

### 10.2 Schematic 2D

**Initial renderer:** KiCad CLI SVG export, one SVG per sheet.

Illustrative invocation against an immutable snapshot:

```sh
kicad-cli sch export svg \
  --output <cache>/schematic-svg \
  --exclude-drawing-sheet \
  <snapshot>/project.kicad_sch
```

The backend must use the installed command's probed syntax and retain the complete per-sheet output mapping. Do not assume the output filename is identical across all project/hierarchy cases.

Reasons:

- KiCad owns symbol rendering, fonts, line joins, pin presentation, text placement and sheet drawing fidelity.
- KiCad 10 CLI documentation includes schematic SVG export.
- Hierarchical sheet output can be generated separately and refreshed selectively.

Requirements:

- Export from an immutable snapshot.
- Discover all sheets and map exported files to stable sheet IDs.
- Load SVG as a safe local asset. Do not execute embedded scripts or arbitrary external resource links.
- Maintain zoom/pan independently per sheet.
- Add transparent overlay geometry for selection, search highlights, net highlighting and AI operation emphasis.
- Keep selection hit testing backed by the semantic model, not by fragile SVG element IDs.
- Refresh only changed sheets where file/snapshot differences identify them.
- Preserve selected sheet and camera state during refresh.

**Later native renderer:** if finer-grained live updates become necessary, implement an SVG scene renderer from normalized schematic geometry. It must pass visual comparison against KiCad CLI output for the supported feature set before replacing CLI SVG as the default path.

### 10.3 PCB 2D

**Initial renderer:** KiCad CLI multi-layer SVG export plus semantic overlays.

Illustrative invocation against an immutable snapshot:

```sh
kicad-cli pcb export svg \
  --mode-multi \
  --output <cache>/pcb-svg \
  --layers F.Cu,B.Cu,F.Silkscreen,B.Silkscreen,Edge.Cuts \
  <snapshot>/project.kicad_pcb
```

The exact layer list must be derived from the board's layer stack and installed CLI capability. The viewer must not assume every listed layer exists on every board.

Requirements:

- Export each selected layer independently or use multi-layer export output that can be mapped deterministically to layer names.
- Show/hide copper, mask, silkscreen, fab, edge cuts, courtyard, paste, and user layers when exported.
- Maintain top/bottom side controls and mirror the bottom view according to KiCad conventions.
- Use semantic model data for component selection, net search, pad inspection, object properties and cross-probing.
- Use overlay geometry for selected footprints, pads, nets, DRC markers and active AI operations.
- Preserve pan/zoom and layer visibility when the underlying board changes.
- Keep SVG exports as the initial high-fidelity background. Move dense interactive geometry to PixiJS/WebGL incrementally as performance and hit-testing requirements justify it.
- Implement viewport clipping and spatial indexing for semantic hit tests. Do not linearly test every track and pad for every pointer event.

A native GPU renderer must support geometry batching, per-layer visibility, object picking, net highlighting and selection without rebuilding the entire scene after a small operation.

### 10.4 PCB 3D

**Primary renderer:** KiCad CLI GLB export, loaded with Three.js GLTFLoader.

Illustrative invocation for CLI builds that expose these options:

```sh
kicad-cli pcb export glb \
  --output <cache>/board.glb \
  --include-tracks \
  --include-pads \
  --include-zones \
  --include-inner-copper \
  --include-silkscreen \
  --include-soldermask \
  <snapshot>/project.kicad_pcb
```

These options can materially increase export time and scene complexity. Select the required visual detail based on the current view/settings, and probe option support before invocation.

Requirements:

- Probe whether `pcb export glb` exists and whether required flags are supported.
- Generate GLB from the same immutable snapshot revision as the 2D and semantic model.
- Run GLB generation asynchronously. Do not block 2D updates while 3D assets are generated.
- Generate 3D on initial open when supported and on subsequent board revisions when the 3D tab is visible or auto-refresh policy permits.
- Do not run expensive 3D exports for every intermediate event in a burst. Coalesce to the latest stable revision.
- If an older GLB export finishes after a newer revision exists, discard it from the active view.
- Preserve camera/orbit/zoom state when replacing a scene.
- Load project-local and permitted external model assets from snapshot-resolved paths.
- Provide controls for top/bottom/isometric view, orbit, pan, zoom, board visibility and supported model/layer visibility.
- If the installed KiCad CLI cannot generate GLB, show an explicit capability message. Do not display an old 3D model as if it belongs to a newer board revision.

A STEP-to-GLB pipeline using a browser-compatible OpenCascade importer may be evaluated later for KiCad versions without GLB export. It is not a v1 requirement because it introduces a substantial geometry, WASM and model-fidelity dependency.

### 10.5 Export capability detection

At startup and when a different KiCad installation is selected:

- Run `kicad-cli version`.
- Probe command families and options through help output or carefully controlled capability checks.
- Record supported schematic SVG, PCB SVG, GLB, STEP, PNG and DRC commands/options.
- Avoid assuming that two builds with the same major/minor number expose identical subcommands.
- Store the capability profile in the project/session metadata and display unsupported features clearly.

### 10.6 Rendering status

Every view should show its rendered revision and source state. Example labels:

- `Live · revision 43 · unsaved`
- `Saved · revision 43`
- `Updating 3D… · revision 43`
- `Stale · last rendered revision 42`
- `3D export unsupported by this KiCad CLI`
- `Partial model · 2 unsupported objects`

A stale render must not look current.

---

## 11. User interface specification

### 11.1 Visual direction and design principles

Tamra must look and behave like a modern professional engineering application: minimal, precise, calm, information-rich and centered on the design canvas. It must not look like a generic AI product or marketing dashboard.
Use the apple-design skill to create visual designs and experience

**Visual principles:**

- **Canvas first.** Schematic and PCB work surfaces receive the majority of the available window. Panels and controls must support inspection without competing with the design.
- **Minimal chrome.** Use compact toolbars, clear hierarchy, restrained borders and purposeful spacing. Avoid decorative surfaces and redundant containers.
- **Engineering clarity.** Make coordinates, units, references, net names, layer names, revisions and diagnostic states easy to read. Use tabular or monospaced typography for numeric and machine-oriented values where it improves alignment.
- **Neutral application shell.** Use a restrained neutral palette for navigation, panels and controls. Reserve saturated colors for PCB layers, selection, connectivity and meaningful status indicators.
- **Consistent technical color semantics.** Preserve recognizable layer colors and provide a layer legend. Use stable severity colors for errors, warnings and informational findings. Never use color as the only status indicator.
- **Subtle geometry.** Prefer square or lightly rounded corners, thin separators and minimal elevation. Use shadows only when they clarify layering or modal focus.
- **Functional motion only.** Transitions must communicate selection, focus, loading or a design change. Keep them short, restrained and disableable with reduced-motion preferences.
- **Responsive layout.** Panels may collapse on smaller windows, but essential canvas controls and document identity must remain accessible.
- **Apple Design** Follow apple design concepts for UI design
- **Animationa** - Make use of animations where ever need for Ui elements. 

**Baseline visual system:**

- Use a 4 px spacing base with a small, consistent spacing scale (4, 8, 12, 16, 24 and 32 px).
- Use compact, readable system sans-serif typography for interface text. Use tabular numerals or a monospace face for coordinates, measurements, UUIDs, net names and technical identifiers where useful.
- Use 1 px separators and restrained neutral surface differences to define panels. Corner radii should generally remain in the 4–6 px range; reserve larger radii for dialogs only when needed.
- Support light and dark application themes. Default to the operating-system preference, and allow the schematic/PCB canvas theme to be configured independently from the application chrome.
- Use a consistent line-icon set with restrained stroke weight. Icons supplement text labels and must not replace labels for ambiguous or high-impact commands.
- Buttons and controls should have clear primary, secondary and tertiary hierarchy. Most workspace actions should be quiet controls; use a filled primary action only for a small number of high-value commands.
- Use compact status labels with text and, where useful, a small semantic icon. Avoid large colored status panels for routine state.
- Keep a consistent alignment grid for toolbars, property rows, tables and numeric columns. Prefer tables and grouped property rows over decorative cards.

**Explicitly avoid generic AI-product styling (AI slop):**

- No decorative gradient backgrounds, rainbow gradients, neon glows, blurred color blobs or glassmorphism.
- No oversized hero headings, marketing-style dashboard cards, gratuitous empty-state illustrations or decorative charts.
- No sparkle icons, robot mascots, AI-themed ornamentation or chat interface as the primary workspace.
- No excessive pill buttons, oversized rounded cards, heavy drop shadows or animated glowing borders.
- No confetti, pulsing effects or attention-grabbing animation for ordinary design operations.
- Do not put every property, metric or message in a separate card. Use compact tables, grouped fields, lists and contextual inspectors.

The design must feel deliberate and specific to electronic design automation. Use the actual schematic, board, layer stack, net graph and diagnostic markers as the visual content. AI activity is supporting operational information, not the visual identity of the application.

### 11.2 Workspace layout

The default workspace should consist of:

- **Top application bar:** Tamra identity, project/document name, active revision and save state, MCP connection state, and a small set of global actions.
- **Primary toolbar:** view tabs (Schematic, PCB 2D, PCB 3D when available), fit/zoom controls, selection mode, measurement tools and view-specific commands.
- **Left navigation panel:** project tree, schematic hierarchy, document switcher, component search and net navigation. This panel must be collapsible and resizable.
- **Center canvas:** the active schematic, PCB 2D or PCB 3D work surface. Optional split view may show schematic and PCB simultaneously.
- **Right inspector:** properties for the selected object, connectivity, footprint/pad data, layer and related-object navigation. This panel must be collapsible and resizable.
- **Bottom activity/diagnostics panel:** operation history, background export jobs and ERC/DRC findings. This panel must be collapsible and resizable.

Panels must not permanently consume space when empty. Persist panel sizes and visibility per user preference. The canvas should expand into available space when side or bottom panels are collapsed. Use compact tabs and section headers rather than nested card grids.

### 11.3 Schematic workspace

- Hierarchical sheet selector with clear root/child sheet relationships.
- Fit-to-sheet, zoom, pan and reset view.
- Search by component reference, value, symbol name or net name.
- Select component, pin, net, wire, label and junction when supported by the semantic model.
- Net highlighting and schematic-to-PCB cross-probing.
- Display title block and page metadata in a contextual properties area, not as a permanent overlay.
- Maintain readable symbol and pin labels at practical zoom levels. Provide a sensible label visibility strategy when zoomed far out.
- Keep selection outlines and overlays visually distinct from the source drawing.

### 11.4 PCB 2D workspace

- Layer panel with visibility, order and opacity controls.
- Board side selector: top, bottom and combined views where meaningful.
- Component/footprint browser with reference and value search.
- Net browser, net highlighting and connected-object focus.
- Grid, units, coordinate readout and measurement tools.
- Fit board, zoom, pan and reset view.
- Selected footprint/pad/track/via/zone property inspector.
- DRC marker overlay and filters by severity/rule when diagnostics exist.
- AI/MCP operation overlay that identifies added, moved, deleted or modified objects without hiding the actual board.
- Layer colors must be configurable, with sensible defaults and a visible legend.
- Use hover/selection emphasis sparingly; do not reduce the contrast of unrelated board geometry so much that the design becomes difficult to inspect.

### 11.5 PCB 3D workspace

- Orbit, pan and zoom with predictable controls.
- Preset camera orientations and fit-to-board.
- Board top/bottom visibility.
- Component visibility and model selection where source identity metadata can be mapped safely.
- Show/hide board materials and layers when the 3D artifact includes them.
- 3D revision and export status, including the source snapshot revision.
- Provide a clear fallback explanation when 3D export or referenced models are unavailable.
- Use restrained lighting and material colors that communicate board construction accurately; avoid cinematic effects that make inspection harder.

### 11.6 Operation activity panel

The activity panel correlates MCP events with visual updates. For each operation show:

- Tool/operation name.
- Human-readable summary when available.
- Start and completion time.
- Status: running, applied, verified, failed, or preview.
- Affected document and object IDs when known.
- Revision created by the operation.
- Whether the change is saved to disk.
- Action to focus/highlight affected objects.

Use a compact chronological list with expandable details. Do not expose raw sensitive payloads or large internal tool arguments by default. The activity panel must remain secondary to the drawing canvas and must not become a chat interface.

### 11.7 Design diagnostics

- Show ERC and DRC only when a completed result is available.
- Each finding should include severity, rule identifier, description, location and associated object IDs where known.
- Selecting a finding focuses the appropriate view and highlights its location.
- Distinguish `not run`, `running`, `passed`, `failed`, `error`, and `stale`.
- A viewer refresh must invalidate diagnostics whose source revision no longer matches the design revision.
- Present findings in a filterable list or table. Use severity markers and concise text rather than large status cards.

### 11.8 Accessibility and usability

- Provide keyboard navigation for primary views, search, selection, zoom and panel focus.
- Ensure focus indicators are visible and consistent.
- Maintain readable contrast for text, selection, status indicators and layer controls.
- Do not encode connectivity, status or severity by color alone; include labels, icons or patterns as appropriate.
- Respect operating-system reduced-motion preferences.
- Tooltips should clarify non-obvious controls without replacing visible labels for frequently used actions.

## 12. Frontend state and live rendering behavior

### 12.1 State categories

Keep the following state separate:

- Project/document data.
- Semantic object indexes.
- Render assets and render revisions.
- Active selection and multi-selection.
- Layer visibility/opacity.
- Viewport/camera state.
- Panel layout.
- Activity and diagnostics.
- Connection and source freshness state.

The selection/camera/layer state must not be reset merely because a new snapshot has arrived.

### 12.2 WebSocket messages

The viewer backend should emit normalized browser events such as:

- `project.loaded`
- `document.updated`
- `render.started`
- `render.completed`
- `render.failed`
- `operation.started`
- `operation.completed`
- `operation.failed`
- `diagnostics.updated`
- `bridge.connected`
- `bridge.disconnected`
- `project.stale`
- `project.resynced`

WebSocket browser events are not the same as MCP bridge events. They are an internal viewer API contract and may be derived from one or more bridge/filesystem events.

### 12.3 Rendering update policy

- Apply new semantic model revisions without full page reload.
- Refresh only affected sheet/layer/document assets.
- Keep old valid render visible while new render is in progress, clearly labeled with its old revision.
- Do not show new semantic properties over an old drawing without indicating the revision mismatch.
- Apply the new semantic model and corresponding required 2D artifacts as one revision transition.
- Permit 3D to lag behind 2D with an explicit `3D updating` label.
- If a newer revision arrives while an older export is running, cancel the old process where safe or discard its output.

### 12.4 Operation change visualization

For successful operations, highlight the affected object(s) and briefly animate their change:

- New footprint/symbol: briefly highlight the added item with a clear outline or restrained selection tint.
- Moved component: briefly indicate the previous and new positions, then retain the normal selected-object treatment.
- Track routing: optionally reveal the new path progressively when semantic segment geometry is available; keep the effect brief and subtle.
- Deleted object: show a transient removal marker only if the event contains sufficient before-state data.
- Net change: highlight connected pads, pins and tracks where connectivity is known.

The change highlight is an explanatory layer, not part of the source model. It must be dismissible, respect reduced-motion preferences and never obscure normal inspection.

---

## 13. Backend API

### 13.1 REST API

Initial API endpoints:

| Endpoint | Method | Purpose |
|---|---|---|
| `/api/v1/health` | GET | Viewer process health and build version |
| `/api/v1/projects` | GET | List open viewer projects |
| `/api/v1/projects` | POST | Open a project/file in the viewer |
| `/api/v1/projects/{projectId}` | GET | Project metadata and source state |
| `/api/v1/projects/{projectId}/documents` | GET | Document inventory |
| `/api/v1/projects/{projectId}/model` | GET | Current normalized semantic model or selected model projection |
| `/api/v1/projects/{projectId}/revisions` | GET | Recent revision metadata |
| `/api/v1/projects/{projectId}/assets/{assetId}` | GET | Read an immutable generated asset |
| `/api/v1/projects/{projectId}/refresh` | POST | Request a safe full refresh/reconciliation |
| `/api/v1/projects/{projectId}/diagnostics` | GET | Current diagnostics with revision provenance |

Use pagination for large object collections. Do not return an entire large PCB model in response to a single property-inspector request.

### 13.2 WebSocket API

- `/api/v1/ws` streams viewer events.
- A client may subscribe to one or more project IDs.
- The server must send the current revision/connection state immediately after subscription.
- Reconnecting clients must reconcile from the REST API if their last event sequence is no longer available.

### 13.3 API constraints

- All file paths are resolved and validated on the backend.
- The browser cannot request arbitrary local files by path.
- Assets are served only from the viewer's managed cache and approved snapshot roots.
- Large assets should support caching headers and immutable content hashes.
- Avoid exposing process execution or arbitrary KiCad CLI arguments through the browser API.

---

## 14. Security and privacy

### 14.1 Local server

- Bind to `127.0.0.1` by default.
- Do not bind to `0.0.0.0` unless the user explicitly configures remote access in a future release.
- Generate unpredictable per-process browser session credentials.
- Validate same-origin requests and avoid wildcard CORS.
- Protect state-changing local API calls against CSRF.
- Keep bridge authentication credentials distinct from browser credentials.
- Set restrictive permissions on runtime registration and cache metadata where supported.

### 14.2 Filesystem access

- Open only a user-selected project or an explicitly supplied MCP snapshot.
- Do not recursively scan the user's home directory.
- Reject path traversal and unexpected absolute paths in project-relative manifest entries.
- Apply symlink resolution policy and prevent unintended reads outside the project root.
- Read files only. The viewer must not rewrite source files, project settings, library files, or lock files.
- The viewer cache must be outside the source project by default.

### 14.3 Process execution

- Invoke KiCad CLI through fixed argument arrays.
- Never use `sh -c`, PowerShell command strings, `cmd /c`, or shell interpolation for export execution.
- Validate paths and option values.
- Apply process timeouts and terminate child processes on shutdown where possible.
- Capture bounded stdout/stderr for troubleshooting.
- Do not allow the browser to choose arbitrary executable paths or CLI arguments.

### 14.4 Data handling

- No design files are uploaded to external services.
- No analytics/telemetry by default.
- Logs must avoid full schematic/PCB contents, component vendor private metadata or credentials.
- External 3D model loading is local-only by default. Remote model retrieval is out of scope for v1.

---

## 15. Compatibility and graceful degradation

### 15.1 KiCad versions

Initial target is the same compatibility range as the existing MCP project:

- KiCad 11 / 10.99 development builds as first-class API/export targets.
- KiCad 10 as a file/CLI fallback where the relevant parser/exporter supports the file.

The viewer must not hard-code a version-to-feature mapping as its only source of truth. Detect commands and options from the installed binaries and test actual operations against temporary snapshots.

### 15.2 Capability matrix

Maintain a per-installation capability report including:

- CLI version and full build string.
- Schematic SVG export.
- PCB SVG export and multi-layer mode.
- GLB export and supported GLB flags.
- STEP/VRML export.
- PCB render/raster export, when present.
- ERC and DRC command support.
- Headless IPC/API-server support, for diagnostics only.

The viewer does not require KiCad IPC for standalone viewing. The MCP integration is the in-memory update source.

### 15.3 Unsupported features

If an export or parser feature is unavailable:

- Continue to show other supported views.
- Display an actionable capability message.
- Mark the model/view as partial where applicable.
- Never substitute an older render and label it current.
- Do not claim the design passed validation if a validation command could not run.

---

## 16. Performance and reliability requirements

Performance targets must be validated against a published set of representative KiCad fixtures. The numbers below are initial engineering targets, not guarantees independent of hardware or board complexity.

| Area | Initial target |
|---|---|
| UI responsiveness | Common pointer, zoom, pan and selection interactions should remain responsive; expensive parsing/export must not run on the browser main thread |
| Small MCP change to visible 2D update | Target p95 under 2 seconds on a documented reference machine and representative board |
| 2D layer change | Target under 100 ms after assets are loaded |
| Semantic object selection | Target under 50 ms for a normal project using spatial/indexed lookup |
| Initial medium-project display | Target under 5 seconds for a documented fixture, excluding optional 3D generation |
| 3D regeneration | Asynchronous, cancellable/stale-discarded; no fixed latency promise |
| Bridge recovery | Full snapshot resync restores a correct state after missed events |
| File watcher | Coalesce write bursts and publish no partial/invalid revision |
| Resource lifecycle | Bounded cache, bounded queues, bounded diagnostic output and process timeouts |

### 16.1 Reference test fixtures

Maintain fixtures covering:

- Small schematic + 2-layer board.
- Hierarchical schematic with multiple sheets.
- Medium component count, dense routing and zones.
- Multi-layer board with blind/buried vias.
- Board with complex footprint graphics and text.
- Project-local 3D models and missing model references.
- KiCad 10 file format and KiCad 11/10.99 file format.
- Large board stress fixture for parsing, rendering and selection benchmarks.

### 16.2 Failure behavior

- If parsing fails for a new snapshot, retain the last valid model and show the parse error.
- If one SVG layer fails, show other available layers and mark the failed layer.
- If GLB export fails, preserve the previous 3D scene but mark it stale and show the failure.
- If bridge events are missed, request full snapshot reconciliation.
- If source files change during snapshot creation, discard the incomplete snapshot and retry after settling.
- If KiCad CLI crashes or times out, terminate the process, retain logs and preserve the last valid visual state.

---

## 17. Observability and diagnostics

The viewer should log structured events for:

- Project open/close.
- Detected KiCad installation/version/capabilities.
- Snapshot creation and hashes.
- File watcher events and coalescing.
- MCP bridge attach/detach and protocol compatibility.
- Event IDs, revisions, acknowledgements and resyncs.
- Parsing/export job start, duration, result and output hash.
- Cache hits/misses/evictions.
- Frontend connection and API errors.

Do not log the full content of design files. Provide a diagnostics export that contains environment versions, capability probes, event/revision history, job summaries and sanitized errors. Make inclusion of filesystem paths configurable or redactable.

---

## 18. Testing strategy

### 18.1 Unit tests

- Project discovery and hierarchical sheet traversal.
- KiCad CLI capability probe parser.
- Snapshot manifest validation and hashing.
- Path canonicalization and traversal protection.
- File watcher debounce, atomic replace and stale event handling.
- Event ordering, idempotency and revision gap detection.
- Cache content hashing and eviction.
- Semantic ID stability.
- Coordinate transform/unit conversion.
- Renderer asset mapping and stale output rejection.

### 18.2 Integration tests

- Open a standalone KiCad project with no MCP process and no KiCad GUI.
- Generate schematic SVG and PCB layer SVG from a stable snapshot.
- Generate GLB when the installed CLI supports it.
- Modify project files externally and confirm the viewer updates.
- Attach a mocked MCP publisher and send operation/snapshot events.
- Simulate a successful but unsaved MCP revision and verify the viewer shows it as unsaved.
- Simulate missed/out-of-order/duplicate events and verify full resync.
- Verify an MCP bridge failure does not fail or roll back a design operation.
- Verify the viewer never changes source project file hashes.
- Verify stale SVG/GLB results are not promoted to a newer revision.

### 18.3 End-to-end tests

- Start viewer binary with a known fixture.
- Open the browser workspace and inspect schematic/PCB tabs.
- Publish a footprint move event from a test MCP publisher.
- Confirm component selection, properties, revision and AI activity update.
- Publish a snapshot that is not saved to disk and confirm the unsaved indicator.
- Save the project and confirm the viewer reconciles disk state without duplicate/incorrect updates.
- Disconnect publisher and verify stale/connected status transitions correctly.

### 18.4 Visual regression

- Keep golden KiCad CLI SVG exports from supported versions.
- Validate viewBox, bounds, sheet count, layer count and important geometry.
- Use screenshot/visual regression tests for representative schematic/PCB/3D fixtures.
- Ensure renderer changes do not silently drop text, pads, zones or board-edge geometry.

### 18.5 Platform CI

Build and test on Windows, macOS and Linux. Test packaging and runtime discovery on each platform. KiCad installation paths and CLI discovery must be platform-aware and overrideable.

---

## 19. Implementation phases and acceptance criteria

### Phase 0: Architecture and integration contract

Deliverables:

- Confirm viewer binary CLI and local host lifecycle.
- Define versioned bridge protocol and snapshot manifest.
- Add mock MCP publisher and mock viewer receiver tests.
- Define the shared viewer model schema.
- Define the runtime KiCad capability probe.

Acceptance:

- Protocol fixtures pass in both viewer and MCP test suites.
- MCP operation results are unaffected when the publisher is disabled or unreachable.
- No viewer output appears on MCP stdout.

### Phase 1: Standalone project viewer

Deliverables:

- Rust binary with CLI project open.
- Embedded React frontend served on loopback.
- Project discovery and file snapshot manager.
- Schematic SVG export and display.
- PCB layer SVG export and display.
- Layer toggles, pan/zoom, document tree and basic properties.

Acceptance:

- A KiCad project can be opened without KiCad GUI or MCP running.
- Schematic hierarchy and PCB render correctly for baseline fixtures.
- Viewer never modifies source file hashes.

### Phase 2: Live filesystem refresh

Deliverables:

- Recursive relevant-file watcher.
- Debounced stable snapshots.
- Incremental sheet/layer export selection.
- Revision and stale-state indicators.

Acceptance:

- External saved changes refresh only affected views where possible.
- Partial writes and atomic replacements never become active snapshots.
- UI preserves viewport/layer/selection where the selected object survives.

### Phase 3: MCP live bridge

Deliverables:

- Optional MCP publisher.
- Viewer process registration and attach handshake.
- Snapshot capture from active MCP providers.
- Event ingestion, acknowledgement and revision reconciliation.
- Optional `viewer_open` and `viewer_status` tools.

Acceptance:

- An AI-applied schematic/PCB change updates the viewer before it is saved to disk, where the provider can provide an in-memory snapshot.
- UI accurately marks applied-but-unsaved state.
- Viewer disconnection or publisher errors do not affect the MCP transaction.
- Missing events result in a full snapshot resync.

### Phase 4: Interactive model and cross-probing

Deliverables:

- Normalized schematic/PCB object model.
- Stable object ID index and spatial index.
- Component/pad/net selection.
- Property inspector.
- Schematic-to-PCB cross-probing.
- AI affected-object highlighting.

Acceptance:

- Supported entities can be selected and inspected.
- Cross-probing is correct for fixtures with unambiguous project mapping.
- Unsupported/ambiguous mapping is reported rather than guessed.

### Phase 5: 3D PCB and diagnostics

Deliverables:

- GLB export capability detection and Three.js viewer.
- Asynchronous revision-aware 3D job queue.
- DRC/ ERC report presentation with revision provenance.
- Diagnostic marker selection/focus.

Acceptance:

- 3D scene is tied to the exact source snapshot revision.
- Older 3D jobs cannot overwrite newer scenes.
- Diagnostics show their originating revision and become stale after design changes.

### Phase 6: Performance and release hardening

Deliverables:

- Large-board renderer optimization.
- Cache policies and diagnostics export.
- Installer/package for Windows, macOS and Linux.
- Performance benchmark report.
- User documentation and troubleshooting guide.

Acceptance:

- Platform packaging tests pass.
- Defined performance targets are measured on documented reference fixtures.
- No source-project mutation occurs in test runs.

---

## 20. Proposed source layout

The implementation should preserve the separation between runtime, project adapter, protocol, rendering orchestration and frontend.

```text
tamra/
├── Cargo.toml
├── crates/
│   ├── viewer-app/                 # Binary, CLI, startup/shutdown
│   ├── viewer-core/                # Project/session state, revision manager
│   ├── viewer-kicad/               # KiCad discovery, source adapter, model mapping
│   ├── viewer-snapshot/            # Immutable snapshot manager and manifest
│   ├── viewer-export/              # KiCad CLI export orchestration
│   ├── viewer-bridge/              # MCP bridge receiver and protocol
│   ├── viewer-api/                 # Axum REST/WebSocket API
│   └── viewer-cache/               # Content-addressed artifact cache
├── frontend/
│   ├── package.json
│   ├── vite.config.ts
│   └── src/
│       ├── app/
│       ├── components/
│       ├── project/
│       ├── schematic/
│       ├── pcb-2d/
│       ├── pcb-3d/
│       ├── inspector/
│       ├── diagnostics/
│       ├── activity/
│       ├── api/
│       ├── workers/
│       └── state/
├── protocol/
│   ├── bridge-v1.schema.json
│   ├── snapshot-v1.schema.json
│   └── fixtures/
├── tests/
│   ├── fixtures/
│   ├── integration/
│   └── visual/
└── docs/
    ├── architecture.md
    ├── bridge-protocol.md
    ├── compatibility.md
    ├── security.md
    └── testing.md
```

The exact crate boundaries may be adjusted after confirming the existing reusable crates and the desired release model. The responsibilities and protocol boundaries must remain.

---

## 21. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| MCP edits exist only in memory | Viewer may show stale file state | Publish immutable in-memory snapshots from MCP session provider |
| KiCad IPC provides no async notifications | Cannot subscribe directly to every editor change | MCP publisher plus filesystem watcher; do not depend on IPC notifications |
| File watcher sees partial/duplicate events | Invalid model or visual flicker | Debounce, stable-file checks, immutable snapshot and atomic promotion |
| KiCad CLI feature differences | Export unavailable on some installs | Runtime capability probing and graceful degradation |
| GLB generation is expensive | Delayed 3D refresh | Async job queue, coalescing, cancellation/stale-result discard |
| S-expression format evolves | Parser gaps or incorrect rendering | Reuse existing parser, version fixtures, preserve source fidelity through KiCad CLI exports |
| Large PCB scene overloads DOM/SVG | Slow interaction | Keep SVG as fidelity export; use PixiJS/WebGL for dense interactive geometry and spatial indexing |
| MCP and viewer versions drift | Protocol incompatibility | Versioned contract, schema fixtures, explicit handshake and compatibility tests |
| Viewer bridge is abused by local web content | Local data exposure | Loopback-only, random credentials, origin checks, strict path validation, no arbitrary file API |
| External 3D model paths escape project | Unintended local file access | Resolve model paths under explicit policy and require local asset approval |
| Viewer and MCP use different model revisions | Misleading selections or overlays | Per-document revisions, snapshot hash and atomic semantic/render promotion |
| Third-party renderer licensing/API instability | Compliance or maintenance burden | Start with own adapters and official CLI exports; evaluate dependencies individually |

---

## 22. Definition of done for the first useful release

The first release is considered useful when all of the following are true:

1. `tamra open <project>` launches the standalone viewer without an MCP client or KiCad GUI.
2. The viewer displays the project's root/hierarchical schematic and PCB in 2D using KiCad-generated SVG exports.
3. Users can switch PCB layers, pan/zoom, inspect basic model properties and navigate schematic sheets.
4. External saved changes are detected and safely refreshed.
5. The MCP server can optionally attach and publish a committed snapshot through the versioned local bridge.
6. At least one representative AI operation that modifies the schematic and one that modifies the PCB updates the visible viewer state without requiring a disk save, where the active provider supports in-memory snapshots.
7. The UI clearly distinguishes `modified-unsaved`, `saved`, `stale`, `updating` and `failed` states.
8. A viewer outage or bridge incompatibility never changes the outcome of a successful MCP operation.
9. The viewer does not modify the source project.
10. The 3D tab appears only when the installed KiCad CLI can generate a valid supported 3D artifact; otherwise the UI explains the missing capability.

---

## 23. Reference documentation

### KiCad official documentation

- KiCad IPC API for add-on developers: https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/
- KiCad IPC API implementation details: https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-kicad-developers/
- KiCad S-expression format: https://dev-docs.kicad.org/en/file-formats/sexpr-intro/
- KiCad 10 CLI documentation: https://docs.kicad.org/10.0/en/cli/cli.html
- KiCad current CLI documentation: https://docs.kicad.org/master/en/cli/cli.html

### Existing ThingsVU implementation to reuse

- thingsvu-tools: https://github.com/bkrajendra/thingsvu-tools
- Architecture: `docs/architecture.md`
- KiCad API compatibility record: `docs/kicad-api-compatibility.md`
- Capability matrix: `docs/capability-matrix.md`
- `kicad-sexpr`: schematic and PCB file parsing
- `kicad-domain`: schematic/board domain types
- `kicad-session`: file, GUI and headless session providers
- `kicad-cli-runner`: safe KiCad CLI discovery and invocation
- `mech-model`: KiCad-independent mechanical model

No external viewer or competing product is a runtime requirement. Product inspiration and acknowledgements may be documented separately from this implementation specification.

## 24. Decisions that must remain invariant

These are architectural constraints, not optional implementation preferences:

1. The viewer is a separate executable and can run without MCP.
2. MCP remains a complete standalone MCP server and does not depend on the viewer.
3. No viewer messages or diagnostics may be written to MCP stdio stdout.
4. The viewer is read-only. In the AI workspace, the agent's tools make the changes, under the access level that the user chose ([ai-workspace-spec.md](ai-workspace-spec.md), section 10).
5. MCP is the authoritative publisher for MCP-applied in-memory changes.
6. The filesystem watcher is a complementary source, not a substitute for MCP events.
7. All parsing and exports use immutable snapshots.
8. All events and snapshots are versioned and revision-aware.
9. KiCad CLI capability is probed at runtime.
10. Render artifacts, semantic model and source files are separate representations.
11. A stale render or diagnostic must never be presented as current.
12. Viewer failures must never fail a committed design operation.
13. Source project files are never modified by the viewer. Tamra itself writes only the starter files of a new project that the user asks for, and never overwrites a file.
14. 2D updates must not wait for 3D generation.
15. The frontend must preserve selection and viewport state across normal design updates.
