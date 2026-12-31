---
name: stage-schematic
description: How to go from the approved parts to a checked schematic with the tools of kicad-ai-mcp. Use in the Schematic stage, or when a circuit is added or changed.
license: GPL-3.0-or-later
---
# Schematic

## Order of work

1. Read `docs/brief.md` and `docs/parts.md`. The parts there are approved. If one does not work out, say so and change the list first.
2. Get symbols and footprints that KiCad lacks with `lib_import_plan`. Compare every pin with the datasheet: number, name and electrical type. A wrong pin here is the most expensive mistake of the whole design, and no later check finds it.
3. Decide the sheets. Use one for each block if the design does not fit on one page that can be read well.
4. Draw one block at a time with `sch_plan_changes`, supply first. Each block is one plan that can be judged alone, and it is complete: decoupling, pull-ups, protection and test points as the datasheet asks for.
5. Give each part its value, footprint, manufacturer's number and supplier's number at once.
6. Run `sch_run_erc` after each block and not only at the end. A fault is easier to find among ten new parts than among a hundred.
7. Look at the result with `sch_render`, and clean up before the next block.

The page size and title block are the user's, who sets them in Tamra for all sheets. Do not change them with `sch_page_plan` unless asked. After adding a sheet, say that saving “Project settings” in the File menu gives it the project's page.

## For each chip, go through its pins

- Each supply pin has its supply and its capacitors.
- Each input has a defined level at all times, also while the processor starts and its pins float. Reset, enable, boot and address pins need special care.
- Each open-drain line, such as I2C, has one pair of pull-ups, to the right supply.
- Each unused pin is treated as the datasheet says: open with a no-connect mark, or tied.
- Pins that decide how a processor starts are free of circuits that pull them the wrong way.

## Checks

Run `sch_run_erc` and `sch_review`, and repair what they find. Do not hide a finding with a flag unless it is certain, and then say why. A `PWR_FLAG` belongs where power really enters the design.

ERC knows pin types and connections. It does not know whether the circuit does what the brief says. So compare each block with the reference circuit in the datasheet, and say what differs and why.

## Before you stop

- ERC has no errors, and each warning that is left has a reason that you can name.
- Every part has a value, a footprint and a part number.
- Each requirement of the brief can be pointed to in the drawing.
- It is saved.

Tell the user which decisions deserve a look: what you assumed, and what you could not check.
