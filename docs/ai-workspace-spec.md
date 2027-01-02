# Tamra AI Workspace

**Status:** built, as described here
**Target:** Tamra 0.2.0
**Goal:** Tamra becomes a standalone AI editor for KiCad. A user starts with a new project and a prompt, and ends with a checked schematic, a checked board and its manufacturing files, without leaving Tamra.

The viewer itself is described in [spec.md](spec.md) and the live connection to design tools in [bridge.md](bridge.md). Where this document and spec.md differ about writing to a project, section 10.1 here is the rule.

---

## 1. Summary

Tamra gets a chat panel beside the schematic, PCB and 3D views. The user types there. Tamra runs a coding agent that is already installed on the user's machine, such as Claude Code or Codex, and shows its answers, its tool calls and its questions.

- **The agent program owns** the model, the account, the billing and the conversation history.
- **Tamra owns** the interface, the process, the approvals, the project context and the stages of the design flow.
- **`kicad-ai-mcp` owns** every change to the design. The agent never edits KiCad files as text.

Claude Code is the first provider and Codex the second. Both ship in 0.2.0. Codex also proves that a provider can be added without changing anything outside its own folder.

It all lives in one Rust module, `agent`, inside `crates/tamra`. There is no Node.js service, no database and no cloud backend.

## 2. Goals

### 2.1 Goals

- Start a new project in Tamra from a name, a folder and a prompt.
- Work on an existing project the same way, from any stage.
- Use the agent program that the user installed and signed in to.
- Stream text, tool activity, changes, usage and errors.
- Start, list, resume, stop and delete conversations.
- Show the plan of every design change and wait for the user before it is applied, by default.
- Show the results through the existing live updates, with zoom and selection kept.
- Make a new provider one folder, one line in a registry and a passing test kit.

### 2.2 Not in 0.2.0

- Calling a model directly, or storing API keys. Section 6.4 keeps room for both.
- Enclosures and firmware. "Product" means a checked schematic and board with manufacturing files.
- Several agents that change one project at once. Since 0.3.0 one reviewer may work on a copy while no turn runs (section 10.2).
- A mode without approvals for shell commands, or with unrestricted access.
- Remote use. Tamra stays on the user's own machine.
- A general code editor or terminal.

## 3. How it fits the existing Tamra

| Part | Today | Change |
| --- | --- | --- |
| `host.rs` | One open project. Opening another ends the work of the first | Ask first while a turn runs, then stop the turn |
| `app.rs` | The background program ends 10 minutes after its last page closes | A running turn or a waiting approval counts as use |
| `server.rs`, update and quit | Wait only for tool installations | Refuse an update, and ask before quitting, while a turn runs |
| Opening a project | Refuses a folder with no schematic and no board | "New project" makes the starter files first |
| `/api/v1/updates` | One event stream for each page | Also carries the state of the conversation. The conversation itself has its own stream |
| `tools.rs`, Settings | Finds Claude Code and lists tools | Lists providers with their state |
| `fetch::command` | The only way to start a program. Clippy refuses `tokio::process::Command::new`, which would open console windows on Windows | Also starts the agents |
| Right side of the page | Details, Checks and Activity | Stays. Chat gets a column of its own |

Two things stay separate:

- **Control:** prompts, approvals, stopping. This is new.
- **Observation:** file watcher, bridge, drawings, checks. This stays as it is.

What an agent says is never the state of the design. The project files, the bridge events and KiCad's own checks are.

```mermaid
flowchart LR
  UI[Chat panel] -->|POST| API["/api/v1/agent"]
  API --> M[Manager: turns, approvals, stored events]
  M -->|event stream| UI
  M <--> A[Provider adapter]
  A <-->|stdin, stdout| P[Claude Code or Codex]
  P <-->|MCP| K[kicad-ai-mcp]
  K --> F[Project files]
  K -->|bridge, unsaved changes| V[Viewer]
  F -->|watcher, saved changes| V
```

## 4. Provider design

### 4.1 Rules

- An adapter starts one program and translates its messages. It holds no interface code, no storage and no approval rules.
- An adapter uses the program's documented, structured protocol. Tamra never reads terminal output meant for people.
- A provider that lacks a capability says so. Tamra does not imitate it.
- Unknown messages are logged by type and skipped. They never end a conversation.

### 4.2 Contract

```rust
pub trait Provider: Send + Sync {
    fn info(&self) -> &'static Info; // id, name, install help, sign-in command
    fn detect(&self) -> BoxFuture<'_, Detected>; // program, version, account
    fn sign_in(&self) -> Option<(PathBuf, &'static [&'static str])>; // program and arguments
    fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, String>>; // id, name, one line about it
    fn open(&self, start: Start) -> BoxFuture<'_, Result<Session, String>>;
}

pub struct Start {
    pub dir: PathBuf,
    pub resume: Option<NativeId>,
    pub model: Option<String>,
    pub access: Access, // Look, Ask or Edit
    pub instructions: &'static str,
    pub servers: Vec<McpServer>, // kicad-ai-mcp and pcbparts
    pub key: Option<Secret>, // always None in 0.2.0
}

// Ends when `commands` is dropped, and closes `events` once the program is gone.
pub struct Session {
    pub can: Capabilities, // resume, steer, images, usage
    pub commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

pub enum Command {
    Prompt(Prompt),
    Answer { request: RequestId, answer: Answer },
    Model(String), // From the next turn on
    Interrupt,
}
```

A field is added to the code with the step that first uses it. The channels are bounded. `BoxFuture` is used because a plain `async fn` in a trait cannot be kept in a registry. Names may still change to follow the code around them.

### 4.3 Modules

```text
crates/tamra/src/agent/
  mod.rs        registry
  api.rs        routes
  manager.rs    turns, approvals, limits
  store.rs      conversations and their events on disk
  process.rs    start, stop, line reader
  policy.rs     which tool asks at which access level
  guide/        markdown given to every provider
  providers/
    fake/       for tests, and the template for new ones
    claude/
    codex/
```

### 4.4 Adding a provider

`docs/providers.md` will hold these steps:

1. Copy `providers/fake/` and fill in `Info`.
2. Translate the program's messages to `Event`, and `Command` to its messages.
3. Record a real conversation as a fixture, without private content.
4. Run the shared test kit: start, stream, approve, deny, interrupt, resume, crash, broken line, oversized line.
5. Add one line to the registry, and the tested versions to the table in that document.

Before a provider is offered, its terms must allow this use.

The Agent Client Protocol (ACP) is the likely third adapter, after 0.2.0. Several agents start in that mode themselves, so one adapter could serve them all.

## 5. The providers

| | Claude Code | Codex |
| --- | --- | --- |
| Starts | `claude -p` with `stream-json` in both directions | `codex app-server` over stdio |
| Approvals | `can_use_tool` requests | `requestApproval` requests for files and commands, `mcpServer/elicitation/request` for MCP tools |
| Interrupt | `interrupt` request | `turn/interrupt` |
| Resume | `--resume <id>` | `thread/resume` |
| Account | `claude auth status`, then the key source that the session reports | `account/read` |
| Sign in | `claude auth login` | `codex login` |

### 5.1 Claude Code

- Tamra runs the program that the user installed, unmodified. It does not use the Agent SDK, which needs Node.js or Python and starts the same program.
- It starts closed: `--setting-sources user` and `--strict-mcp-config`, with only the servers that Tamra names. Without these, `claude -p` runs hooks from the project folder's `.claude/settings.json` without a question, so a downloaded KiCad project could run code.
- The user's own settings still load, because sign-in and proxies can depend on them. They may allow tools without asking. Tamra therefore passes `--settings` with `ask` rules for every tool that the agent gets, also those that read, and for its MCP servers. Such a rule wins over the user's `allow`, which `tests/live/claude.mjs` checks for a file write, the shell, a read outside the project and an MCP tool.
- `--tools` names the tools it gets: only those that read for "Look", with the one that looks up the descriptions of other tools, and the shell, file writes and the web for "Ask". Those that go on after a turn, such as agents in the background, are left out. So is the tool that asks the user questions, until Tamra can show them. The agent asks in its answer instead.
- Without rules, Claude Code asks for every tool of `kicad-ai-mcp`, also those that only read. Tamra answers by its access table, as for Codex.
- A program started from the Dock or a desktop icon does not get the user's full search path. `fetch::command` already adds `~/.local/bin`, where Claude Code was found on the Mac.
- Approvals come over `--permission-prompt-tool stdio`. The command reference describes that flag with an MCP tool as its value. If `stdio` goes away, Tamra offers such a tool itself.

### 5.2 Codex

- The program's own help still calls `app-server` experimental. Tamra checks the version at every start.
- A conversation starts with the approval policy `untrusted`, the reviewer `user` and a read-only sandbox. Then Codex asks before every command, also before one that only reads, and says which files that reads. For a command that lists or searches it names only the last part of one folder, so `ls /home/me/docs` looks like `docs` in the project. Tamra looks for the places in the command itself, and asks if it cannot tell them for sure. With `on-request` it reads anywhere without asking, and with `workspace-write` it also writes inside the folder. Tamra checks the policy, reviewer and sandbox in the answer and does not go on if they differ, because an organisation can demand others.
- An allowed command first runs in the sandbox. If it fails there, Codex asks once more. Tamra answers that itself if the user had allowed the command, and asks if it had only passed as reading.
- The sandbox does not cover `kicad-ai-mcp`, which is a process of its own. Codex asks before each of its tools, also those that only read. Tamra answers by its own access table (section 10.2) and shows the user only what needs a decision. It never picks the "session" or "always" answers that Codex offers.
- The servers in the user's own configuration are switched off for the conversation, each by its name. Tamra's own get the prefix `tamra-`, so that no setting for a server of the same name allows their tools without asking. Hooks, plugins, apps, other agents, web search and the project's `AGENTS.md` are off too. So are skills, those of the project, of the user and of Codex itself: the list of them is left out, and each one that Codex finds is switched off by its path, because `$name` in a message brings in a skill that is not listed. Codex does not load a project's own settings until the user trusts the project.
- Rules in the user's folder `.codex/rules` let commands run without asking, and `app-server` has no switch for them. A click on "always" in Codex makes such a rule. Tamra says so at the start of each conversation in which there are some.
- Codex cannot make a folder in its sandbox, and then does not write an allowed file. So Tamra makes the folder when the user allows the file.
- Codex lets a command go on after its turn, also after a stop. Tamra ends such commands after every turn with `thread/backgroundTerminals/clean`, which needs the experimental part of the protocol.
- Codex tells the model that its sandbox is read-only, and a model may then not try to write at all. Tamra adds a paragraph to the guide that says how writing works.
- A refusal has no room for a reason, so Tamra sends it to the running turn with `turn/steer`.
- `codex` may not be on the search path. The Codex desktop app carries a copy, so Tamra looks there too. On Windows it is a store package whose folder changes with each version, so Tamra asks Windows for it. On macOS it is expected at `/Applications/Codex.app/Contents/Resources/codex`, which was not checked on a Mac yet.
- Codex tells the tokens of each call, but no price and no time.

### 5.3 Versions

A version that was not tested still runs, with a notice. Claude Code changes every few days, so the notice comes only outside the range that the adapter was made for, now 2.1.337 up to 2.2, and for Codex 0.180 up to 0.190. Recorded conversations in the tests show what changed when a provider breaks.

## 6. Accounts

### 6.1 First-time setup

Settings, and the chat while no provider is ready, show one card for each provider. So does the first-run screen.

1. **Find.** Not installed, signed out or ready, with the version. A missing program gets a link to its official installation page.
2. **Sign in.** The button opens a separate terminal window that runs the provider's own sign-in command. The rest happens between the user, that program and the provider's website.
3. **Check.** Tamra asks the program again when the user returns to the page or presses "Check again".
4. **Activate.** A ready provider can be chosen for a new conversation, in the menu with the models. The one used last comes first. A conversation stays with its provider.

If the state cannot be read, the card says "unknown" and lets the user try. The Claude Desktop app has a sign-in of its own that the command-line program does not share, so the card for Claude says that.

### 6.2 Rules

1. Tamra never sees a password, sign-in link, code, cookie or token, and never reads a provider's credential file.
2. Tamra has no sign-in page of its own and does not embed a provider's.
3. The panel shows which kind of account a conversation uses. An `ANTHROPIC_API_KEY` in the environment can move the user from their plan to paid API use, and the panel must make that visible.
4. Nothing about an account is logged, stored or sent anywhere.

### 6.3 Terms

Anthropic [does not permit](https://code.claude.com/docs/en/legal-and-compliance) other developers to offer Claude.ai login in their applications or to route requests through plan credentials for their users. It does let a user sign in to the unmodified Claude Code. Tamra therefore only starts that program. The terms do not mention a button that opens the program's own sign-in, so calling it allowed is our reading. If Anthropic objects, the button becomes a line of text with the command.

The same page has conditions for products that run Claude Code: agree to Anthropic's Commercial Terms, leave the program as published, restrict none of its ways to sign in, and do not pay for, resell or stand between the user and their use. Tamra does the technical part. Whether the terms have to be accepted formally for a free program that starts the user's own installation is not settled.

OpenAI [describes](https://developers.openai.com/siwc/token-sharing-open-source) the use of a ChatGPT plan for open-source and locally hosted apps, and has a form for paid or remotely hosted ones. Tamra does not use that sign-in. It starts the user's own Codex.

Both pages were read again on 2 January 2027.

Check the terms of each provider again before every release. Tamra names a provider in plain text and does not use its logo without permission.

### 6.4 API keys later

- **A key for the same program:** kept in the system's credential store and given to that child process only. `Start.key` is the place for it.
- **Calling a model directly:** this needs an agent loop, tools and context handling inside Tamra. It is a separate milestone.

## 7. Conversations

### 7.1 What is kept

A conversation belongs to one project and one provider. Tamra keeps its own id, the provider's id, the project's canonical folder, the title, the access level, and the times of creation and last use.

It is resumed only in the same folder. If the folder moved, Tamra says so and offers a new conversation.

There can be many stored conversations, and one running for each open project. Opening another project during a turn asks first, then stops the turn.

### 7.2 States

```text
Conversation:  starting -> ready -> working -> ready ... -> ended
                                     |   ^
                                     v   |
                                    waiting   (for an approval or an answer)
Turn result:   done | interrupted | failed
```

An ended conversation can be resumed if the provider can.

### 7.3 Storage

- In Tamra's state folder, never in the project, readable by the user only.
- Two files for each conversation: a small one that says what it is, and an append-only one with its events. No database.
- Always on, because a reloaded page needs it. Limited in size, and the oldest events go first.
- "Delete" removes Tamra's copy. The provider keeps its own history, and Tamra says so.
- Files carry a version and are replaced atomically.
- The provider's history is the real one. A conversation that Tamra started can be continued in the provider's own program by its id.

## 8. Events

```json
{
  "sequence": 42,
  "time": 1798416000000,
  "type": "text",
  "data": { "message": "m-7", "text": "I will check the input stage first." }
}
```

| Type | Meaning |
| --- | --- |
| `started` | The program runs. Holds the provider's id, model and kind of account |
| `prompt` | What the user asked, with the page's id for it |
| `text` | A piece of an answer |
| `tool-started`, `tool-finished` | One tool call, with a short summary and a bounded result |
| `approval-wanted`, `approval-withdrawn`, `approval-settled` | See section 10. The first holds the plan that the tool would carry out, if there is one, and the reason if there is no way back |
| `skills` | What Tamra put before the prompt about [skills](skill-system-spec.md), word for word, with the reason, file and digest of each. It comes after `prompt`, and only if there is something new |
| `compacted` | The program made the conversation shorter by itself |
| `changed` | The turn changed files of the design: their names, the entry in the project's history, and what going back would not bring back. It comes before `turn-finished` |
| `went-back` | The user went back to before turns of this conversation, or took that back, and how many turns that was |
| `question` | The agent asks the user something with choices. Not built yet |
| `turn-finished` | Done, interrupted or failed, with the reason |
| `findings` | After a review: what it found, with severity, places, evidence and a way to check, what it did not look at, and what Tamra left out |
| `limits` | How much of the user's plan is used: name, percentage, when it starts again, and whether it is reached. Only the limits that the provider told, and only when they change. None for an API key |
| `usage` | After a turn: model calls, time, size of the context, and the tokens and list price of each model. Only what the provider reports |
| `notice` | A warning for the user, such as an untested version |
| `ended` | The program stopped, and why |

`time` is in milliseconds since 1970. Hidden reasoning is not stored or shown. A summary that the provider offers for display may be.

Sequence numbers rise by one within a conversation. A page asks for `?after=<sequence>` and gets the stored events, then the live ones, in one stream. If the wanted events are gone, the stream starts with a `reset` and the oldest ones that remain.

## 9. API

All routes are under `/api/v1/agent`, so the existing cookie and origin checks cover them.

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/providers` | State of each provider |
| POST | `/providers/{id}/sign-in` | Open the terminal window with the provider's sign-in command |
| GET | `/providers/{id}/models` | The models that the user's account offers |
| GET, POST | `/conversations` | List those of the open project, or start one |
| PATCH | `/conversations/{id}` | Change the model or the access |
| DELETE | `/conversations/{id}` | Delete Tamra's copy |
| POST | `/conversations/{id}/prompts` | Send a prompt. Resumes the conversation if it had ended |
| POST | `/conversations/{id}/interrupt` | Stop the turn |
| POST | `/conversations/{id}/approvals/{request}` | Allow or deny |
| GET | `/conversations/{id}/events?after=` | Stored events, then live ones, as server-sent events |
| GET, POST | `/reviews` | List the reviews of the open project, or start one with a `provider` and a `model`. Each one in the list says with `outdated` whether the design has changed since. It is followed, answered, stopped and deleted under `/conversations/{id}` |
| PUT | `/reviews/{id}/findings/{n}` | Keep a `reason` why a finding is no problem, or take it back with `null` |
| GET, DELETE | `/history` | What the open project can go back to and the space it takes, or let go of all of it |
| POST | `/history/{entry}/back` | Put the files back to what they were before that entry. `discard` and `anyway` agree to lose unsaved work and to undo later changes of others |
| GET | `/history/{entry}/changes` | What is different between before and after that entry, in lists: connections, parts, board, rules, and what is only drawn differently |
| GET | `/history/{entry}/drawings`, `/history/{entry}/assets/{asset}` | Both states as KiCad draws them. The first call waits for KiCad |

`/api/v1/orders` lists what the user sent to a fab, and with a `name` on `POST` keeps the current package with its design. `/orders/{id}/changes`, `/drawings` and `/assets/{asset}` compare it with the saved design, as under `/history`. `/orders/{id}/file?path=` gives one of the manufacturing files back, and `DELETE /orders/{id}` lets go of all of it.

The Files stage goes by the hashes that `kicad-ai-mcp` 0.26.0 writes into `<name>-checks.json`: of the board, each sheet and each file of the package. Without them it goes by the times of the files. For files that belong to the design it also has `sheet`, which tells whether there is a `docs/bring-up.md`. That changes no state. Undo covers this file and `docs/decisions.md` like the brief.

`/api/v1/flow/brief` and `/api/v1/flow/parts` give a text and its hash on `GET`, and take the hash to approve on `POST` (`null` takes the approval back). The stages come with the updates.

`POST /api/v1/projects`, next to `/open`, makes a new project and opens it. It needs no agent. Its `wishes` become `docs/preferences.md`, which the guidance tells the agent to read.

- A page holds one conversation stream at a time. A browser allows six connections to a host, and `/updates` already uses one.
- A prompt carries an id from the page, so a repeated request does not send it twice.
- The browser never names a program, an argument, an environment variable or an MCP server.
- Bodies are limited in size.
- `/open`, `/projects`, `/close` and `/quit` answer 409 with the code `turn-running` while a turn runs, unless the page adds `?stop=true` after asking the user.
- They answer 409 with `unsaved-work` when changes would be lost, and so do a prompt to another conversation and a deletion. `?stop=true` goes on for the first four, and `?discard=true` for the last two.

## 10. Approvals and safety

### 10.1 Who writes to a project

- **Tamra itself** writes only the folder and starter files of a new project, before anything else is in it. It never overwrites a file. After a click by the user it also changes the page settings, and puts the files of the design back to what they were before a turn.
- When the user chooses a fab, Tamra also writes, replaces or removes its profile in `.tamra/fab.json`. See [improvements.md](improvements.md), section 7.1.
- **The agent's tools** make every later change, under the access level that the user chose.
- **The viewer** stays read-only: opening, drawing and checking a project changes nothing in it.

### 10.2 Access levels

| Action | Look | Ask (default) | Edit |
| --- | --- | --- | --- |
| Read the project, run checks, make a plan | Runs | Runs | Runs |
| Open or close a document of the project | Runs | Runs | Runs |
| Make a checkpoint in the project (`checkpoint_create`) | Denied | Asks | Runs |
| Apply a plan, save, set a field | Denied | Asks | Runs, once Tamra has kept the project as it was |
| Restore a checkpoint, discard unsaved work, accept a finding | Denied | Asks | Asks |
| Write other files in the project | Denied | Asks | Asks |
| Edit `.kicad_*` files as text | Denied | Denied | Denied |
| Shell commands | Denied | Asks | Asks |

- "Edit" is chosen for one conversation and never remembered: the next one asks again.
- Before the first change of a turn, in "Ask" and in "Edit", Tamra keeps the files of the design in its own state folder: every sheet, the board, rules, libraries of the project and the papers. The answer to the agent waits for it. After the turn Tamra keeps them again. This needs no click, because nothing in the project changes. In "Ask" it is done when the user agrees, so that what the user changed while the question waited is not taken for the agent's.
- If Tamra cannot keep them, "Edit" refuses the change, and in "Ask" the card says that there is no way back.
- "Edit" still asks about a plan that Tamra did not see and a document outside the project.
- A turn that ran nothing but reading, or changed no file of the design, leaves nothing behind.
- A tool that Tamra does not know asks, and "Look" denies it.
- Tamra starts a server of its own, `datasheets`, for each conversation. Listing and reading the PDFs of the project runs without a question. `datasheet_get` asks also in "Edit". It takes only `https` addresses on the open web, checks each redirect, refuses a machine in a private network, and stops at 60 MB. Behind a proxy that looks up names itself, Tamra cannot see which machine answers, so there the proxy decides. See [improvements.md](improvements.md), section 9.
- **A review** has a level of its own, which no conversation can choose. It is "Look" in a private copy of the saved design, and asks before it opens a web page or downloads a datasheet. A datasheet is the one thing it can add to the project, since the copy is deleted. The project itself is refused to it like any other folder. `kicad-ai-mcp` is started with `--tools review`, or before 0.26.0 with `--read-only`.
- A review runs beside the conversation at rest, whose program keeps what it has open. One runs at a time, no turn starts meanwhile, and none starts during a turn or while something is not saved. It has one turn. Then its program ends and the copy is deleted.
- The reviewer writes its findings as JSON into its answer, in a block `findings`. Tamra compares the parts, pins and nets they name with the copy, and leaves out a finding if none of its places is there. It says which ones.
- Tool classes come from the server's MCP hints. Until `kicad-ai-mcp` sends them, Tamra keeps a list.
- The provider's own sandbox stays on as a second layer. Tamra may be stricter than the provider, never looser.

### 10.3 The approval card

`kicad-ai-mcp` changes a design in two steps: a plan tool describes the change, then `sch_apply_plan` or `pcb_apply_plan` makes it. Tamra asks at the second step.

With `kicad-ai-mcp` 0.26.0 the apply can also save and run ERC or DRC. The card then says "Apply, save and run ERC". The change counts as saved only if the answer says so.

The apply request carries only the plan's id, not the change. The manager keeps the result of each plan tool and shows it on the card. If it does not know the plan, the card says so. It also says so when a long list was shortened. For other tools the card shows the tool, its input and the files concerned.

The choices are "Allow once" and "Deny", with an optional reason that goes back to the agent. There is no "always allow".

An approval waits through a page reload. It is denied when the program ends, when the user stops the turn, or after 30 minutes.

### 10.4 Unsaved work

`kicad-ai-mcp` can hold a document in a KiCad of its own. What is not saved there is lost when the agent's program ends. The manager follows the calls that change, save and close such a document, and so knows which files are at risk.

- The chat names them and offers to save, which asks the agent to do it.
- Tamra asks before it ends the program: to quit, to open or close a project, to delete the conversation, or to go on in another one. It does not update meanwhile.
- Tamra does not end by itself while something is not saved, also when no page is open.
- If the program ends all the same, the conversation says what was lost.

A document that is written at once, or that the user's own editor holds, is not at risk.

### 10.5 Threats

| Threat | Answer |
| --- | --- |
| A downloaded project carries agent settings or hooks | Project settings are not loaded (section 5.1) |
| Text in a project, datasheet or part description instructs the agent | Every change is approved by default. "Edit" is a deliberate choice |
| The agent works outside the project | One project for each server process. `kicad-ai-mcp` needs an option for that |
| Another website sends prompts to Tamra | Loopback only, a new key at every start, cookie and origin checks |
| An answer sends data out through an image address, or runs script | Markdown is cleaned, and the page policy blocks outside images and inline code |
| Secrets in logs | No prompts, environment, account details or tool results in logs |

A path check in Tamra is not a sandbox and is not described as one.

## 11. From prompt to product

"New project" on the start page asks for a name, a folder and a prompt. Tamra makes the starter files, opens the project and sends the prompt.

- The project gets a new folder of its own. If something of that name is there, Tamra asks for another name.
- The starter files are a project file, an empty schematic and an empty board with two copper layers. They are in the format of KiCad 10, which KiCad 11 also reads and turns into its own on the first save.
- An empty board has one DRC error until it gets an outline.
- The prompt is sent by the page, in "Ask". If no provider is ready, it waits in the chat's text field. Without the chat, there is no field for it.
- KiCad must have been started once before `kicad-ai-mcp` can place parts: KiCad sets up its list of libraries then. The stage strip says so where the list is missing.

| Stage | What happens | Turns green when |
| --- | --- | --- |
| Brief | The agent asks what is missing: supply, interfaces, size, quantity, budget. It writes `docs/brief.md` | The user approves it |
| Parts | Blocks and main parts, with price and stock through `pcbparts`, and alternatives | The user approves the list |
| Schematic | Sheet by sheet, each a plan | ERC has no errors |
| Board | Outline, stackup, rules, placement, then routing with Freerouting | DRC has no errors, no net is unrouted, and the rules are no looser than the limits of the chosen fab |
| Review | `design_readiness` | It reports the design ready |
| Manufacturing files | Gerbers, drill files, BOM and placement from `pcb_fab_package` | The files exist |

- A stage turns green from a check that ran or from the user's approval, never because the agent said so. It goes back when the design changes.
- An existing project can start at any stage.
- `flow.rs` reads the state of each stage from the project, so it also holds after a new start and for work done with another assistant:
  - Brief and Parts are `docs/brief.md` and `docs/parts.md`. An approval is for the exact text that was shown, by its hash. It is kept in Tamra's own folder, where the project's files do not reach.
  - Schematic and Board need at least one part, because ERC finds nothing wrong with an empty sheet. Tamra runs ERC and DRC again after a turn that changed the design.
  - Board compares the rules in `.kicad_pro` and `.kicad_dru` with `.tamra/fab.json`, if a fab is chosen. A custom rule in KiCad can loosen a minimum of the board, so those that allow less than the fab are named too.
  - Review is the last `design_readiness` in `.thingsvu/journal.jsonl` that covers the schematic, the parts list and the board. It holds as long as the files have the hashes noted there. "Candidate" is not ready.
  - Manufacturing files count when those that `fab/<name>-checks.json` lists are there and newer than the schematic and the board.
- Tamra refuses a recorded review and `pcb_fab_package` while something is not saved, because their results are taken for those of the files.
- The guidance is one markdown file, `crates/tamra/src/agent/guide.md`, given to every provider as `Start.instructions`. After it comes the list of [skills](skill-system-spec.md), as it is when the program starts, because Claude Code keeps what it was told first. The method for each stage is in a skill.
- The last stage says that an engineer must review the design before it is ordered.
- `kicad-ai-mcp` is required for all of this. Without it Tamra says so and offers to install it. The agent can then only read and answer.
- The full flow needs KiCad 11. With KiCad 10, Tamra shows saved files only, as today.

## 12. Interface

### 12.1 Layout

```text
+------------------------------------------------------------------+
| Project            [Schematic] [PCB] [3D]          Agent status  |
+--------------------------------------+-----------+---------------+
|                                      | Details   | Chat          |
|              Active view             | Checks    | Stage strip   |
|                                      | Activity  | Answers       |
|                                      |           | Approval card |
|                                      |           | Prompt        |
+--------------------------------------+-----------+---------------+
```

Chat has its own column that can be resized and hidden. In a narrow window, one of the two side columns shows at a time. A waiting approval is visible even when the chat is hidden.

### 12.2 Conversation

- Answers stream as cleaned markdown, with code blocks and a copy action.
- Tool calls are single lines that open for details. Long output is cut.
- A stopped or failed turn says why and offers to go on.
- The model is chosen at the top of the panel, the access level below the prompt. The provider and the kind of account stand beside it.
- An approval asks a full question, such as "Do you want to save the schematic?", and names the file. The raw call is under "Details".
- Connections come as a `connections` block of JSON, which the page draws as a diagram and a table. `mermaid` blocks are drawn too. A diagram is shown as an image, so nothing in it can run or load anything.
- If the agent works on the other view, the panel offers to switch. The agent does not wait for the answer. "Always" switches without asking.
- "Usage" shows calls, tokens, list price and tool calls of the conversation.

### 12.3 Prompt

- Enter sends, Shift+Enter makes a new line. "Stop" replaces "Send" during a turn.
- The user can attach the selected part or net, a finding from ERC or DRC, or the sheet on screen. Each is a chip that can be opened and removed before sending.
- Tamra adds nothing to a prompt that the user cannot see, apart from the guidance in section 11.

### 12.4 Changes to the design

1. Unsaved changes arrive over the bridge and saved ones through the watcher, as today.
2. Only what changed is drawn again. Zoom, selection and panels stay.
3. A tool line links to the part, net or sheet that it changed.
4. If the user saves in KiCad during a turn, Tamra warns that both are editing.

## 13. Processes

- Programs start through `fetch::command` with separate arguments, in the project's canonical folder. The prompt goes over stdin and never into a command line.
- The program gets the user's environment, because sign-in and proxies depend on it. It is never logged.
- stdout is the protocol. stderr is for diagnostics, limited in size.
- Lines, events, queues and stored history have limits. A line that is too long ends the turn with an error, not the viewer.
- Stopping goes in steps: an interrupt, then a normal stop, and a forced stop only if the program does not answer. Claude Code runs shell commands in process groups of their own, so a forced stop of its group leaves them running. Before a forced stop, Tamra notes every descendant and ends those too. Closing the program's stdin does not stop a running command.
- After an interrupt, Claude Code reports the turn as `error_during_execution`. Tamra shows that as interrupted, not failed.
- A forced stop covers the whole process tree: a job object on Windows, a process group elsewhere. On Windows, `claude.cmd` and `codex.cmd` are wrappers, and stopping only the wrapper can leave the program running. Tamra follows the process that it started, and never closes a terminal window's own process, which may be Windows Terminal.
- Changes in a headless KiCad session are lost if its process ends before `sch_save` or `pcb_save`. Tamra knows about them from the bridge and warns before it ends a conversation, quits or opens another project.
- A page that closes does not stop a turn. When Tamra quits, it ends its programs.

## 14. Errors

Each error has a stable code and a sentence that tells the user what to do:

`not-installed`, `not-signed-in`, `not-found`, `start-failed`, `protocol`, `turn-running`, `other-project`, `approval-expired`, `ended`, `limit-reached`, `design-tools-missing`.

"Details for a bug report" in the settings shows the versions of Tamra and the tools, and for each provider the program's path, version, kind of account, state and last error. It has no prompts and no environment, and the user's folder is written as `~`.

## 15. Tests

- **Units:** line reader with split and oversized lines, states, sequence and replay, approval timeout, access table, unknown tools.
- **Fake provider in CI, on all three systems:** a full conversation with an approval, a denial, an interrupt, a crash, a page reload and a resume. No account is needed.
- **Recorded conversations:** the shared test kit runs each adapter on its fixtures.
- **By hand, with real accounts:** on Windows and macOS, on a new folder or a copy, never on a real project.
- **Reference prompt:** "A USB-C powered ESP32-C3 board with a temperature and humidity sensor, a status LED and a reset button, two layers, at most 50 × 30 mm." It passes when ERC and DRC have no errors, no net is unrouted and the manufacturing files exist.

## 16. Steps

Each step is one pull request.

| Step | Content | Done when |
| --- | --- | --- |
| 0. Trials | Real Claude Code and Codex on Windows and macOS: approvals of `kicad-ai-mcp` tools, sign-in window, stop, resume, leftover programs | Each result is written down with the versions |
| 1. Rules | This document, and the wording about writing in spec.md and the README | The text is agreed |
| 2. Runtime | Agent module, contract, processes, stored events, API, fake provider, and the guards in section 3 | The fake provider passes on all three systems |
| 3. Claude | Adapter, first-time setup, account and key source, resume | It passes the kit, and a real conversation works on Windows and macOS |
| 4. Chat | Panel, streaming, tool lines, prompt, stop, list | A conversation survives a page reload, and drawings keep zoom and selection |
| 5. Approvals | Plan cards, access levels, checkpoint before "Edit", warning about unsaved work | No design change happens without a click in "Ask" |
| 6. New project | Name, folder, starter files, first prompt | KiCad 11 and 10 accept the new project |
| 7. Guided flow | Stages, guidance, context chips, manufacturing files | The reference prompt passes with Claude. Release 0.2.0-rc.1 |
| 7a. Feedback | Diagrams, clear questions, following view, project details, usage, model and access choice | The first user's points are covered |
| 8. Codex | Adapter, choice of the assistant, [providers.md](providers.md) | It passes the same kit, and nothing outside its folder and the registry changed |
| 9. Release | Diagnostics, limits, guide, version table | The reference prompt passes on Windows and macOS. Release 0.2.0 |

Steps 3 and 4 can run side by side after step 2. Before step 5, `thingsvu-tools` should add MCP hints to every tool and an option that limits the server to one project.

A version bump on `main` publishes at once.

## 17. Risks

| Risk | Answer |
| --- | --- |
| Anthropic changes or enforces its terms | Accepted for 0.2.0. The same adapter works with the user's API key |
| A provider's messages change | Fixtures, a version table and a clear notice |
| The Codex copy on the machine is an early build | The version check and the notice, with a link to the official installation |
| A long design uses up the user's plan | Usage where reported, and stages that can be resumed |
| Poor placement or routing | A small reference board. Larger ones are not promised in 0.2.0 |
| User and agent edit at the same time | A warning, and the last good drawing stays |

## 18. Licences

Tamra is GPL-3.0-or-later. [claudecodeui](https://github.com/siteboon/claudecodeui) is AGPL-3.0-or-later. Tamra follows its idea for the first-time setup and copies no code. Provider programs are not shipped with Tamra. It finds the user's own and links to the official installation pages.

## 19. Sources

- Claude Code: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- Codex: [App Server](https://learn.chatgpt.com/docs/app-server), [sign-in](https://learn.chatgpt.com/docs/auth?surface=cli), [source](https://github.com/openai/codex/tree/main/codex-rs/app-server)
- [Agent Client Protocol](https://github.com/agentclientprotocol)
- [`kicad-ai-mcp`](https://github.com/bkrajendra/thingsvu-tools)

Check these again against the versions that each release supports.
