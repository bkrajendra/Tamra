# Tamra AI Workspace
## Architecture, Integration Plan and Product Specification

**Status:** Proposed design  
**Target:** Tamra 0.x  
**Primary goal:** Integrate subscription-authenticated coding agents into Tamra so users can prompt, supervise and resume AI work without leaving the KiCad viewer.

---

## 1. Executive Summary

Tamra should grow from a local KiCad project viewer into a focused AI-assisted hardware-design workspace. The existing schematic, PCB, 3D and live-update experience remains the centre of the product. An embedded Agent Chat panel provides the control surface for AI coding agents.

The AI model must not be called through Tamra's own hosted API or require a Tamra-managed API key. Instead, Tamra launches and communicates with provider-supported local CLI/runtime tools that the user has installed and authenticated. The provider owns model access, billing, subscription enforcement and authentication. Tamra owns the UI, local process lifecycle, event normalization, approval UX and KiCad project context.

Recommended initial providers:

1. **Codex:** integrate through the official Codex App Server JSON-RPC protocol. This is the strongest rich-client interface and supports thread lifecycle, streaming events, tool progress and approval interactions.
2. **Claude Code:** integrate through its supported CLI/agent runtime structured streaming interface, preserving the user's existing local login and native session IDs. Prefer the Agent SDK only if its current authentication and license terms support the intended subscription-authenticated local workflow. Do not assume API billing and subscription billing are interchangeable.
3. **Other agents:** add later through provider adapters. Do not build a generic terminal parser as the core abstraction.

Tamra is already a single Rust application with Axum, Tokio, an embedded web frontend, a loopback-only server and an existing viewer bridge. Keep that architecture. Add an `agent` module and provider runtime adapters inside `crates/tamra`; do not introduce a separate Node.js service for the MVP.

## 2. Product Goals

### 2.1 Goals

- Prompt an AI agent from within Tamra.
- Use the user's own provider CLI installation and authentication.
- Support provider subscription access where the provider's local CLI explicitly supports it.
- Stream assistant text, tool activity, file changes, progress and errors to Tamra.
- Create, list, resume and stop provider-native conversations.
- Scope each agent to the currently open KiCad project directory.
- Keep the viewer responsive while an agent edits files.
- Show the resulting schematic, PCB and 3D changes using Tamra's existing refresh pipeline and bridge.
- Provide visible, granular permission/approval controls.
- Preserve a small, local-first application with no mandatory cloud backend or database server.

### 2.2 Non-goals for MVP

- Reimplementing Claude Code, Codex or their model APIs.
- Managing provider subscriptions, credentials or billing.
- Hosting agent execution in Tamra Cloud.
- Building a general-purpose coding IDE, terminal replacement or team collaboration product.
- Automatically merging competing edits from several agents.
- Running arbitrary agents with unrestricted machine access by default.
- Claiming that every provider subscription permits third-party UI integrations.

## 3. Existing Tamra Architecture and Integration Fit

The current repository is a Rust workspace with:

- `crates/tamra`: CLI, Axum local server, rendering orchestration, file watching and bridge handling.
- `crates/tamra-core`: provider-independent project snapshots and browser-facing data structures.
- `crates/tamra-kicad`: KiCad discovery, project parsing and export operations.
- `frontend`: embedded web UI.

The application already uses Tokio process/runtime facilities, Axum, Serde, and a loopback server protected by per-run credentials. It already watches the KiCad project and supports live updates from an external design-tool bridge. These are the right foundations for an embedded agent layer.

### Integration principle

The agent feature is an additional control plane, not a replacement for the existing viewer/data plane:

- **Agent control plane:** prompt, provider session, tool events, approvals, cancellation.
- **Design observation plane:** file watcher, KiCad bridge, render/export pipeline, snapshots.
- **UI:** one workspace combining Agent Chat with the existing Schematic / PCB / 3D views.

Agent output must never be the source of truth for design state. The actual KiCad project files and validated bridge events remain authoritative.

## 4. Key Architecture Decision

### 4.1 Local CLI bridge, not API proxy

Tamra should launch provider processes as child processes on the user's machine. The process inherits or discovers the provider's own supported auth state, and communicates over a structured local protocol.

```text
+--------------------------------------------------------------+
|                         Tamra UI                             |
|                                                              |
|  +---------------------------+  +---------------------------+ |
|  | Agent Chat                |  | KiCad Viewer               | |
|  | - provider/session        |  | - Schematic                | |
|  | - prompts/responses       |  | - PCB                      | |
|  | - tool timeline           |  | - 3D                       | |
|  | - approval cards          |  | - properties / checks      | |
|  +-------------+-------------+  +-------------^-------------+ |
|                | WebSocket/SSE                  |              |
+----------------|--------------------------------|--------------+
                 |                                |
+----------------v--------------------------------|--------------+
|                  Tamra Rust Server              |              |
|                                                  |              |
|  +----------------------+   +--------------------+----------+  |
|  | Agent API            |   | Existing project watcher /     |  |
|  | session manager      |   | bridge / render pipeline       |  |
|  | event journal        |   +--------------------------------+  |
|  | approval manager     |                                        |
|  +----------+-----------+                                        |
|             |                                                    |
|  +----------v-----------------------------------------------+   |
|  | Provider Adapter Registry                                |   |
|  | Codex App Server | Claude Code runtime | Future adapters |   |
|  +----------+-------------------+---------------------------+   |
+-------------|-------------------|--------------------------------+
              |                   |
       codex app-server      claude CLI/runtime
              |                   |
       user's ChatGPT        user's Anthropic
       subscription          account/subscription
```

Tamra does not receive raw provider passwords, cookies, OAuth refresh tokens or API keys. It should not read credential files. It only checks whether the supported provider CLI is installed and whether the CLI reports an authenticated state, where that status command exists.

### 4.2 Provider architecture

Create a small provider contract that exposes common capabilities without flattening provider-specific semantics.

```rust
#[async_trait]
pub trait AgentProvider: Send + Sync {
    fn id(&self) -> ProviderId;
    async fn detect_installation(&self) -> Result<InstallationStatus>;
    async fn detect_auth(&self) -> Result<AuthStatus>;
    async fn capabilities(&self) -> Result<ProviderCapabilities>;
    async fn list_sessions(&self, project: &Path) -> Result<Vec<AgentSession>>;
    async fn start_session(&self, request: StartSession) -> Result<AgentSession>;
    async fn resume_session(&self, request: ResumeSession) -> Result<AgentSession>;
    async fn send_message(&self, request: SendMessage) -> Result<()>;
    async fn interrupt(&self, session_id: &str) -> Result<()>;
    async fn resolve_approval(&self, request: ApprovalDecision) -> Result<()>;
}
```

The exact signatures should follow the existing Rust error, async and serialization conventions. A provider can declare a capability unsupported rather than emulating it.

Suggested modules:

```text
crates/tamra/src/agent/
  mod.rs
  api.rs
  manager.rs
  events.rs
  journal.rs
  approvals.rs
  process.rs
  security.rs
  providers/
    mod.rs
    codex/
      mod.rs
      app_server.rs
      protocol.rs
      auth.rs
    claude/
      mod.rs
      cli.rs
      stream.rs
      auth.rs
```

Do not create a new crate until the module boundary is proven and reuse outside `tamra` is required.

## 5. Provider Integration Strategy

### 5.1 Codex: official App Server

Use `codex app-server --listen stdio://` (or the CLI's default stdio mode, according to the installed version) as a child process. Communicate over newline-delimited JSON-RPC messages on stdin/stdout. Keep stderr separate for diagnostics.

Startup sequence:

1. Resolve the Codex executable without invoking a shell.
2. Run a harmless version/capability check.
3. Start the App Server with `cwd` set to the canonical project directory.
4. Send one `initialize` request with Tamra client metadata.
5. Send the `initialized` notification.
6. Start a new thread with a safe sandbox and approval configuration, or resume a saved thread ID.
7. Subscribe to the server's event stream.
8. Send user prompts with `turn/start`.
9. Route streamed events into Tamra's normalized event model.
10. Route server-originated approval requests into the UI, and reply only after explicit user action.

Relevant protocol methods include `initialize`, `thread/start`, `thread/resume`, `thread/fork`, `turn/start`, `turn/steer`, `turn/interrupt`, thread/history reads and server request resolution. Use the App Server's schema generated by the installed Codex version where possible. The protocol is version-sensitive; do not hard-code assumptions across CLI upgrades.

Codex supports ChatGPT sign-in for subscription access as well as API-key authentication for usage-based access. Tamra must detect/report the configured mode but must not switch the user to API billing silently.

### 5.2 Claude Code: supported structured runtime

Use the supported Claude Code CLI/Agent SDK integration point with the user's local authentication. For the first implementation, prefer a process boundary using structured JSON streaming if that is the officially supported and stable interface in the installed CLI version. Avoid parsing human-readable terminal output.

Implementation requirements:

- Discover `claude` executable using platform-aware PATH resolution.
- Check version and auth status using documented commands.
- Start the agent with `current_dir` equal to the canonical Tamra project directory.
- Request machine-readable streaming events; parse each event incrementally.
- Persist the provider-native session ID returned by the runtime.
- Resume the exact provider session rather than synthesizing conversation history.
- Map tool-use and permission prompts to normalized Tamra event types.
- Provide cancellation by signaling the process/runtime using its supported mechanism.
- Preserve stderr for troubleshooting, but never render secrets or environment dumps.

Do not assume that an SDK call billed through an API key is equivalent to a Claude subscription. Confirm the currently supported subscription-authenticated local workflow and relevant terms before publishing this provider integration.

### 5.3 Other providers

Potential future adapters include Cursor CLI and OpenCode where the local installation exposes a documented structured runtime. Use the same provider contract but add each only after checking:

- subscription sign-in availability;
- supported automation/headless mode;
- session resume and history behavior;
- streaming event format;
- approval and cancellation support;
- third-party embedding/redistribution terms.

A provider is not considered supported merely because its CLI accepts a prompt in a terminal.

## 6. Authentication and Subscription Model

### User experience

In Settings > AI Providers, show each supported provider with:

- installed / not installed;
- version;
- authenticated / not authenticated / unknown;
- detected auth mode if reported reliably;
- provider-specific setup and login instructions;
- a button to launch the provider's official login flow when safe and supported.

Tamra should not present a fake OAuth flow or collect provider credentials.

### Authentication rules

1. Provider login remains the responsibility of the provider's CLI.
2. Tamra invokes only documented login/status commands.
3. Authentication files stay in provider-owned locations and are never copied into Tamra storage.
4. Do not store API keys, OAuth tokens, cookies or secrets in Tamra config, database, logs or browser storage.
5. Do not expose provider processes to remote browsers. The server remains loopback-only by default.
6. A user may be signed in through API-key mode. Tamra must label this accurately and never imply subscription billing.
7. If a provider changes its supported auth behavior, show a clear unsupported/auth-required state instead of attempting credential scraping.

## 7. Project and Session Model

### Workspace association

Every agent session is scoped to a Tamra project:

- canonical project root;
- stable project fingerprint (path + project identity; avoid including private file contents);
- provider ID;
- provider-native session/thread ID;
- Tamra session UUID;
- creation and last activity timestamps;
- last known status;
- optional display title.

Do not permit a provider session associated with one project to be resumed with another project's directory without an explicit fork/rebind flow and a warning.

### Session lifecycle

```text
DISCOVERED -> STARTING -> IDLE -> RUNNING -> COMPLETED
                                  |   |
                                  |   +-> WAITING_APPROVAL -> RUNNING
                                  |
                                  +-> INTERRUPTING -> INTERRUPTED
                                  |
                                  +-> FAILED
```

A session can be resumed after completion or interruption if the provider supports it. A provider thread is not deleted when a Tamra UI tab is closed.

### Persistence

MVP should avoid adding a mandatory database. Store Tamra metadata under the platform's user state directory, with private file permissions:

- `agent/sessions.json` or SQLite if concurrency/query needs justify it;
- append-only per-session event journal (bounded/rotated);
- provider-native IDs only, no credential material.

The provider's own conversation history remains canonical. Tamra stores only enough metadata to list and restore sessions and reconstruct recent UI state. Use atomic writes and schema versions. Do not persist hidden chain-of-thought or provider-internal reasoning that the provider does not expose for display.

## 8. Normalized Event Contract

Provider events need a stable Tamra envelope. Retain the raw provider event only in short-lived diagnostics when useful, not as a permanent public API contract.

```json
{
  "protocol": "tamra.agent.events/v1",
  "eventId": "uuid",
  "sessionId": "uuid",
  "sequence": 42,
  "timestamp": "2026-12-25T00:00:00Z",
  "type": "assistant.delta",
  "provider": "codex",
  "payload": {
    "messageId": "msg-123",
    "text": "I will inspect the board constraints..."
  }
}
```

Initial normalized types:

- `session.created`, `session.status`, `session.completed`, `session.failed`;
- `turn.started`, `turn.completed`, `turn.failed`, `turn.interrupted`;
- `assistant.message.started`, `assistant.delta`, `assistant.message.completed`;
- `reasoning.summary` only when the provider explicitly supplies a user-visible summary;
- `tool.started`, `tool.progress`, `tool.completed`, `tool.failed`;
- `file.changed`;
- `approval.required`, `approval.resolved`, `approval.expired`;
- `usage.updated` only when a provider reports it and the value is not misleading;
- `provider.warning`, `provider.error`.

Every event has monotonic per-session sequence numbers. The frontend can reconnect with `lastEventId` / `lastSequence` and replay journaled events. If a gap cannot be replayed, the API sends a `session.resync_required` event and the UI fetches a session snapshot.

## 9. HTTP and Streaming API

Reuse Tamra's existing Axum server, loopback binding and per-run browser credential. Add the following routes under `/api/agent/v1`.

| Method | Path | Purpose |
|---|---|---|
| GET | `/providers` | List provider installation/auth/capability status |
| POST | `/providers/{id}/login` | Start provider login only when documented/supported |
| GET | `/sessions?project=current` | List Tamra sessions for current project |
| POST | `/sessions` | Start a new provider session |
| GET | `/sessions/{id}` | Fetch session metadata and current state |
| POST | `/sessions/{id}/resume` | Resume a provider-native session |
| POST | `/sessions/{id}/messages` | Submit a prompt |
| POST | `/sessions/{id}/interrupt` | Interrupt current turn |
| POST | `/sessions/{id}/approvals/{approvalId}` | Accept/decline an approval |
| GET | `/sessions/{id}/events` | Stream events using SSE or WebSocket |
| GET | `/sessions/{id}/history` | Fetch normalized recent conversation/history |

Use SSE for the initial read-only event stream if reconnect/replay is sufficient. Use WebSocket if bidirectional provider events/approval interactions make the current server implementation simpler. The prompt and approval endpoints can remain ordinary authenticated HTTP POSTs even when events use SSE.

All request bodies must be size-limited. Validate project paths server-side. Use the same origin/referrer protections as the existing local UI API. Never accept arbitrary executable paths or environment variable maps from browser requests.

### Example: start session

```json
{
  "provider": "codex",
  "projectId": "current",
  "model": "provider-default",
  "permissionProfile": "workspace-review",
  "title": "Power supply redesign"
}
```

### Example: submit prompt

```json
{
  "clientMessageId": "uuid",
  "text": "Review the power input section and add reverse-polarity protection. Keep the existing connector pinout. Explain the proposed changes before applying them."
}
```

## 10. Permissions and Safety UX

The agent can run commands and modify files. This is a critical security boundary.

### Default profile: Review first

- Project directory is the agent's working directory.
- Read-only project inspection is allowed.
- File writes require provider-native approval where available.
- Shell commands and external network access require approval where provider controls allow.
- No access to parent directories or arbitrary home-directory data unless explicitly approved.
- Do not automatically use dangerous/bypass permission modes.

### Additional profiles

- **Workspace edit:** allow project-contained writes under provider-native workspace sandboxing; prompt for risky shell/network actions.
- **Full access:** explicit user opt-in for unrestricted provider permissions. Always show persistent warning and make this a deliberate, reversible setting.

Do not implement a fake security sandbox in Tamra by merely checking path strings. Use provider-native sandboxing and OS controls. Provider permissions are authoritative; Tamra's UI may be stricter but must never silently broaden them.

### Approval card

Display:

- operation/tool name;
- command or operation summary;
- target paths;
- risk classification;
- provider's requested permission scope;
- Approve once / Deny / Cancel where supported.

No approvals by default for destructive actions. Time out pending approval requests and reject safely if the UI disconnects or the process exits. Never auto-approve based on a generic preference.

## 11. UI/UX Specification

### Workspace arrangement

Keep the current minimal Tamra layout. Do not add persistent top-level menus that consume the drawing area. Agent Chat should be a dockable/resizable side panel or bottom panel, with a compact collapsed state.

Recommended default desktop layout:

```text
+------------------------------------------------------------------+
| Project title        [Schematic] [PCB] [3D]       Agent status   |
+---------------------------------------------+--------------------+
|                                             | Agent Chat         |
|                                             | Provider / Session |
|              Active design view             |                    |
|                                             | Prompt / response  |
|                                             | Tool activity      |
|                                             | Approval cards     |
|                                             |                    |
+---------------------------------------------+--------------------+
| Design status / file changes / KiCad checks | [Prompt composer]  |
+---------------------------------------------+--------------------+
```

The panel may collapse to a narrow strip. User resizing should persist for the current installation. On small screens, switch to a tab or drawer rather than overlaying critical controls permanently.

### Chat transcript

Support:

- user messages;
- assistant responses with incremental streaming;
- collapsible tool activity cards;
- command output with bounded display and expandable details;
- file-change summaries;
- approval prompts;
- provider/session status;
- retry/resume affordances;
- markdown, code blocks and copy actions.

Do not show raw terminal escape sequences. Render untrusted agent output as text/Markdown with sanitization. Tool output should be visually distinct from assistant prose.

### Prompt composer

- multi-line input;
- Enter to send, Shift+Enter for newline;
- Stop button while a turn is running;
- provider and model/session selector in compact controls;
- attach selected design context action;
- disabled/clear status when provider isn't installed or authenticated.

Prompt context may include the open project name, selected sheet/PCB object, current view, relevant ERC/DRC findings and selected file references. Context injection must be explicit and inspectable, not an invisible dump of the complete project.

### Design-aware integration

Add quick context actions:

- Ask about selected component/net/footprint;
- Explain selected ERC/DRC finding;
- Review current schematic;
- Review current PCB layout;
- Inspect 3D clearance/placement visually only where the underlying data supports it;
- Summarize files changed in the active agent turn.

These actions create prompt templates and attach selected project metadata. The model still performs the analysis using the project files and tools available to its CLI.

### Live design feedback

When the agent modifies a KiCad project:

1. The existing file watcher observes saved changes.
2. The existing KiCad render pipeline refreshes changed documents/layers.
3. If `kicad-ai-mcp` publishes unsaved state, the existing bridge remains authoritative for that unsaved state.
4. Agent Chat can display a file-change event and link to affected design view.
5. Do not force a full viewer reload; preserve current selection, zoom and panel state.

Tamra's agent runtime must not intercept or rewrite KiCad file writes. It observes activity; existing viewer/watch mechanisms update the visual model.

## 12. Process Management

- Use Tokio `Command` and direct argument arrays; never spawn a shell with concatenated user prompt text.
- Set child process working directory to the canonical project directory.
- Explicitly construct a minimal environment. Preserve only the PATH/home/system variables and provider-required variables; do not log them.
- stdout is protocol-only for structured providers; stderr is diagnostic-only.
- Bound stdout/stderr line and event sizes.
- Avoid unbounded buffering; apply backpressure or bounded channels.
- Keep one managed runtime per live provider session unless the provider protocol supports safe multiplexing.
- Handle process exit, broken pipes, server restarts, EOF, malformed JSON, unknown event kinds and provider version drift.
- Implement graceful shutdown and child termination on Tamra exit. Do not leave orphan processes.
- A frontend disconnect must not automatically kill a running agent session.
- Keep an explicit Stop action in Tamra.

## 13. Security Requirements

1. Bind the server to loopback only by default.
2. Continue using the existing unpredictable per-run browser credential.
3. Require authorization for every agent endpoint and stream.
4. Reject cross-origin requests and validate Origin/Host as appropriate.
5. Do not expose provider process stdin/stdout as arbitrary terminal access.
6. Do not expose arbitrary process spawning in the API.
7. Treat agent responses, file names, shell output and markdown as untrusted input.
8. Protect state directory files with user-only permissions where supported.
9. Never log prompts by default in diagnostic logs; session journal is opt-in/clearly documented.
10. Never store auth secrets or API keys.
11. Prevent path traversal when reading/displaying agent file changes.
12. Require approval for high-risk operations and use provider-native permission gates.
13. Limit concurrent processes, event rate, message size, history size and transcript retention.
14. On provider disconnect, fail closed for pending approvals.
15. Do not allow a remote browser or arbitrary website to submit prompts to the local agent runtime.

## 14. Error Handling and Diagnostics

Normalize errors with a stable code and user-actionable message:

- `provider_not_installed`;
- `provider_version_unsupported`;
- `provider_not_authenticated`;
- `provider_auth_mode_unknown`;
- `provider_start_failed`;
- `provider_protocol_error`;
- `session_not_found`;
- `session_project_mismatch`;
- `turn_already_running`;
- `approval_expired`;
- `permission_denied`;
- `process_exited`;
- `event_stream_lost`.

Provide a diagnostics view containing provider binary path (not credentials), CLI version, auth status/mode when available, protocol version, process status, last error and relevant log location. Add a copy-diagnostics action that redacts home-directory usernames where practical and excludes environment variables, tokens and prompt contents.

## 15. Testing Strategy

### Unit tests

- provider event normalization;
- JSONL framing and partial-line parsing;
- JSON-RPC request correlation;
- provider capability detection;
- session state transitions;
- event sequencing, replay and resync;
- approval timeout and disconnect behavior;
- path canonicalization and workspace boundary checks;
- redaction and log filtering.

### Integration tests with fake providers

Build deterministic fake child processes that emit fixture protocol streams. Validate:

- startup handshake;
- streaming deltas;
- tool progress and completion;
- approval request and response;
- interruption;
- process exit/error;
- malformed/oversized events;
- disconnect and reconnect replay;
- resume using a persisted provider-native ID.

No real provider subscription is needed in CI.

### Manual provider tests

With user-installed provider CLIs and valid user accounts:

- sign-in status detection;
- new chat and follow-up prompt;
- session resume after Tamra restart;
- tool approval flow;
- stop/cancel behavior;
- live schematic and PCB edits in a disposable project copy;
- provider update/version mismatch behavior.

### Hardware design regression

Use a copy of the existing Tamra live test project. Prompt an agent to perform one small, deterministic edit to a schematic and one to a PCB. Validate file change detection, rendering refresh, selection preservation, and KiCad ERC/DRC status. Never run tests that can edit the developer's real project.

## 16. Phased Implementation Roadmap

### Phase 0: Technical spikes and compatibility gate

- Verify Codex App Server with stdio on supported OSes.
- Verify user ChatGPT subscription login is reused by the local Codex process.
- Verify session start/resume, streamed assistant deltas, tool events and approvals.
- Verify Claude Code supported structured stream mode and the subscription-authenticated workflow.
- Check current provider terms for third-party local UI integrations.
- Record minimum supported CLI versions and provider-specific limitations.

**Exit criteria:** one Codex and one Claude test program can start, stream, resume and stop sessions using user-managed auth, without API keys entered into Tamra.

### Phase 1: Agent runtime foundation

- Add provider contract and registry.
- Add process supervisor and line-oriented protocol reader.
- Add normalized event envelope and bounded journal.
- Add API routes and authenticated event stream.
- Add fake provider integration tests.
- Add provider discovery/version/auth status.

**Exit criteria:** fake provider can complete a full simulated conversation and approval cycle inside Tamra.

### Phase 2: Codex integration

- Implement Codex App Server stdio client.
- Implement initialize handshake and request correlation.
- Implement thread start/resume/list and turn start/interrupt.
- Normalize message deltas, tool events and approval requests.
- Add Codex auth detection and diagnostics.

**Exit criteria:** complete subscription-backed Codex interaction inside Tamra with no Codex TUI required.

### Phase 3: Agent Chat UI

- Add resizable Agent Chat panel.
- Add provider/session selector.
- Add transcript and streaming renderer.
- Add tool activity timeline and approval cards.
- Add prompt composer, stop, resume and reconnect.
- Add compact provider setup state.

**Exit criteria:** end-to-end interactive Codex flow within the Tamra interface.

### Phase 4: Claude Code integration

- Implement provider adapter using the verified supported structured runtime.
- Map Claude session IDs and stream events.
- Add resume/history and permission decisions.
- Add CLI version compatibility handling.

**Exit criteria:** Claude session can be used from the same UI without duplicating its auth or session store.

### Phase 5: Design-aware agent workflow

- Add selected object and design finding context actions.
- Link tool/file changes to schematic and PCB view updates.
- Add optional prompt context preview.
- Add agent turn summary with changed KiCad files.
- Test with `kicad-ai-mcp` and file-watch-only workflows.

**Exit criteria:** an agent can be prompted in Tamra, modify project files, and the corresponding design view updates without switching applications.

### Phase 6: Hardening and expansion

- OS-specific process and auth testing.
- Session recovery after crash/restart.
- Provider protocol version matrix.
- Resource limits and diagnostics redaction.
- Optional Cursor/OpenCode adapters after compatibility review.

## 17. Acceptance Criteria

The feature is complete for its first public release when:

- Tamra detects supported local provider CLIs and reports their status accurately.
- Users can continue using provider subscription authentication supported by the CLI, without entering API keys in Tamra.
- Tamra can start a new session and resume a previous session for the active project.
- Assistant text streams incrementally with no need to open the provider's own UI.
- Tool activity, file changes, errors and approval requests are visible.
- User can approve/deny supported operations and interrupt a running turn.
- Process and event-stream failures do not crash the viewer.
- Tamra restarts without losing the ability to resume supported sessions.
- Agent changes trigger the existing KiCad refresh mechanism.
- Provider credentials remain outside Tamra's storage and logs.
- All agent endpoints remain protected by Tamra's local authorization model.
- Automated fake-provider tests cover lifecycle, event replay, approvals and failures.

## 18. Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Provider protocol changes | Integration breaks after CLI update | Version probes, compatibility adapters, protocol fixtures and clear unsupported state |
| Subscription terms change | Subscription-backed integration may no longer be allowed | Use provider-supported local clients only; review terms before releases; no credential scraping |
| CLI auth state isn't detectable | UI may show incorrect status | Report `unknown`; let provider process return authoritative auth errors |
| Dangerous agent commands | Project or host damage | Conservative provider sandbox, explicit approval, no bypass default |
| Large/rapid event streams | UI and memory pressure | Bounded channels, coalescing deltas, event size limits |
| Agent and user edit same file | Lost update or invalid KiCad content | Warn on concurrent file activity; rely on existing file validation and retain last good drawing |
| App exits while agent runs | Orphan process | Child supervision and shutdown handling; explicit behavior documented |
| Provider history is private/native format | Incomplete session list | Store provider IDs and lightweight metadata; let provider own history |

## 19. Licensing and Dependency Strategy

Tamra is GPL-3.0-or-later. Do not copy source code from the reference UI project into Tamra without a license compatibility review. Its current upstream repository is AGPL-3.0-or-later, which has different obligations, especially for network use. Use it as an architectural reference only, unless legal review explicitly approves code reuse.

Prefer provider protocols and independently written Rust adapters. Check each provider's CLI distribution terms and any SDK package terms before shipping dependencies. Do not bundle provider CLIs; detect user-installed executables and link to official installation instructions.

## 20. Recommended MVP Scope

For a practical first release:

- Rust agent runtime module inside the current binary;
- Codex App Server integration first;
- Claude Code second after the supported structured auth/session flow is verified;
- Agent Chat as a resizable side panel;
- provider-native session IDs and resume;
- normalized events and approval UI;
- no database service;
- no remote server mode;
- no automatic unrestricted permissions;
- no API key storage or billing abstraction.

This delivers the main product value while preserving Tamra's single-binary, local-first design.

## 21. Upstream References for Engineering Validation

The following were consulted for the architecture and must be rechecked against the exact CLI versions supported by each Tamra release:

- Tamra repository and current architecture: https://github.com/bkrajendra/Tamra
- Reference local agent UI: https://github.com/siteboon/claudecodeui
- Codex App Server documentation: https://learn.chatgpt.com/docs/app-server
- Codex authentication documentation: https://learn.chatgpt.com/docs/auth?surface=cli
- Codex App Server source/protocol: https://github.com/openai/codex/tree/main/codex-rs/app-server

---

## Final Recommendation

Proceed with a native Rust agent-runtime module in Tamra. Use Codex App Server as the first provider integration because it provides a first-party rich-client protocol with session lifecycle, streaming events and approval support. Add Claude Code using its supported structured runtime and local subscription authentication after validating the exact current CLI behavior and terms.

Do not build Tamra around a generic PTY/terminal scraper, and do not make Tamra an API proxy. The durable value is the unified EDA workspace: the agent conversation, its activity and the live KiCad design all visible together, while each provider remains responsible for its own authentication and model access.
