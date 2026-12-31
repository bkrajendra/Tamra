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
| 7 | 1 Jan 2027 | Claude Code loads tool descriptions when it needs them, instead of shorter descriptions in `kicad-ai-mcp` | Trial 0.2: the first turn falls from 99,000 to 16,000 tokens with one more allowed tool. Shorter texts would save less and could make the tools harder to use | Take `ToolSearch` off the list in `providers/claude/mod.rs` |
