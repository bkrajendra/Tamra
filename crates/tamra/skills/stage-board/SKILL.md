---
name: stage-board
description: How to lay out a board step by step from the schematic to a clean design rule check. Use in the Board stage, or when parts are placed, tracks are routed or a pour is changed.
license: GPL-3.0-or-later
---
# Board

Placement decides most of what a board will be. Good placement routes easily, and no router repairs a bad one. So take the time there.

## Order of work

Each step is a plan of its own.

1. **Bring the parts over** with `pcb_update_from_schematic_plan`.
2. **The size.** Work it out from the area of the parts, the connectors at the edges, the mounting holes and room for the tracks, within any limit in the brief. Tell the user the width and height in the units they chose, in a sentence why, and what a smaller or larger board would change. Then stop and ask whether it fits or should change. Do not plan the outline before the answer.
3. **Outline, mounting holes, stackup and rules.** Set the limits of the fab with `pcb_rules_plan` before anything is routed. If Tamra gave you the arguments for the chosen fab, use exactly those. Otherwise take the limits from the fab's own page and name it. Say what each group of nets needs with `pcb_intent_plan`: current, impedance, pairs.
4. **Placement.** First what the case and the cables fix: connectors, buttons, displays, holes, antennas. Then the main parts, turned so that their connections cross as little as possible. Then each decoupling capacitor at its pin. Then the rest near what it belongs to. Look at it with `pcb_render`.
5. **Critical nets by hand:** the loops of switching regulators, supplies, crystals, USB and other pairs, antenna feeds. Lock them.
6. **The rest** with `pcb_autoroute_plan` if Freerouting is there, else with `pcb_route_plan`.
7. **Ground pours and stitching,** then the texts on the silkscreen.

If routing gets stuck, go back to placement. Moving two parts is better than ten vias.

## How to decide

- **Two or four layers.** Two are cheaper and enough for slow signals and few parts. Four give a whole layer of ground, which makes radio, USB, switching regulators and dense processors much easier. State the price difference for the brief's quantity if you suggest four.
- **Track width.** Work it out from the current, the copper and the allowed rise in temperature, with `pcb_estimate` or `pcb_intent_plan`. Do not take a width from habit.
- **Ground.** On two layers, keep the bottom as ground as far as possible, and make each track there short.
- **Heat.** A hot part gives its heat to copper. Give its pad vias and area, and keep electrolytic capacitors, sensors and batteries away from it.
- **Assembly.** Keep a border free of parts at the edge, as the manufacturer asks. Leave room for a soldering iron around parts that may need repair.
- **Marks.** Pin 1, polarity, connector names, the board's name and revision have to be readable after assembly.

## Checks

Run `pcb_run_drc` and `pcb_review` after placement, after the critical nets and at the end. No net may be left unrouted.

DRC knows distances and connections. It does not know that a capacitor is far from its pin, or that a loop is large. Look for that yourself.

## Before you stop

- DRC has no errors under the manufacturer's limits, and nothing is unrouted.
- Every connector can be plugged in, and nothing is in the way of its cable.
- Mounting holes keep their distance to copper, with room for the head of the screw.
- It is saved.
