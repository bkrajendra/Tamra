# Adding a provider

A provider is a program on the user's computer that the chat talks to, such as Claude Code or Codex. Tamra runs it unmodified, with the user's own account. This page is for people who want to add another one. The reasons behind the rules are in [ai-workspace-spec.md](ai-workspace-spec.md).

## What a provider has to be able to do

Check these before you write code. Without the first two, the program cannot be used in Tamra.

1. **Ask before each tool runs**, over the same pipe, and wait for the answer. This includes commands, file changes and every MCP tool.
2. **Start closed.** The project folder can be a download, so nothing in it may start programs or change the rules: no hooks, MCP servers or settings of the project.
3. Take MCP servers from Tamra for one conversation, without a change to the user's settings.
4. Stop a turn, with the commands that it started, without ending the program.
5. Take up a conversation again by its id, in a new process.
6. Sign in with a command of its own.

The user's own settings may allow more than Tamra does. Find out which of them reach a conversation, and switch them off for it. If one cannot be switched off, tell the user with a `Notice` when the conversation starts.

## The parts

| File | What it holds |
| --- | --- |
| `crates/tamra/src/agent/mod.rs` | The contract: `Provider`, `Start`, `Command` for orders to the program and `Event` for what it tells |
| `crates/tamra/src/agent/providers/<name>/mod.rs` | Finds and starts the program, and implements `Provider` |
| `crates/tamra/src/agent/providers/<name>/messages.rs` | Translates messages, without touching the program. Implements `Translator` |
| `crates/tamra/src/agent/providers/talk.rs` | Passes messages on in both directions, for programs that speak one JSON message a line |
| `crates/tamra/src/agent/providers/mod.rs` | The list of providers. Add yours there |
| `crates/tamra/src/agent/process.rs` | Starts a program, limits its messages, and stops it with everything it started |

Nothing else has to change. The conversations, the rules for approvals, the API and the page know no provider by name, except for a few words in the settings.

## Steps

1. **`info`**: a short `id` that never changes, because it is stored with each conversation, the name, the official installation page and the sign-in command.
2. **`detect`**: whether the program is there and signed in. Ask the program, and never read its credential file. Give the kind of account ("ChatGPT plus plan", "API key") and never whose it is. Use `fetch::find` to look for the program: an app started from the Dock does not have the user's search path. On Windows, npm installs a `.cmd` script, and the program behind it has to be started instead, or stopping it leaves the program running.
3. **`sign_in`**: the program and its arguments. Tamra runs them in a terminal window that it cannot read.
4. **`models`**: the choices for the menu, the usual one first.
5. **`open`**: starts the program in `start.dir` and returns two channels. Give it `start.instructions`, `start.model`, `start.resume` and exactly the servers in `start.servers`. Check in its answer that it did start closed, and return an error if it did not.
6. **The translator**:
   - The first event is `Started`, with the program's id of the conversation.
   - Each prompt ends with exactly one `TurnFinished`, also when it failed or was stopped.
   - Each `ToolStarted` gets a `ToolFinished` with the same `call`.
   - For each approval send `ApprovalWanted`. The manager answers what the rules allow or forbid, and shows the rest to the user. Do not decide anything in the adapter. Refuse a request that you do not understand.
   - `Tool` has to be honest, because the rules depend on it. Say `Kind::Read` only if the program names every file that is read, and list those in `files`. If you are not sure, say `Kind::Shell` or `Kind::Other`: those ask.
   - Name an MCP server as Tamra does, without a prefix that the program adds. A server that Tamra did not name must not get the name of one that it did.
   - `Deny` has a reason. See that the model gets to read it.
   - Send `Compacted` when the program has shortened the conversation by itself. The manager then names the skills again.
   - Send `Usage` before `TurnFinished`, with only what the program reported. Leave out what it did not.
   - Send `Limits` when the program tells how much of the user's plan is used. Leave it out for an API key, and never work out a percentage yourself.
   - `Access::Review` is for a second assistant that reviews a copy of the design. Of the program's own tools, offer it only those that read, and the web if each look at it can be asked about. Give it the servers in `start.servers` as they are: Tamra has limited them already, and asks the user before `datasheet_get`.
   - Say in a `Notice` when the version is outside the range that was tested.

Do not start programs with `std::process::Command`. `fetch::command` keeps console windows away on Windows, and clippy refuses anything else.

## Tests

- Unit tests in `messages.rs` for what the live test cannot reach: requests that are not understood, answers that come twice, a stop before the turn has begun.
- A script like `tests/live/claude.mjs` or `tests/live/codex.mjs`. It runs the real program with a model played by the script, so it needs no account. Keep all of its checks. The most important one is "asks before a change, whatever the user allowed elsewhere": put the most generous settings that the program has into the test's home folder.
- Try it on Windows and macOS with a real account. See that no program is left behind after a stop, and after Tamra was killed.

Then add a row to the table in section 5 of the specification, and check the provider's terms: whether other programs may start it with the user's account.
