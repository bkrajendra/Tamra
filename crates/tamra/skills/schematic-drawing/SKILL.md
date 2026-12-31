---
name: schematic-drawing
description: How to draw a KiCad schematic that a person can review at a glance. Use when adding or arranging symbols, wires, labels, notes or sheets, or when a schematic is hard to read.
license: GPL-3.0-or-later
---
# Drawing a schematic

A schematic is read far more often than it is drawn: at the review, at the bench and when somebody changes it in two years. A correct netlist in a drawing that nobody can follow hides its mistakes.

## The picture

- **Signals run from left to right.** Inputs and connectors that bring something in are on the left, outputs on the right. The reader then knows the direction without looking for it.
- **Higher voltages are on top, ground is at the bottom.** Supply symbols point up, ground symbols point down.
- **One block for each function**, such as "Supply 3.3 V" or "Temperature sensor", with free space around it. Put a titled box around it with `sch_draw_plan`.
- **Small parts stand with the pin they serve.** A decoupling capacitor belongs beside the supply pin of its chip, a pull-up at its line, a series resistor at the pin that drives it. A row of capacitors in a corner tells nobody where they go on the board.
- **Draw known circuits in their known form:** a divider upright, a feedback path around its amplifier, a crystal between its two capacitors. The reader knows these shapes, and sees a deviation at once.

## Wires and names

- Draw a wire inside a block. Between blocks use a label with a name that says what the signal does. Long wires across the page are hard to follow.
- Do not replace all wires by labels either. A block in which nothing is joined has to be read like a list.
- Name nets for their function: `MOTOR_EN`, `I2C_SDA`. Mark signals that are active when low in one way for the whole design, for example `RESET_N`.
- Give a supply its voltage in the name: `+3V3`, `+5V`. Two supplies of the same voltage get different names, such as `+3V3` and `+3V3A`.
- Never let four wires meet in one point. Move one, so that there are two joints with three wires. A missing dot is then no question.
- Do not lead a wire through a symbol or over a text.
- Keep everything on the grid of 1.27 mm (50 mil), which KiCad's own symbols use. A pin beside the grid looks joined and is not.

## Text

- No text over another text, a wire or a symbol. Reference and value stand close to their part, all in the same direction.
- Write a note where a reader would ask "why": a value that was worked out, a pin that has to float, a jumper and what it does. One line with the formula is enough.
- Mark what is special for the board: "place at pin 7", "90 ohm pair", "2 A". The person who does the layout reads this drawing.
- Parts that are not fitted say so.

## Sheets

- One page is right as long as it can be read at its printed size without crowding.
- Otherwise use one sheet for each block of the brief. The root sheet then shows the blocks and how they connect, like a diagram.
- Pins of a sheet go left for inputs and right for outputs, like those of a chip.

## With the tools

1. `sch_plan_changes` draws a block. Keep it to about 15 parts, so that the result can be judged.
2. `sch_describe_layout` tells where everything is. Move parts with `sch_arrange_plan` and join them again with `sch_reconnect_plan` or `sch_wire_plan`.
3. For a whole sheet that is a mess, `sch_tidy_plan` with `near` for capacitors and their chips and `keep` for what is good.
4. `sch_declutter_plan` for texts, at the end, because each move makes new collisions. It can miss labels that lie over each other.
5. `sch_render`, and look at the picture. This is the step that counts. Repeat until the list below holds.

## Look at the picture

- [ ] Can you tell in ten seconds what each block does, and where power enters?
- [ ] Is each decoupling capacitor beside its chip, and joined to the pin by a short wire?
- [ ] Does no text touch another text, a wire or a symbol? Zoom in on the crowded places.
- [ ] Does every label occur at least twice, spelled the same way?
- [ ] Are there no points where four wires meet, and no wires through symbols?
- [ ] Is there free space between the blocks?
