# Tamra 0.3.0: plan and tasks

**Status:** approved on 31 December 2026, in work
**What to build:** [improvements.md](improvements.md) (called I below) and [skill-system-spec.md](skill-system-spec.md) (S below)

## Order

First the ways to go back and to see, then the skills, then what builds on both. Each phase leaves a Tamra that could be released.

```mermaid
flowchart LR
  A[0. Trials] --> B[1. Go back and see]
  A --> C[2. Skills]
  B --> D[3. Better boards]
  C --> D
  D --> E[4. Reviewer]
  B --> E
  E --> F[5. Full run and release]
  F -.-> G[ACP, if there is room]
```

Why this way:

- **Trials first**, because four designs rest on facts that nobody has checked yet: what fills the first turn, how both programs read skill files, what they can do with a PDF, and whether a design can be reviewed in a copy.
- **Snapshots before skills**, because every later test with a real assistant changes real files.
- **Reviewer late**, because it uses the copy from the snapshots, a skill for its method, and the smaller set of tools.
- **ACP last**, because it adds assistants and does not make a board better.

Phases 1 and 2 touch different files and can run side by side. They meet in `manager.rs` and `Chat.tsx`: 1.2 is merged before 2.3, and 1.4 before 2.5.

## Tasks

One task is one pull request. Size: S is up to a few hundred lines, M is more, L should be split when it starts. "tools" means `kicad-ai-mcp` in the repository `thingsvu-tools`.

### Phase 0: trials

No feature code. The results go into the documents, with versions.

| Task | What | Needs | Size |
| --- | --- | --- | --- |
| 0.1 | Finish the design of 29 December from review to files, to see what the last two stages do. This needs the updated tools, and a repair of its two antenna keep-outs first | Mac, Claude account | S |
| 0.2 | Measure the first turn in parts (I 6.1) | Both accounts | S |
| 0.3 | Reading from a folder outside the project with Claude Code and Codex. Do Codex's own skills reach a conversation, from the project and from the user's folder? If yes, close that at once in a pull request of its own (S 7) | Both programs | S |
| 0.4 | Can each program read a datasheet PDF, on macOS and Windows? (I 9) | Both programs | S |
| 0.5 | Open and review a design in a copy while the first program is at rest (I 8.2) | KiCad 11 | S |
| 0.6 | Record the messages about plan limits of both programs (I 5) | Both accounts | S |

Results so far:

- **0.1 is done** (1 January 2027). The last two stages work. What they showed is in I 1.1.
- **0.2 is done for Claude Code** (1 January 2027): 84,000 of 99,000 tokens are tool descriptions, and one more allowed tool avoids them (I 6.1). Codex is still to be measured, on a computer that has it.
- **0.3 is done** on Linux (31 December 2026). Both programs read a skill's file outside the project, and Tamra gets its full path (S 10.3). Codex's own skills did reach a conversation and are now kept out. It could also list and search outside the project without a question, which is fixed too.
- **0.5 is done** on Linux (31 December 2026), with KiCad 11.0.0-rc1 and the tools built from their main (25140f1), without an assistant. A review can run in a copy while the first program keeps the design open. What it showed is in I 8.2.
- **0.6 is settled without a recording** (1 January 2027). Claude Code 2.1.358 describes its message itself: `utilization` is the part of the window that is used, mostly 0 to 1 and sometimes above. The message of Codex 0.180.0 comes from the types that it generates. A real message of each is still to be compared.

**Gate:** results read, and this plan corrected where they say so.

### Phase 1: go back and see

| Task | What | After | Size |
| --- | --- | --- | --- |
| 1.1 | `history.rs` in `tamra-core` and `keep.rs` in `tamra-kicad`: store by hash, manifests, limits, clean-up. Uses `Snapshot::capture` | 0 | M |
| 1.2 | Manager takes snapshots before the first change and after the turn. New rules for "Ask" and "Edit", event `changed` | 1.1 | M |
| 1.3 | Undo, redo, go back further, with the seven steps of I 3.5. Survives a crash in the middle | 1.2 | M |
| 1.4 | Line in the chat with "Show" and "Undo", questions before it, size in Settings | 1.3 | S |
| 1.5 | Differences in `tamra-core`: nets, parts, board, drawing only | 1.1 | M |
| 1.6 | Window with the lists, and the drawings before and after by sheet and layer | 1.4, 1.5 | M |
| 1.7 | Plan limits: event, both adapters, line in the chat, notice before a long stage | 0.6 | S |
| 1.8 | Small faults of the first run: no question for files that the assistant's own program fetched, a readable reason after a stop | 0 | S |

**Gate:** Rajendra tries undo on a copy of thingsvu-node, also with a change made in KiCad in between.

### Phase 2: skills

| Task | What | After | Size |
| --- | --- | --- | --- |
| 2.1 | S1: format, checks, registry, store, built-in source. Choice of the YAML crate | 0.3 | M |
| 2.2 | S2, first half: resolver with stages, words and limits | 2.1 | S |
| 2.3 | S2, second half: catalogue, attachment, policy, event, for both programs | 2.2, 1.2 | M |
| 2.4 | S3: stage skills, shorter `guide.md`, table of roles (I 10) | 2.3 | M |
| 2.5 | S4: chip, line in the chat, Settings, user folders, project skills with "Allow" | 2.3, 1.4 | M |
| 2.6 | S5: `schematic-drawing` and `decoupling-ground` with their trials | 2.4 | M |
| 2.7 | S5: `power-supply`, `usb-connector`, `radio-module`, `first-board` with their trials | 2.6 | M |

**Gate:** Rajendra reads the texts of the skills as a hardware engineer. The schematic of the reference board is drawn again and compared with that of 29 December.

### Phase 3: better boards for less

| Task | What | After | Size |
| --- | --- | --- | --- |
| 3.1 | tools: `save` and `check` in both apply tools, with new findings only | 0 | M |
| 3.2 | Claude Code: allow `ToolSearch`, in Tamra. tools: `--tools <groups>` serves only the named groups (`schematic`, `board`, `library`, or `review` alone, which only reads) and refuses the rest. Shorter descriptions only if Codex turns out to need them | 0.2 | S |
| 3.3 | Tamra uses both, and the approval card names them | 3.1, 3.2 | S |
| 3.4 | Fab profiles: format, JLCPCB with 2 and 4 layers, one Indian fab, choice in "New project" and "Project settings" | 0 | M |
| 3.5 | Profile to rules in the Board stage, and what the stage then says | 3.4, 2.4 | S |
| 3.6 | tools: hashes of board and sheets in the package, and the check of the finished files | 0 | M |
| 3.7 | Files stage by hash, "I sent these files to the fab" | 3.6, 1.6 | S |
| 3.8 | Datasheets, decisions, bring-up sheet: skills, notices, PDF text if 0.4 showed the need | 2.4, 0.4 | M |

**Gate:** the bring-up sheet is tried on the ThingsVU Node boards. A release of the tools comes out before 3.3 and 3.7 are merged.

### Phase 4: reviewer

| Task | What | After | Size |
| --- | --- | --- | --- |
| 4.1 | Second place for a program in the manager, access "Review", work in a copy | 1.2, 3.2 | M |
| 4.2 | Method as skill, form of the findings, check that the named parts and pins exist | 4.1, 2.4 | M |
| 4.3 | Start with choice of assistant, findings under "Checks", "Fix this", "Not a problem", use of tokens | 4.2 | M |
| 4.4 | Trial with ten planted faults | 4.3 | S |

**Gate:** 4.4 meets the numbers of I 8.4. If it does not, the reviewer ships switched off as a preview, or waits.

### Phase 5: full run and release

| Task | What | After | Size |
| --- | --- | --- | --- |
| 5.1 | The reference prompt from brief to files in one run, with Claude Code. Fix what blocks it. Compare with the table in I 15 | Phases 1 to 4 | M |
| 5.2 | The same with Codex, at least up to a clean board | 5.1 | S |
| 5.3 | Windows: Claude Code with a real account, undo, skills | 5.1 | S |
| 5.4 | Workspace spec, user guide, README, `providers.md`. Terms of both providers read again | 5.1 | S |
| 5.5 | Version 0.3.0. **Merging it publishes the release** | All, and Rajendra's word | S |

### If there is room: ACP

| Task | What | After | Size |
| --- | --- | --- | --- |
| 6.1 | Trial with OpenCode against the rules in `providers.md` | Phase 1 | S |
| 6.2 | Adapter, only if 6.1 passes | 6.1 | M |

It moves to the next release if phase 4 is done and 6.1 has not started. The next phase after that is local models and gateways (I 12).

## Rules for the work

- One owner for each file at a time. The hot ones are `manager.rs`, `policy.rs`, `Chat.tsx` and `api.ts`.
- Each pull request changes the workspace spec where it changes a rule (table in I 13), and brings its tests.
- Tests with real assistants work on a copy or a new folder.
- Nothing is copied from other projects. A pull request names the sources of its engineering facts.
- A task is merged after it was reviewed against this plan and CI passed. A version bump, here or in the tools, publishes a release and waits for Rajendra's word.
- After each phase the folders on the Mac and the PC are brought to `main`.

## Decisions

Rajendra approved the plan on 31 December 2026. Decisions that were taken on the way, with the reason and how to turn each one back, are in [next-release-decisions.md](next-release-decisions.md). Two things still wait for Rajendra: publishing the release (5.5), and Anthropic's terms before it.
