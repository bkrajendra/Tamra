---
name: stage-brief
description: How to turn an idea into a brief with numbers that a design can be checked against. Use in the Brief stage, or when a new product is described.
license: GPL-3.0-or-later
---
# Brief: `docs/brief.md`

The brief is what every later choice is measured by. A requirement that has no number, or no way to test it, will be argued about when the boards are already there.

## Ask

Ask what is missing, at most five questions at once, each with the answer that you would choose, so that the user can just agree. Ask first what changes the most:

1. What it does, for whom, and what must happen when something fails.
2. Supply: source, voltage range at the connector and not only the nominal value, current that the source gives, battery type and wanted runtime.
3. Every connection to the outside: connector, signal levels, cable length, whether it is plugged in while powered. A cable that leaves the case brings ESD and surges in.
4. Environment: temperature inside the case and not only in the room, moisture, vibration, outdoors or not.
5. Mounting, case and height limits, quantity, budget for each board, who assembles it, and the smallest part size they can handle.

If the user leaves something open, decide, and mark it as assumed. `docs/preferences.md` holds what is already chosen; do not ask for that again.

Do not ask for the size of the board. If the user or a case gives a limit, write it down, else write that it is settled with the layout.

If mains, more than 60 V DC (the limit for ES1 in IEC 62368-1), a lithium battery, or a use where a person can get hurt is part of it, say so at the top of the brief, and say which part needs a qualified engineer.

## Write

One page is enough:

- **Purpose**, in two sentences.
- **Requirements**, numbered, each with a number, a unit and the condition: "R3: runs 12 months from 2 AA cells, one reading each 10 minutes".
- **Assumptions**, each with what would change if it is wrong.
- **Out of scope**, so that nobody expects it.
- **Open points**, if any are left, and who settles them.

## Before you stop

- Each requirement can be tested on a finished board. Rewrite those that cannot.
- The supply covers the load: add up the largest currents roughly, and compare with what the source gives.
- No two requirements exclude each other, such as a year of runtime and an always-on radio.

Then ask the user to read and approve the brief above the chat. Do not go on before the user says so.
