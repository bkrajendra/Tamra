# Tamra 0.3.0: decisions taken on the way

Rajendra asked on 31 December 2026 that critical decisions are taken during the work and noted here for a later review. The newest is at the end.

| # | Date | Decision | Why | How to turn it back |
| --- | --- | --- | --- | --- |
| 1 | 31 Dec 2026 | No separate agent for each stage. One conversation changes its role, and only the reviewer is an agent of its own. **Decided by Rajendra** | Cost and lost context, see [improvements.md](improvements.md), section 10 | Roles are data, so a role can be given a program of its own later |
| 2 | 31 Dec 2026 | Skills inside a project are off until the user allows their exact text | A downloaded project could otherwise instruct the assistant | One rule in the registry |
| 3 | 31 Dec 2026 | PCB Power is the first Indian fab profile | It publishes its limits for rigid boards | Profiles are files. Add or replace one |
| 4 | 31 Dec 2026 | A change stays two calls, plan and apply, instead of one | Approval comes before a tool runs. With one call the user would approve before the checked plan exists | Needs another way to ask for approval |
| 5 | 31 Dec 2026 | Task pull requests are merged after a review against the plan and a green CI, without a question for each | Read from "review yourself for docs and each tasks" and "review later" | Say so, and each one waits again |
| 6 | 31 Dec 2026 | Codex's own skills are off inside Tamra, also those that the user made for Codex | A downloaded project's skills reached the assistant in 0.2.0 (trial 0.3). Claude Code's are off already, so both assistants behave alike | Remove `skills` from the conversation's settings in `providers/codex/mod.rs`. To allow only the user's own, keep those with the scope `user` on |
| 7 | 31 Dec 2026 | If the sheets of a schematic cannot be found, because it is broken or has an old format, the snapshot takes every sheet file below the project's folder and says so, instead of failing | A broken schematic is when a way back is needed most. Failing would make "Edit" refuse to repair it | `kept_files` in `tamra-kicad/src/keep.rs` |
| 11 | 31 Dec 2026 | CI on macOS runs only when the version changes, or by hand. **Decided by Rajendra**, who said to use their Mac until the final release | GitHub had no Mac free, and pull requests waited for it | The job `systems` in `.github/workflows/ci.yml` |
| 20 | 31 Dec 2026 | `serde-saphyr` reads the front matter of skills | Maintained, MIT or Apache-2.0, refuses double keys and unknown tags, names the line. It brings 11 more small crates. The better known `serde_yaml` family is no longer maintained or has had no release since 2024 | Used in one function, `parse` in `skills/package.rs` |
| 21 | 31 Dec 2026 | If a skill needs another one that is off or missing, it is still offered, and the other is noted as left out | A skill is advice. Losing a whole stage's method because one topic was switched off would be worse | One rule in `needed` in `skills/resolver.rs` |
| 22 | 31 Dec 2026 | `off` in a project's `skills.json` only stops suggestions. The user can still attach such a skill | A file in a download should not take a skill away from the user | `off_here` in `skills/resolver.rs` |
| 23 | 31 Dec 2026 | A skill that breaks while Tamra runs stays active with its last good text, and the fault is shown | It is usually half saved. For a project's skill this is still the text that the user allowed | `good` in `skills/registry.rs` |
| 24 | 31 Dec 2026 | An unknown key in `tamra.json` makes the skill invalid, where the front matter only gets a warning | A condition that is not understood would lead to wrong suggestions. `schema` leaves room for new keys | `deny_unknown_fields` in `skills/package.rs` |
| 25 | 31 Dec 2026 | The skills of a role are offered in the order that the role gives them, not by name | The list is cut from its end. By name, the skill of the stage itself would be the first to go | One loop in `choose` in `skills/resolver.rs` |
| 40 | 31 Dec 2026 | kicad-ai-mcp gets `--tools <groups>`: only the named groups are served, the rest is refused | The reviewer (4.1) needs a closed set of tools that only read. Codex can be given fewer descriptions with it if it needs that, see 50 | Leave the option out, then all tools are served |
| 41 | 31 Dec 2026 | The group `review` has no plans and no reloads, refuses every write, and goes with no other group | A reviewer that can plan starts to design. A reload can drop unsaved work | The list in `tool_groups.rs` |
| 42 | 31 Dec 2026 | "New findings" means new since just before the apply, and ERC or DRC runs twice for it | A check from earlier may be of another state. It costs a few seconds for each apply that asks for it | `apply_then` in `apply_tools.rs` |
| 43 | 31 Dec 2026 | The order is apply, verify, save, check. A new ERC or DRC error is reported but undoes nothing. A change that did not verify is not saved | Half-finished designs have errors for good reasons, and undo exists. A wrong change should not reach the file | The order in `finish` in `apply_tools.rs` |
| 44 | 31 Dec 2026 | With `save`, a board's pours are refilled first | DRC looks at fresh pours, so the saved file must hold the same | `save_target` in `apply_tools.rs` |
| 45 | 31 Dec 2026 | A package made from a board with unsaved changes has no hash for the board, with the reason, and is not refused | Making files from an open board works today and stays possible. Tamra can ask for a save before "I sent these files" (3.7) | Refuse in `fab_snapshot` in `fab_tools.rs` |
| 46 | 31 Dec 2026 | Missing layers, holes that do not fit and another outline are always refused. Only a difference between BOM and placement file can be accepted by the user | The first three make a wrong board. The last can be on purpose, such as parts soldered by hand | `package parts` in `fab_tools.rs` |
| 47 | 31 Dec 2026 | The BOM names every part (`R1,R2,R3`) and no longer ranges (`R1-R3`) | The check needs each part, and a range can hide a missing one | `--ref-range-delimiter` in `export.rs` |
| 48 | 31 Dec 2026 | 3.1, 3.2 and 3.6 are one pull request in thingsvu-tools, against the rule of one for each task | They share the hashes, the handling of calls and the copies that ERC and DRC run on | Nothing to turn back |
| 50 | 1 Jan 2027 | Claude Code loads tool descriptions when it needs them, instead of shorter descriptions in `kicad-ai-mcp` | Trial 0.2: the first turn falls from 99,000 to 16,000 tokens with one more allowed tool. Shorter texts would save less and could make the tools harder to use | Take `ToolSearch` off the list in `providers/claude/mod.rs` |

## Open faults in kicad-ai-mcp

Found in trial 0.1 and not part of a task yet:

- No tool finds or repairs an antenna keep-out that version 0.25.0 or older put in the wrong place. `pcb_footprint_update_plan` says that the module matches its library copy.
- The SHT40 footprint counts as different from its library also after the update from the library, in KiCad's own DRC too, so the verdict stays "candidate".
