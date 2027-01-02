# Tamra skill system

**Status:** approved on 31 December 2026. Steps S0 to S4 of section 19 are built
**Target:** Tamra 0.3.0
**For:** people who maintain Tamra, add providers or write engineering skills
**Origin:** Rajendra's specification of December 2026, checked against the code of Tamra 0.2.0. Section 22 lists what was changed and why.

---

## 1. Purpose

A skill is a folder with a method for one kind of engineering work, such as drawing a readable schematic or placing a switching regulator. Tamra owns the skills, decides which ones belong to a task, and hands them to whichever assistant the user works with.

Good methods then no longer depend on the provider, on one long prompt, or on what a model happens to remember. The user sees which skills were offered and which the assistant really read.

A skill is advice. That an assistant read it does not prove that it followed it, and neither proves that a design is right.

## 2. What it has to do

1. Find skills that come with Tamra, that the user added, and that a project brings.
2. Check each package before anything of it is used.
3. Choose skills by fixed rules that give the same result for the same input, and say why.
4. Offer them so that only what is needed is read.
5. Work the same way with every provider, without a change to its adapter.
6. Pin the exact text that a turn was given.
7. Never let a skill widen what the assistant may do.
8. Leave viewing and the work with KiCad as they are when there are no skills.

## 3. Not in this release

- A marketplace, skills from git addresses, archives, or skills of an organisation.
- Skills in a provider's own skill folders. Tamra writes nothing there.
- A model that chooses skills, or a search by meaning.
- Scripts in skills. They are never run.
- Machine-readable rules in skills. Section 12 says where limits live instead.
- An editor in Tamra. A skill is a text file, and any editor will do.
- Texts of protected standards.

## 4. How it fits Tamra

### 4.1 The fact that shapes the design

An assistant's program gets its instructions once, when it starts. Claude Code gets a file with `--append-system-prompt-file`, Codex gets `developerInstructions`. Both keep what they were told first, also when a conversation is resumed. So instructions cannot be put together anew for each turn without ending the program, and doing so would throw away its cache each time.

Skills therefore arrive in three steps:

| Step | What | How it reaches the assistant | Size |
| --- | --- | --- | --- |
| 1 | The catalogue: name, description and path of each active skill | Part of the instructions at the start | At most 6 KB |
| 2 | The skills chosen for this turn | A visible attachment to the user's message: which stage, which files to read first | A few lines |
| 3 | The text itself, and its references | The assistant reads the files with its own tool for reading | Only what it opens |

No new server and no new tool is needed. Both providers can read files today, and Tamra already sees and answers each of these reads (`Kind::Read` in `policy.rs`). That gives the most honest record there is: a skill counts as read when the program really opened it.

```mermaid
flowchart LR
  S[Skill folders] --> R[Registry: find and check]
  R --> V[(Store: exact copies by digest)]
  R --> C[Catalogue, at the start]
  P[Stage, message, design facts] --> Q[Resolver]
  R --> Q
  Q --> A[Attachment to the message]
  C --> G[Assistant's program]
  A --> G
  G -->|reads a file| V
  G -->|tool event| T[Offered and read, in the chat]
```

### 4.2 Parts

| Part | Does | Does not |
| --- | --- | --- |
| Registry | Finds packages, checks them, keeps their state | Choose |
| Store | Keeps an exact copy of each active package by its digest | Change the source |
| Resolver | Gives an ordered list with reasons | Ask a model, know a provider |
| Manager (exists) | Adds the attachment, notes what was offered and read | Decide what is good engineering |
| Policy (exists) | Lets the assistant read the store | Let it read anything else outside the project |
| Provider adapter (exists) | Passes instructions and messages on, as today | Know what a skill is |

The code goes into `crates/tamra/src/skills/`: `package.rs`, `registry.rs`, `store.rs`, `resolver.rs`. The built-in skills are in `crates/tamra/skills/` and are embedded in the program. `tamra-core` and `tamra-kicad` do not know about skills.

`Start.instructions` changes from `&'static str` to `String`, because the catalogue differs between projects. That is the only change to the provider contract. The list of a running conversation stays as it was at its start. If skills change meanwhile, the attachment names the new paths.

### 4.3 The guide gets smaller

`guide.md` keeps what holds for all work in Tamra: tools, plans, saving, diagrams, the six stages with the few rules that hold also when a skill is off or was not read. What it said about each stage today moves into six built-in skills. An assistant that works on parts then does not read about routing.

## 5. Terms

- **Skill:** a folder with `SKILL.md` and optional references, examples and checklists.
- **Source:** where it comes from: `tamra`, `user` or `project`.
- **Id:** source and folder name, such as `tamra/schematic-drawing`.
- **Digest:** SHA-256 over the names and bytes of all files in the package.
- **Role:** what works on a stage, see [improvements.md](improvements.md), section 10. A role names skills. A skill does not make a role.
- **Preferences:** what the user chose for the project, in `docs/preferences.md`. Not a skill.
- **Limit:** a number with a unit that a tool checks, from a fab profile. Not a skill.
- **Evidence:** the result of a tool or a test for one state of the design. Not a skill.

## 6. Package

### 6.1 Layout

```text
schematic-drawing/
  SKILL.md                 what other tools understand too
  tamra.json               what only Tamra needs, optional
  references/labels.md
  checklists/review.md
```

`SKILL.md` follows the open [Agent Skills format](https://agentskills.io/specification), so a skill can be used elsewhere and one from elsewhere can be used here.

### 6.2 `SKILL.md`

```markdown
---
name: schematic-drawing
description: How to draw a KiCad schematic that a person can review. Use when adding or arranging symbols, wires, labels or sheets.
license: GPL-3.0-or-later
---
# Drawing a schematic

...
```

- `name`: 1 to 64 characters, `[a-z0-9]+(-[a-z0-9]+)*`, and the same as the folder.
- `description`: 1 to 1,024 characters. It says what the skill does **and when to use it**, because that is what the assistant chooses by.
- `license`, `compatibility` and `metadata` are shown if they are there.
- `allowed-tools` has no effect. The user is told so, since the author may count on it.
- Double keys and broken front matter make the package invalid. Unknown keys are shown and ignored.

### 6.3 `tamra.json`

```json
{
  "schema": 1,
  "version": "1.0.0",
  "stages": ["schematic"],
  "words": ["schematic", "symbol", "label", "sheet"],
  "when": {},
  "with": ["tamra/power-supply"],
  "conflicts": []
}
```

- `stages`: `brief`, `parts`, `schematic`, `board`, `review`, `files`. They are the ones in `flow.rs`.
- `words`: whole words in the user's message, without regard to case. One may have parts: `usb-c` fits “USB C”.
- `when`: facts of the design that Tamra already knows. The first release has only `copperLayersAtLeast` and `hasBoard`. They hold back what Tamra suggests by stage or words, and nothing that a person asked for.
- An unknown key makes the package invalid here, because a condition that is not understood would be passed over.
- `with`: skills that this one cannot do without. A circle makes all of them invalid. One that cannot be offered is noted as left out, and this one stays.
- `conflicts`: skills that say the opposite.
- `version`: for people. Tamra goes by the digest.

A package without this file is valid. It is in the catalogue, and the assistant can pick it by its description, but Tamra does not suggest it by itself.

The data has a file of its own because `metadata` in the open format is a flat map of texts. Lists inside it would break the format for other tools.

### 6.4 Limits and paths

| Limit | Value |
| --- | --- |
| `SKILL.md` | 20 KB, advised: 10 KB |
| One other file | 256 KB |
| Package | 2 MB, 64 files, 3 levels of folders |
| Active skills | 100 |
| Suggested for one turn | 4 skills, 48 KB of `SKILL.md` together |

- Text is UTF-8. Of other files only PNG, JPEG and SVG are kept, as examples.
- Links, absolute paths, `..`, device files and names that differ only in case make a package invalid.
- Hidden files are skipped. Files that look like programs are kept out of the store, with a warning.

## 7. Sources and trust

| Source | Where | Active |
| --- | --- | --- |
| `tamra` | Embedded in the program | Yes. The user can switch each one off |
| `user` | `skills` in Tamra's state folder, and folders the user added in Settings | Yes, after the user added it |
| `project` | `.tamra/skills/` in the project | **No**, until the user allows it |

**Why a project's skills start switched off.** A KiCad project can be a download. A skill is an instruction to an agent that works on the user's machine, and Tamra already keeps a project's hooks, settings and `AGENTS.md` away from the assistant for that reason. When a project brings skills, the chat says so once: "This project has 2 skills. Read them before you allow them." An approval is for the exact digest and is kept in Tamra's state folder, like the approval of a brief. A changed skill has to be allowed again.

Only `.tamra/skills/` is looked at. A folder `skills/` at the top of a repository is common for other tools and says nothing about Tamra.

**No clash of names.** The source is part of the id, so two skills with the same name can exist side by side. Both are in the list. If a user's or a project's skill is meant to take the place of a built-in one, the user switches the built-in one off.

**What a skill cannot do.** Access levels, approvals and the rule that KiCad files are not edited as text are enforced in Tamra's code. No text in a skill changes them. The catalogue also tells the assistant that skills are advice from different authors, and that the user's message and Tamra's guide go first.

**The provider's own skills.** Claude Code runs with `--disable-slash-commands`, which its documentation says turns off all skills. Codex has its own skills too: from `.agents/skills` and `.codex/skills` in the project and in the user's home folder, and some that come with it. Tried on 31 December 2026 with Codex 0.180.0 and a played model: in Tamra 0.2.0 all of them were listed to the assistant, also those of a downloaded project, and `$name` in a message brought in the whole text. This is closed now. Tamra leaves the list out and switches off each skill that Codex finds when the conversation starts. One limit stays: a skill that is added to a folder while the program runs is not switched off by its path until the next start. `tests/live/codex.mjs` checks both the list and `$name`.

## 8. Registry

A record holds the id, the name, the description, the digest, the source folder, the licence, the state and the reasons for it.

| State | Meaning |
| --- | --- |
| `active` | Checked and offered |
| `off` | Switched off by the user |
| `waiting` | A project's skill that was not allowed yet, or has changed since |
| `invalid` | Broken. The reason names the file, and the line where there is one |

- It looks at the start, when a project opens, when the settings change, and before each turn if a folder has changed.
- A package is read as a whole, checked, copied to the store and only then replaces the old record. A half-saved file leaves the old one in place: the skill stays active with its last good text, and the fault is shown beside it. After a new start there is no such text, and the skill is invalid.
- Only active skills are copied. The user reads one that waits from its folder, and the approval holds for the digest of what was read.
- Two folders of the user may have a skill of the same name. The first one counts, Tamra's own folder before the added ones, and the other is invalid with a reason.
- An invalid skill stays in the list with its reason and is never offered.

**The store** is `skills-store/<digest>/` in Tamra's state folder, readable by the user only. The files are marked read-only. A digest that a conversation still refers to is kept. The others go after 30 days.

## 9. Choosing

### 9.1 Input

The stage, the user's message, the switches of the user, the skills that the project asks for, and the two facts of `when`. Nothing else, and never the content of the design.

The stage is the one the user picked in the strip, else the first that is not done. A question that has nothing to do with a stage may still get that stage's skill offered. It costs a line and is not read if it does not fit.

### 9.2 Order

1. Skills that the user attached to this message.
2. Skills of the role that works on the stage.
3. Skills that the project asks for and the user allowed.
4. Skills whose `stages` and `words` both fit, then `words` alone.
5. `with` of all of these.

Within a step they go by id. Only the skills of a role keep the order that the role gives them, the most important one first, because the list is cut from its end. Skills that are off, invalid or waiting do not take part.

Then the limits of section 6.4 apply. What does not fit is left out as a whole, from the end of the list, and is noted as "left out". It stays in the catalogue, so the assistant can still open it.

If two that were chosen contradict each other, the one further up stays and the other is noted.

Same input, same list. There is no score to tune, and the reason can be given in a few words: "you chose it", "for the Board stage", "the project asks for it", "your message says ‘buck’", "needed by power-supply".

The assistant can also open any skill in the catalogue by itself. That is the second way, and it needs no extra call to a model.

### 9.3 What a project asks for

`.tamra/skills.json`, next to `pages.json`:

```json
{ "schema": 1, "wants": ["tamra/schematic-drawing", "project/house-style"], "off": [] }
```

Tamra reads this file and never writes it. `off` are skills that Tamra should not suggest in this project. The user can still attach one. If a wanted skill is missing, switched off or not allowed, the chat asks before the first turn: "This project asks for ‘house-style’. Allow it, or go on without?" Going on is always possible and is noted in the conversation. A file in a download must not be able to lock the user out.

## 10. Handing over

### 10.1 In the instructions

After the guide, an entry for each active skill with its id, description and path. If the list is longer than 6 KB, descriptions are cut first, then the skills outside the present stages are left out, and the list says how many.

### 10.2 With the message

The workspace spec has the rule that Tamra adds nothing to a prompt that the user cannot see. So the chosen skills are a chip at the message field: "Board: 3 skills". The user can open it, see the exact text, remove a skill or add one.

```text
[Tamra] Stage: Board. Read these first if you have not read them in this conversation:
- tamra/stage-board: <path>/SKILL.md
- tamra/power-supply: <path>/SKILL.md
```

In the Board stage, if the board's rules allow more than the chosen fab can make, the exact arguments for `pcb_rules_plan` follow, with the note to leave them if the message is about something else. This also goes out when no skill is chosen.

It is sent when the stage, the list, a digest or this request is new. Otherwise it is left out, because the assistant has read them already.

After a program has shortened a long conversation by itself, skills may be gone from its context. If the provider reports that, the attachment is sent again with the next message. The same goes for a turn that failed or was stopped, because the assistant may not have got as far as reading.

### 10.3 Reading

`policy.rs` gets one more case: reading a file inside `skills-store/<digest>/` of a digest that was offered in this conversation runs without a question, at every access level. Offered are the skills of the catalogue as well as those of an attachment, and a conversation that is taken up again may also read the older texts that it was given. Reading any other digest asks as before.

Tried on 31 December 2026 on Linux with played models, with a read-only file in a folder of the store:

- **Claude Code 2.1.358** reads with `Read`, and also looks with `Glob` and `Grep`. Tamra gets each as a question with the full path.
- **Codex 0.180.0** reads with a command such as `cat` or `sed`, and gives the full path of each file, also after a `cd` and for two commands in a line. One command with two files, such as `cat a b`, comes without names, so Tamra would ask the user. The catalogue therefore tells the assistant to open one file with each command.
- Both are refused today in a conversation that may only look, so the case in `policy.rs` has to come before that rule.
- Windows was not tried.

### 10.4 If it fails

| What happens | What Tamra does |
| --- | --- |
| The store cannot be written | The turn goes on without skills, with a notice |
| A wanted or attached skill cannot be offered | Asks before the turn starts |
| The assistant does not read what was offered | Shows "not read". No second try |
| A provider cannot read files | It cannot be a provider for design work anyway |

## 11. What the user sees

**In the chat**, one line for each turn: "Skills: 2 read, 1 not read". It opens to a list with the reason, the source, the version and digest, and a button to read the text. The words are "offered", "read" and "not read". Tamra never says "applied" or "followed".

**In Settings, "Skills"**: the list with search, source, state and reason, a switch for each, "Add a folder", and the text of each skill. A project's skills are in a group of their own with "Allow".

The switch "Suggest skills by itself" turns off steps 2 to 4 of section 9.2. The catalogue stays.

**Settings** in `settings.json`, with defaults, so that old files still work:

```json
{ "skills": { "suggest": true, "folders": [], "off": ["tamra/usb-connector"] } }
```

**API** under `/api/v1/skills`: `GET` for the list, `GET /{source}/{name}` for the text, `POST /{source}/{name}` to switch or allow by digest, `POST /folders` to add or remove a folder, `POST /suggest` for the switch, `POST /choose` for what would go with a message, `GET /copies/{digest}` for the exact text that a turn was given. A page can only name skills, never paths to read.

**Event** `skills` in the conversation: what was offered, with digest and reason, and what was left out. What was read follows from the tool events and is not stored twice.

## 12. Engineering content

### 12.1 Four things that must stay apart

| | Example | Where it lives | Who checks it |
| --- | --- | --- | --- |
| Advice | "Place the input capacitor before anything else around a buck converter" | Skill | A person or the reviewer |
| Preference | "No part smaller than 0603" | `docs/preferences.md` | The reviewer |
| Limit | "Gap at least 0.15 mm" | Fab profile, as KiCad rules | KiCad's DRC |
| Evidence | "DRC: 0 errors, board hash …" | Check results, journal | The tool that made it |

The original draft had rule files inside skills. They are left out for now. Limits come from the fab profiles in [improvements.md](improvements.md), section 7, and one place for limits is enough: two would disagree one day. Skills refer to "the limits of the fab" and give no number for them.

### 12.2 How to write one

- Say what to do, in which order, and how to see that it is done. Leave out what a model knows anyway.
- Give a reason with each rule, so that the assistant can tell when it does not apply.
- Give a number only with its unit, its condition and its source. Prefer the formula or "see the datasheet, section Layout".
- Name the tools of `kicad-ai-mcp` where a step needs one.
- End with a checklist of things that can be looked at in the design.
- Name a standard by title, edition and clause where it matters, and say when the original has to be read. Do not repeat its text.
- Never write "compliant", "certified" or "safe". A design is not that because of a skill, and not because DRC passed.

All built-in skills are written for Tamra. Datasheets, application notes and the user's own boards are the sources. No text is taken from other collections of skills.

### 12.3 The first built-in skills

Six for the stages, which take over what `guide.md` says today:

`stage-brief`, `stage-parts`, `stage-schematic`, `stage-board`, `stage-review`, `stage-files`

Six for topics, chosen by what went wrong in the first run and what nearly every small board needs:

| Skill | What it is about |
| --- | --- |
| `schematic-drawing` | Signals from left to right, supply on top, one block for each function, capacitors at the pin they serve, labels instead of long wires, no text over text, when to use a new sheet |
| `power-supply` | Choice of regulator, dissipation, capacitors under DC bias, inrush, order of supplies, the hot loop of a switching regulator, power budget |
| `decoupling-ground` | Which capacitor at which pin, the way of the current, solid ground, vias at the pad, no slot under a fast signal |
| `usb-connector` | USB-C resistors, protection near the connector, pair routing and how much it matters at which speed, shield |
| `radio-module` | Antenna at the edge, keep-out on all layers, ground around it, a check that the keep-out is still there after each move |
| `first-board` | Test points, programming connector, LED and jumper options, what goes into the bring-up sheet |

### 12.4 Does a skill help?

A skill costs context in every turn that reads it, so it has to earn its place. Each topic skill has a small trial in `tests/skills/`: a starting project, a prompt, and results that a tool can count, such as overlapping texts, the distance from capacitor to pin, or findings of `sch_review`.

It runs by hand three times with the skill and three times without. A skill that shows no difference is rewritten or left out. The numbers go into the pull request that adds it.

## 13. One turn

1. The user writes a message. The chip shows the skills that Tamra suggests, and changes with the stage and the text.
2. On sending, the registry looks for changed folders, and the list is fixed.
3. If something that the user or the project wants is missing, Tamra asks.
4. The packages are in the store. The `skills` event is written.
5. The message goes out with the attachment, if there is something new.
6. The assistant reads the files. Tamra allows and notes each read.
7. The work goes on as today, with plans and approvals.
8. Edits to a skill during the turn have no effect on it.

A turn belongs to the project in which it began, as today: opening another project asks first and stops the turn.

## 14. Security

| Threat | Answer |
| --- | --- |
| A downloaded project brings a skill with bad instructions | Off until the user allows its exact text |
| A skill asks for more rights, or says "do not ask the user" | Access and approvals are decided in code |
| A skill leads the assistant to files elsewhere | Only offered digests are read without a question. All else asks |
| A path or a link leads out of the package | The package is invalid. The copy in the store has no links |
| A file changes between check and use | What was checked is copied, and the copy is used |
| A huge or strange package slows Tamra | Limits are checked while reading, and reading happens off the main thread |
| A skill holds secrets, or one gets into a log | Logs have ids, digests, sizes and codes, and no text |
| A skill in the provider's own folders goes past Tamra | See section 7. A test for each provider puts one there and looks for it |

Skills that the user allowed are sent to the provider when they are read, like the rest of the project's content. The user guide says so.

## 15. Errors

`skill-invalid`, `skill-missing`, `skill-changed`, `skill-limit`, `skills-unavailable`. Each has a sentence that says what to do, as in section 14 of the workspace spec.

## 16. Speed

Opening a project must not wait for skills. Looking through 100 packages of usual size should take less than half a second, and choosing should not be felt. These are aims to measure, and the limits of section 6.4 hold in any case.

## 17. New dependency

Front matter is YAML, which Tamra does not read today. The crate is `serde-saphyr`: it is maintained, has a licence listed in `about.toml`, refuses double keys at any depth, names the line of a fault, and can be told to refuse tags it does not know. Only the block between the two `---` lines goes to it, at most 8 KB.

`tamra.json` and `.tamra/skills.json` need nothing new.

## 18. Tests

- **Packages:** good and broken ones, limits, line endings, Unicode, unknown keys, links, `..`, names that differ in case on Windows and macOS.
- **Resolver:** a table of inputs and lists, circles, conflicts, limits, and the same result for a shuffled folder listing.
- **Store and policy:** a changed file gives a new digest, an offered one can be read in "Look", another one asks.
- **Trust:** a project's skill is off, is allowed by digest, and is off again after a change.
- **Fake provider in CI:** offer, read, not read, a stage that changes, resume.
- **Real programs** (`tests/live/claude.mjs`, `codex.mjs`): the attachment arrives, the read passes without a click, and a skill planted in the provider's own folders and in the project does not reach the conversation.
- **No skills at all:** everything works as in 0.2.0.

## 19. Steps

| Step | Content | Done when |
| --- | --- | --- |
| S0. Trial | The provider's own skills in Codex; reading from the store with both programs | Written down with the versions |
| S1. Packages | Format, checks, registry, store, built-in source | Broken packages give a reason, and nothing of them is offered |
| S2. Choosing and handing over | Resolver, catalogue, attachment, policy, event | Both programs read an offered skill without a click, and the chat shows it |
| S3. First skills | The six stage skills, a shorter guide | A conversation works as before with less in the first turn |
| S4. Interface | Chip, line in the chat, Settings, user folders, project skills with "Allow" | A user can see why a skill was chosen and switch it off |
| S5. Topic skills | Six skills with their trials | Each shows a difference that can be counted |

[next-release-plan.md](next-release-plan.md) puts them in order with the improvements.

## 20. Done

1. Built-in, user and project skills are found, and their state can be seen.
2. The same input gives the same list, with a reason for each skill.
3. Claude Code and Codex get the same skills without skill code in their adapters.
4. The chat tells offered from read, and never claims more.
5. A turn keeps the exact text it was given, whatever happens to the files.
6. A downloaded project cannot bring instructions in without a click.
7. No skill changes what the assistant may do.
8. Advice, preferences, limits and evidence stay in their own places.
9. Tamra without skills works as before.

## 21. Later

- Limits in skills, once there is a need that fab profiles do not cover, with a tool that checks each kind.
- Skills of an organisation, and from git with a fixed revision and a check.
- Roles that users shape themselves.
- Handing skills over in a provider's own way, if that shows a clear gain. The registry stays the only source.

## 22. What changed from the first draft

The goal, the split between advice and evidence, the fixed choice without a model, progressive loading, digests, safe paths and "no false compliance" are kept. These parts changed:

| First draft | Now | Why |
| --- | --- | --- |
| Context is put together anew for each turn and injected through the adapter (`AgentContext`, adapter capabilities) | Catalogue at the start, attachment to the message, files that the assistant reads | Both programs take instructions only when they start. The adapters stay as they are, and "read" becomes a fact |
| Budgets in tokens with a report for each section | Four fixed limits in bytes | Only what is opened costs tokens, and each provider counts them differently |
| A project's skills are found in `.tamra/skills/` and `skills/` and are active | Only `.tamra/skills/`, and off until allowed | A download could otherwise instruct the assistant. The workspace spec already keeps a project's settings out |
| A missing required skill blocks the start | Tamra asks, and the user can go on | A file in a download must not lock the user out |
| Ids set by the author, clashes settled by pins and order | The source is part of the id | Clashes cannot happen, and a project cannot pass as a built-in skill |
| Nested Tamra data in `metadata`, rules as YAML | `tamra.json` beside `SKILL.md` | The open format allows only flat texts in `metadata` |
| Project policy as TOML | `.tamra/skills.json` | Tamra keeps `.tamra/pages.json` already and needs no new parser |
| Task types, tags, domains, priority, `recommends` | Stages and words | Tamra knows six stages. More fields would need tuning that nobody can explain |
| Rule files in skills, enforced through tools (phase 5) | Later. Limits come from fab profiles | One source for a limit |
| A project profile in `preferences/design-profile.md` | `docs/preferences.md` | It exists since 0.2.0 |
| Provider-native skills (phase 6) | Later. Their own skills are kept out | Claude Code's are switched off on purpose. Those of Codex are off since the trial, see section 7 |
| No list of skills to ship, no test of their use | Twelve skills, each topic with a trial | The engine is worth what the skills are worth |
| "Applied skills" in the interface | "Offered", "read", "not read" | It says what is known, as the draft's own section 1 asks for |
| A reference to "the linked conversation" | Removed | A reader of the repository cannot open it |

## 23. Sources

Read on 31 December 2026.

- [Agent Skills specification](https://agentskills.io/specification)
- [Claude Code, command line](https://code.claude.com/docs/en/cli-reference): `--disable-slash-commands`, `--append-system-prompt-file`
- [Codex, skills](https://learn.chatgpt.com/docs/build-skills): where it looks for them
- Tamra 0.2.0: `agent/mod.rs`, `agent/policy.rs`, `agent/manager.rs`, `providers/claude`, `providers/codex`, `flow.rs`
