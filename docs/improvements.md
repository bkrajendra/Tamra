# Tamra: improvements for the next release

**Status:** approved on 31 December 2026, not built yet
**Target:** Tamra 0.3.0
**Goal:** An engineer can let an assistant work on a real board, see exactly what it changed, take it back, and have it checked by something other than itself.

This document says what to build and why. [skill-system-spec.md](skill-system-spec.md) describes the skills. [next-release-plan.md](next-release-plan.md) has the order and the tasks for both. The AI workspace as it is built today is in [ai-workspace-spec.md](ai-workspace-spec.md), called "the workspace spec" below. Section 13 lists the rules in it that change.

---

## 1. What the first full run showed

On 29 December 2026 Tamra 0.2.0 took the reference prompt (ESP32-C3, USB-C, SHT40) from the brief to the review stage. It took about 40 minutes and $18.48 at list price. ERC and DRC ended without errors. The run was stopped in the review, so the last stage was not reached.

ThingsVU Node V1.0 was made by JLCPCB from the files in its `fab` folder, and the generated placement file worked there unchanged. So the files themselves are proven. A new design that goes from brief to files in one run is not.

| What went wrong or was missing | What it costs an engineer | Answered in |
| --- | --- | --- |
| Overlapping texts, decoupling capacitors drawn far from their chips | A schematic that nobody can review | Skills |
| The antenna keep-out was lost when the module moved, and DRC said nothing. The tool's fault is fixed since `kicad-ai-mcp` 0.25.1 | A board that passes the checks and has poor radio range | Skills, section 8 |
| USB pair 11 mm apart in length, without a word about it. At full speed (12 Mbit/s) that is harmless, at high speed it is not | Nobody can tell a choice from an oversight | Skills, section 9 |
| No way back from a turn in "Ask" | Every approval is a risk | Section 3 |
| A long plan in the approval card, and no picture of the difference | Approving without looking | Section 4 |
| Nobody except the author checked the design | The same misreading of a datasheet twice | Section 8 |
| About 99,500 tokens of context in the first turn | Allowance spent before any design work | Section 6 |
| Datasheet PDFs could not be read | Pins and limits from memory | Section 9 |

### 1.1 The last two stages

On 1 January 2027 a copy of the design of 29 December went from the review to the files, with `ToolSearch` allowed as in section 6.1. It took two prompts, 28 calls, about four minutes and $1.39 at list price. The conversation had read 45,700 tokens after the review and 101,900 at the end.

- **The files are complete.** Gerbers, drill files, parts list and placement file agree with the board, and KiCad's own DRC and ERC have no errors. Nobody has ordered them, and the rotations need a look in the fab's preview.
- **The review found a real fault.** The sensor's keep-out was misplaced as well. Once it was right, two nets ran through it. The assistant explained both ways out, and moved the tracks when told to.
- **The antenna keep-out was not found by any check.** It lay outside the board, and `pcb_footprint_update_plan` said that the module matches its library. DRC of the tool only said that the module's library is missing, though it is in the project. KiCad's DRC in the project folder does find it there and reports a difference, so the tool probably checks a copy without the project's libraries. The keep-out was put back by changing to a copy of the footprint and back, and then tried with a track across it.
- **A repaired footprint is still reported** as different from its library, by KiCad too. So that warning cannot tell a misplaced keep-out from a harmless difference. `kicad-ai-mcp` should compare the place of keep-outs itself and offer the repair.
- **Accepted findings expire** when their nets change, which is right. The user then has to accept the same three again, with a reason in the chat. A button beside the finding would do.
- **Tamra marks the files as done while the review is "candidate".** The two stages do not know of each other. Task 3.7 should show that.

## 2. What is in the release

| # | Improvement | Benefit | Where the work is |
| --- | --- | --- | --- |
| 1 | One complete run, and fixes for what it shows | Proof that the six stages work in one go | Both |
| 2 | Snapshot of each turn, and undo | A wrong turn costs a click | Tamra |
| 3 | What a turn changed: lists first, then drawings | Review in seconds | Tamra |
| 4 | What is left of the provider's plan | No design stopped half-way by surprise | Tamra |
| 5 | Smaller first turn, and fewer calls for each change | More design for the same allowance | Both |
| 6 | Fab profiles, and files checked against the board | DRC with the limits of the fab that makes it | Both |
| 7 | Independent reviewer | A second pair of eyes that cannot touch the design | Tamra |
| 8 | Datasheets, decisions and bring-up kept with the project | The reasons survive the conversation | Tamra, skills |
| 9 | Roles for the stages | Each stage gets the right method and tools | Tamra, skills |
| 10 | Adapter for the Agent Client Protocol (ACP) | More assistants, and a way to local models | Tamra |

"Both" means that `kicad-ai-mcp` changes too. That is the separate repository `thingsvu-tools` with its own releases.

Better schematic guidance is not an item of its own. It is the first use of the skill system.

**Rules for all of them**

- Every change to a design still shows its plan and waits for a click by default.
- A green mark comes from a check that ran or from the user, never from an agent's word.
- Tamra works on the user's machine, with the user's own KiCad and the user's own signed-in assistant.
- Code, texts and rules are written for Tamra. Other projects may give ideas, but nothing is copied from them.

## 3. Snapshot of each turn, and undo

### 3.1 What the user gets

Each turn that changed the project ends with a line: "Changed 3 parts and 5 nets", with "Show" and "Undo". An older turn has "Go back to before this", which says how many later turns go with it. After an undo there is "Redo".

### 3.2 When a snapshot is taken

- **Before:** once in each turn, when the first call that can change something is about to run. That is a call that the access table does not count as reading, in "Ask" and in "Edit". The answer to the assistant waits until the snapshot is there.
- **After:** when the turn has ended and the files have settled.
- A turn that only reads takes none.

If the first one fails, "Edit" refuses the change. In "Ask" the approval card says "There is no way back from this" and gives the reason.

### 3.3 What it holds

- All files of the design: project, board, custom rules, library tables, the drawing sheet, and **every sheet**, also those in subfolders. `checkpoint_create` in `kicad-ai-mcp` keeps only the root files, which is why Tamra needs its own.
- Libraries inside the project folder that the tables name.
- `docs/brief.md`, `docs/parts.md`, `docs/preferences.md`, `docs/decisions.md` and `.tamra/pages.json`.
- For a document with unsaved changes, the content that came over the bridge. KiCad gives out only the root sheet that way. If another sheet had unsaved changes, the line says that undo goes back to its last save.

What it does not hold: `fab`, other files in the folder, files outside of it, and whatever a shell command did elsewhere. The window says so.

### 3.4 Where and how

- In Tamra's state folder, `history/<project>/`, readable by the user only. Nothing is written to the project or to the user's git repository.
- Files are stored once by their SHA-256. A turn is a small JSON manifest with the time, the conversation, the turn and the hash of each file. `Snapshot::capture` in `tamra-core` already copies files that are being written safely.
- Limits: the last 50 turns or 500 MB for each project, oldest first. Settings shows the size and has "Delete".

### 3.5 Undo, step by step

1. Refuse while a turn or a review runs, and while KiCad has the files open. Say which program holds them.
2. Compare the files with the "after" manifest. If they differ, somebody changed them since. Name the files and ask before going on.
3. If the assistant has unsaved changes, ask, as when closing a project.
4. End the assistant's program at rest and wait until KiCad lets go, as `Host::change_pages` does today.
5. Take a snapshot of the present state. That is the "Redo".
6. Write each file next to its target and replace it. Remove files that the undone turns had added to the design. If one step fails, put back what was replaced and say so.
7. Compare the hashes with the manifest, draw again, and let the stages go back where they have to.

The next message carries a note for the assistant that the user has undone turns and that it has to read the files again. The chat shows a line of its own about it. Without it the assistant goes on from a design that no longer exists.

### 3.6 Done when

- Undo gives back files with the same hashes, with sub-sheets, on all three systems.
- Killing Tamra in the middle of an undo leaves either the old or the new state after the next start, never a mix.
- Changes that the user made in KiCad after the turn are never lost without a question.

## 4. What a turn changed

A picture of two schematics hides the change that matters: a net that lost a pin looks almost the same. So the order is lists first, drawings second.

1. **Electrical:** nets added, removed or renamed, and pins that moved to another net.
2. **Parts:** added, removed, value, footprint, part number, "do not populate".
3. **Board:** outline, stackup, rules, moved parts with the distance, tracks and vias by net, zones.
4. **Drawing only:** symbols, texts and wires that moved without a change in connection. Folded by default.

Items are matched by KiCad's own ids, then by reference. The numbers come from the parsed files (`Details` in `tamra-core`) and never from the assistant.

A click on an entry goes to the place. The drawing has three views: before, after, and both with a slider. It goes by sheet and by layer. The old state is drawn by `kicad-cli` from the snapshot when it is asked for, and kept by hash.

The same window compares any two snapshots, and the present state with the files that were last sent to a fab (section 7.3).

**Done when** a swapped pair of pins, a changed value and a moved part each show up in the right list, and a tidied sheet shows no electrical change.

## 5. What is left of the plan

Claude Code already sends `rate_limit_event`, and Tamra drops it (`providers/claude/messages.rs`). Codex seems to report a used percentage, a length and a reset time for each limit. Real messages of both are recorded first.

- One new event for all providers: `Limits`, with a list of windows. Each has a name, the percentage used and the reset time, where the provider tells. The time of the report is kept too.
- The chat shows the fullest window beside the kind of account: "5-hour limit: 72% used, resets 14:30". The rest is under "Usage".
- From 80% on, the start of a stage or a review says so first, because those are long.
- A turn that failed at the limit says when to go on, and offers "Go on" from then on. Tamra does not go on by itself, since that spends the user's plan without them.
- What a provider does not report is left out. Tamra estimates nothing and calls no address of the provider itself.

**Done when** recorded messages of both providers give the right line, and an account with an API key shows no plan limits.

## 6. Fewer tokens for the same design

### 6.1 Smaller first turn

Measured on 1 January 2027 with Claude Code 2.1.358 and `kicad-ai-mcp` 0.25.1, started as Tamra 0.2.0 starts it. The numbers are Claude Code's own breakdown before the first message. The total fits the first turn that was recorded on 29 December.

| Part | Tokens |
| --- | --- |
| Tool descriptions of `kicad-ai-mcp`, 100 tools | about 77,000 (`pcb_*` 43,900, `sch_*` 20,400) |
| Tool descriptions of `pcbparts`, 15 tools | about 7,100 |
| Claude Code's own tools | 6,453 |
| Claude Code's own instructions | 2,920 |
| Tamra's guide | 2,391 |
| Instructions of the two servers | 1,784 |
| The user's own `CLAUDE.md` and the hook of a plugin of theirs | 1,424 |
| **All** | **99,084** |

Claude Code can load tool descriptions when they are needed, but only if its tool `ToolSearch` is among those that it may use. Tamra's fixed list leaves it out. With it the same start takes **16,372** tokens, and 14,188 with "Look". Four models were tried, and the largest start was 17,512. In a real turn the tools that it found still asked for approval one by one.

1. **Claude Code:** add `ToolSearch` to the list in `providers/claude`, and let it run without a question in `policy.rs`. It only loads descriptions.
2. **Codex** is not measured, since it is not installed on the Mac. If it loads all descriptions, shorten them in `kicad-ai-mcp`, or add an option there that serves only groups of tools, such as `schematic`, `board` and `review`.
3. Move the text for each stage out of the guide into skills, so that it is read when the stage begins.

Hooks of the user's own plugins reach a conversation in Tamra, because it reads the user's settings. That is small here, and could be more for others.

Target: at most 50,000 tokens in the first turn with all tools. The reviewer gets only the tools that read, so it should be well below.

A set of tools is chosen when the program starts and stays for that run. Changing it for each message would throw away the provider's cache and cost more than it saves.

### 6.2 Fewer calls for each change

A change is now a plan, an apply, a save and a check, each a call of its own. The obvious answer is one call for everything. It does not fit Tamra: the assistant's program asks for approval **before** a tool runs, when no plan exists yet. The user would approve the assistant's request instead of the checked plan, which is what makes the approval card worth reading.

So two calls remain, and the second does more:

- `sch_apply_plan` and `pcb_apply_plan` get `save` and `check`. The answer holds the result, the saved file's hash, and the ERC or DRC findings that are **new** since the plan was made. Old findings are only counted.
- The approval card then says "Apply, save and run ERC".
- If the apply worked and the save or check did not, the answer says exactly that. A repeated call with the same key does nothing twice.

One plan that mixes parts, wires, labels and fields can follow, if the measurement after this shows that many small plans are still the main cost.

**Done when** the reference run needs at least 30% fewer calls for changes than the run of 29 December, with the same approvals.

## 7. Fab profiles

DRC only knows the limits in the project. With KiCad's defaults a board can pass and still be refused, or cost more than it has to.

### 7.1 The profile

A JSON file for one service of one fab. Tamra ships those in `crates/tamra-core/src/fabs`, and `crates/tamra-core/src/fab.rs` reads and checks them:

```json
{
  "schema": 1,
  "id": "example-2-layer",
  "fab": "Example fab",
  "service": "2 layers, FR-4, 1 oz copper",
  "checked": "2026-12-31",
  "layers": 2,
  "copper_oz": { "outer": 1.0 },
  "limits": {
    "track_width": { "min": 0.15, "advised": 0.2, "unit": "mm", "source": "https://example.com/capabilities" }
  },
  "board_size": { "max": [500, 400], "unit": "mm", "source": "https://example.com/capabilities" },
  "board_thickness": { "offered": [0.8, 1.6], "unit": "mm", "source": "https://example.com/capabilities" },
  "open": [
    { "what": "Silkscreen to pad", "why": "The page gives no value.", "source": "https://example.com/capabilities" }
  ],
  "bom_preset": "generic"
}
```

- Every value has a unit and a source, and the profile has the date when all of them were checked. The numbers above only show the form.
- `min` is what the fab accepts. `advised` is what a design should use where there is room, because the minimum often costs yield or money. Both come from the source, or `advised` is left out.
- It covers track and gap, holes and slots, rings, copper to the edge and to a hole, hole to hole, mask, silkscreen, board size and thickness, for one layer count and copper weight. An unknown name is an error, so a typing mistake cannot switch a limit off.
- Holes are finished holes, as in the design. Some fabs give rings and distances for the drill tool, which is larger. Such a value is only taken over where the page says how much larger. `worked_out` then tells how.
- `open` lists what the fab leaves unsaid or gives in a way that cannot be compared. The assistant and the user have to know that DRC does not check these for the fab.
- A profile older than 180 days still works, with a notice.
- A user can copy a profile and change it. The copy needs an id of its own. A project keeps its own copy in `.tamra/fab.json`, so an update of Tamra does not change a finished design. Tamra writes it when the user chooses a fab, never by itself.
- The texts in a project's copy came with the project. Unless the copy is word for word a shipped profile, the assistant gets its numbers and not its texts, for the same reason that a project's skills are off at first.

The first profiles are JLCPCB with 2 and 4 layers, from its [capabilities page](https://jlcpcb.com/capabilities/pcb-capabilities), and PCB Power with 2 and 4 layers, because it [publishes its limits for rigid boards](https://pcbpower.com/technology/technical-capabilities-rigid-pcb). PCB Power uses the generic BOM and placement columns until its own format is confirmed. PCBWay with 2 and 4 layers followed, on Rajendra's wish.

### 7.2 Into the design

The user picks the fab in "New project" or "Project settings". In the Board stage Tamra hands the assistant the arguments of a `pcb_rules_plan`, which the user approves like any other change. From then on KiCad's own DRC checks the limits.

The Board stage says whose limits DRC used: those of the fab, with the date they were checked, or the project's own. If the rules in the project are looser than the profile, it says which, and does not turn green until they are changed. It also names the limits that DRC cannot check, and those that the fab's page leaves open as not confirmed.

- The plan only makes rules stricter. A rule that is stricter than the fab's stays.
- Limits that are only for plated pad holes or between SMD pads become custom rules, so that vias and tracks may stay smaller.
- KiCad only warns about holes that are too close to each other. With a fab it is an error.
- The assistant gets numbers and Tamra's own words. A profile's texts reach it only if Tamra ships that profile.

### 7.3 Files that belong to the board

Today the Files stage compares times. A copy of the folder or a `git checkout` changes those.

- `pcb_fab_package` writes the hash of the board and of each sheet into `<name>-checks.json`. The stage goes by these. Without them it uses the times, as today.
- A check reads the finished package again: every copper, mask and outline layer is there, the outline has the board's size, drill counts match the board, and each part in the placement file is in the BOM and the other way round, apart from those marked "do not populate".
- The check says what it compared. It is no promise that the fab accepts the board.
- "I sent these files to the fab" keeps a snapshot with a name. It answers the question that comes up three months later: what exactly was ordered, and what changed since? Tamra itself still sends nothing.

**Done when** a board that breaks one limit of its profile gets a DRC error, and a package with a missing layer, a wrong drill file or another board's outline is refused.

## 8. Independent reviewer

### 8.1 What it does

ERC, DRC and `design_readiness` find broken rules. They cannot tell that pin 7 is the enable input and is active low. A second agent checks that, with the datasheet beside it:

1. Pins of each main part against the datasheet or `pcbparts`: number, name, function.
2. Footprint against the package drawing: pitch, pin 1, exposed pad.
3. Supply: voltage range, order, decoupling, inrush, dissipation, ratings with margin.
4. Pins that must not float: enable, reset, boot, address.
5. Interfaces: levels, pull-ups, termination, protection at connectors.
6. The brief: each requirement met, not met, or not to be seen in the design.
7. What only a measurement can show, as input for the bring-up sheet.

### 8.2 How it runs

- **The user starts it**, in the Review stage or from the menu. No agent can start another one.
- **On a copy.** It works in a private copy of the saved design and its papers. So it cannot change the design, no file is locked twice, and its result belongs to one exact state.
- **With a new program and an empty conversation.** It gets the brief, the parts list, the decisions and the design. It does not get the chat, because the author's arguments would lead it to the author's mistakes.
- **Read only.** It gets the tools that read, and asks the user before it opens a web page. That is a new access level, "Review": "Look" with one addition.
- **One at a time**, and only while no turn runs. The chat can go on when the review has ended or was stopped.
- **With another provider or model if there is one.** Two models seldom make the same mistake. The user picks, and sees before the start that it uses their allowance.

Trial 0.5 tried the copy with a KiCad demo (one schematic with a sub-sheet, one board). One server of the tools had the original open, and a second one with `--tools review` worked in the copy:

- ERC, DRC with parity, both reviews and `design_readiness` gave the same answers in the copy as in the original, apart from paths and ids.
- No file of the original changed, and the first server still answered afterwards. KiCad left only its lock file, in the copy.
- 45 tools instead of 100 were offered. Applying a plan or keeping a verdict was refused.
- The second server started two more KiCad processes of about 235 and 140 MB. Tamra ends them with the review.
- **The tools do not keep the reviewer in its folder.** `session_open` and `pcb_open` also opened the original, and `session_open` accepted `create`, though it left no file. So Tamra's policy allows both only for paths inside the copy, and never with `create`.

Not tried: a design open with unsaved changes, a large board, macOS and Windows.

### 8.3 What comes out

Each finding has a part, pin or net, a severity, the claim, the evidence (document, page or address) and a way to check it. One without evidence is shown as "suspected". Tamra checks that the named part, pin and net exist, and drops what is not in the design with a count.

Findings appear under "Checks", in a group of their own, and a click goes to the place. "Fix this" puts one into the chat as a visible attachment. "Not a problem" asks for a reason and keeps it for this state of the design.

The review never turns a stage green, and its text says what was **not** looked at. After a change to the design it is marked "Out of date".

### 8.4 Done when

- Ten faults planted in a copy of the reference board (swapped pins, wrong pad order, floating enable, 5 V on a 3.3 V pin, missing pull-up and so on) are reported with evidence in at least eight cases, with at most five false alarms.
- No file of the project changes, whatever the reviewer tries.

## 9. What stays with the project

A conversation ends, and a board lives for years. Three papers hold what the files cannot say:

| File | What it holds | Written |
| --- | --- | --- |
| `docs/datasheets/` | The PDFs of the main parts, by part number, with their source and date in `index.md` | In the Parts stage. The user approves each write, as today |
| `docs/decisions.md` | One entry for each choice that is not obvious: what, why, what else was considered, source | During the design |
| `docs/bring-up.md` | How to test the first board: visual check, resistance of each supply to ground before power, current limit, order of the supplies, voltage expected at each test point with its tolerance, then one test for each interface | In the last stage |

They are plain Markdown. The Files stage does not depend on them, but says if the bring-up sheet is missing. The ThingsVU Node boards that arrived in December are its first real test.

PDFs need work first: Claude Code could not read them in the first run because `pdftoppm` was missing there. The trials showed that Claude Code without that program reads a PDF only as a whole, about 72,000 tokens for 30 pages, and that Codex on Windows cannot read one at all. So Tamra turns a PDF into text page by page, for both:

- `datasheet_read` gives pages, or the lines that have some words with their page. Columns stay columns, because the place of a number says whether it is the lowest or the highest value.
- `datasheet_get` downloads a PDF from the web into `docs/datasheets/` and writes its address and date into `index.md`. The user is asked each time. Each address on the way has to be on the open web, also after a redirect. A review puts them into the project too, as its copy is gone afterwards, and undo leaves them there.
- It reads only PDFs inside the project. Drawings and curves are not read, and what only they show is marked "not checked".

A smaller fault goes with this: Tamra asks before the assistant reads a web file that the assistant has just fetched itself. The result files of its own program should count as reading.

## 10. Roles for the stages

**Decision:** there is no separate agent for each stage. One conversation takes a fixed role at each stage, shaped by skills. Users cannot edit or add roles for now. Only the reviewer is an agent of its own.

### 10.1 What a role is

A name, a stage, the skills that go with it, the access it may have at most, and what it has to hand over. It is data in Tamra's source, not a process.

| Role | Stage | Hands over | Runs as |
| --- | --- | --- | --- |
| Requirements | Brief | `docs/brief.md` | Main conversation |
| Parts | Parts | `docs/parts.md`, datasheets, power budget | Main conversation |
| Schematic | Schematic | Sheets with ERC clean, decisions | Main conversation |
| Layout | Board | Board with DRC clean under the fab's limits | Main conversation |
| Reviewer | Review | Findings with evidence | **Its own program**, read only |
| Manufacturing | Files | Fab package, bring-up sheet | Main conversation |

### 10.2 Why fixed

- Approvals, access and stages can be tested for six known roles. They cannot for any text that a user types into a persona.
- Skills already give the freedom that matters: a team's own schematic style or a favourite regulator goes into a skill or `docs/preferences.md`, without touching what the role may do.
- It can be opened later. Taking an editor away again would be harder.

### 10.3 Why not six agents

- **Cost.** Each new program reads its context from the start. With today's first turn, six of them would read about 600,000 tokens before any design work, where one conversation reads about 100,000. The provider's cache lowers the price of that, but all of it counts against the same plan. This is worked out from the one measured run.
- **Loss.** The layout needs to know why the regulator was chosen. A handover in writing keeps a part of that, a conversation keeps more.
- **Conflicts.** Two agents that write to one board need locks, and the user gets approvals from two sides.

The reviewer is the exception, since a fresh view is its purpose. It also costs the most to justify, so its use of tokens is shown after each review. The goal is at most 15% of what the whole design took. That is a target and not a measurement.

A long conversation can still be split: `docs/` and the project hold enough to go on in a new one at any stage, and Tamra offers that when the context is nearly full.

## 11. One adapter for more assistants (ACP)

The Agent Client Protocol lets a client start an agent as a child process and answer its requests for permission. One adapter could serve several programs.

The rules in [providers.md](providers.md) still hold, and not every program will meet them. The hard ones are "asks before **each** tool, also those that read" and "starts closed, with nothing from the project folder". So this begins with a trial of one program. OpenCode is proposed, because it [takes MCP servers from the client and asks for permission](https://opencode.ai/docs/cli/acp/). If it fails one of the two rules, the adapter is not offered.

Only programs on a list in Tamra can be used, each with its tested versions. There is no field for "any command".

This is the last item. If the release gets too large, it is the first to move.

## 12. Next phase: API keys and local models

Not in this release. Decided so far: it should cover local models with Ollama, and services with an OpenAI-style API such as OpenRouter.

There are two ways:

1. **Through an assistant that already does it.** Several programs run on local models or a gateway. With the adapter of section 11 they could work in Tamra with little more code, and the key stays with that program.
2. **Tamra talks to the model itself.** This needs a loop for tools, handling of long contexts and storage of keys in the system's own store. It is a milestone of its own.

Way 1 comes first. Before anything is promised, a local model has to pass the reference prompt up to a clean ERC. About 100 tools and long plans are hard for small models, and a weak result would be blamed on Tamra.

To make this easier later, this release keeps skills, roles and limits free of anything that belongs to one provider.

## 13. Rules in the workspace spec that change

They change in the pull request that builds each part, so that the workspace spec always describes what is there.

| Section | Rule today | New rule |
| --- | --- | --- |
| 2.2 | "Several agents working on one project at once" is out | Still out for agents that change something. One read-only reviewer may run on a copy while no turn runs |
| 6.3 | Terms of the providers | Adds the conditions that Anthropic sets for products that run Claude Code: agree to its Commercial Terms, leave the program as published, restrict none of its ways to sign in, and do not pay for or resell the use. Tamra already does the technical part. Whether the terms have to be accepted formally is Rajendra's to settle |
| 7.1 | One running conversation for each open project | The same, plus one review |
| 8 | List of events | Adds `limits`, `changed` and `skills` |
| 10.1 | Tamra writes only the starter files of a new project | That was already widened by the page settings. Tamra may also put back a snapshot, keep the chosen fab profile and change page settings, each after a click by the user |
| 10.2, "Ask" | A checkpoint waits for a click | Tamra's own snapshot needs none, since it changes nothing in the project. `checkpoint_create` still asks |
| 10.2, "Edit" | Each turn needs a checkpoint made by the agent, and a plan for a sub-sheet asks | Tamra's snapshot takes its place. It holds all sheets, so a plan for a sub-sheet of the project runs too. Unknown plans and files outside the project still ask |
| 10.2 | Three access levels | Adds "Review", which only the reviewer gets |
| 11 | Six stages | The same six. Each names its role, and the Files stage goes by hashes |

## 14. Left out, and why

| Idea | Why not now |
| --- | --- |
| Agents that users write themselves | Section 10.2 |
| Agents that start other agents | Cost and approvals nobody can follow |
| Several accounts, or switching when one is used up | Plans are meant for ordinary use by one person |
| Going on by itself after a limit | Spends the user's plan without them |
| A KiCad build of its own | Every KiCad release would become a merge. Working with the user's KiCad is a strength |
| Ordering boards | The user guide promises that Tamra never does |
| Simulation, enclosures with STEP | Useful, and large. Good candidates for the release after this one |

## 15. How we know that it worked

The reference prompt of the workspace spec runs once from brief to files, with real accounts. The numbers are written down beside those of 29 December:

| Measure | 29 Dec 2026 | Target |
| --- | --- | --- |
| Stages reached in one run | 4 of 6, then stopped | 6 of 6 |
| Pushes needed from the user, apart from approvals | 2 | 0 or 1 |
| Context of the first turn | about 99,500 tokens | at most 50,000 |
| List price of the run | $18.48 up to the review | at most $15 for all six stages, without the reviewer |
| Texts that overlap on the sheets | several | none |
| Decoupling capacitors away from their chip | several | none |
| Length difference of the USB pair | 11 mm, not explained | Judged by the speed of the bus, and written in the decisions |

One run can be luck, good or bad. The prices and calls are compared with that in mind.

## 16. Sources

Read on 31 December 2026.

- Claude Code: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [command line](https://code.claude.com/docs/en/cli-reference)
- Codex: [App Server](https://learn.chatgpt.com/docs/app-server), [skills](https://learn.chatgpt.com/docs/build-skills)
- [Agent Client Protocol](https://agentclientprotocol.com/protocol/schema), [OpenCode with ACP](https://opencode.ai/docs/cli/acp/)
- [PCB Power, limits for rigid boards](https://pcbpower.com/technology/technical-capabilities-rigid-pcb)
- PCBWay, [capabilities](https://www.pcbway.com/capabilities.html) and [tolerances](https://www.pcbway.com/pcb_prototype/PCB_Manufacturing_tolerances.html)
