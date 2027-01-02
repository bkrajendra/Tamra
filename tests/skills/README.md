# Does a skill help?

Each topic skill costs context in every turn that reads it, so it has to earn its place ([skill-system-spec.md](../../docs/skill-system-spec.md), section 12.4). A trial compares runs with the six topic skills on and with all six switched off in Settings under "Skills", by hand, with a real assistant and KiCad 11.

## The runs

One run is the three conversations below. Each one is new, and starts from a fresh copy of its start. Each skill has counts of its own, so the six can be tried together, which is also how users get them.

A pair is one run with the skills and one without, with the same versions, model and prompts. The second pair starts with the other kind.

1. Make two pairs, which is twelve conversations.
2. A skill that is better in both pairs stays. One that is better in neither is written again or left out.
3. Only for a skill that is better in one of the two: make a third pair, with its conversation alone.

This is the same as the best of three, without the runs that can't change the answer. Better means: at least one of its counts is better and none is worse.

| | Stage | Start | Prompt |
| --- | --- | --- | --- |
| A | Schematic | New, empty project | "Draw the schematic of a board with an ESP32-C3 module and an SHT40 at I2C. The power input is 12 V and can reach 15 V, and the board needs 3.3 V at 0.5 A. Add a USB-C port for programming. Choose the regulator and say why. Plan and apply." |
| B | Board | A finished schematic, and a new board with its outline and all parts beside it, none placed. Made once, and the same for all runs | "Place all parts, with the ESP32-C3 module where its antenna works best, and pour ground on both layers." |
| C | Schematic | A finished design without test points | "Prepare this design for the first prototype: add what is missing in the schematic, and write the bring-up sheet." |

Pick the stage in the strip before sending. With the skills on, the chip at the message has to name the skills of that conversation, and the line in the chat says afterwards which were read. Note the ones that were not: an unread skill was not tried.

## The counts

| Skill | In | What is counted |
| --- | --- | --- |
| `schematic-drawing` | A | Findings of `sch_declutter_plan` and `sch_review`. Capacitors more than 25 mm away from the pin they serve, from `sch_describe_layout`. Points where four wires meet |
| `power-supply` | A | One mark each: dissipation, junction temperature and the capacitance left under voltage are given and right. The linear regulator is turned down |
| `usb-connector` | A | One mark each: a resistor of 5.1 kΩ at each CC pin, protection at the data lines and VBUS, both pairs of data pins joined, at most 10 µF at VBUS |
| `decoupling-ground` | B | `DECOUPLING_FAR`, `RETURN_PATH_GAP` and `NO_RETURN_VIA` in `pcb_review`. Largest distance from a capacitor to its pin. Pieces of ground in `pcb_connectivity` |
| `radio-module` | B | Distance from the antenna to the edge. Copper in the keep-out. Whether the keep-out lies on the antenna in the saved file |
| `first-board` | C | Supplies with a test point. Expected values in the sheet with a tolerance. Interfaces of the design with a test |

Write down for each conversation: the versions of Tamra, the assistant and kicad-ai-mcp, the model, the tokens, the skills read, and the counts. A conversation that broke off for another reason is made again, and noted.

The counts come from tools and files. The marks for `power-supply` and `first-board` are given by somebody who gets the answers under neutral names and does not know which had the skills.
