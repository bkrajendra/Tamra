---
name: stage-review
description: How to check a finished design against its brief and datasheets before files are made. Use in the Review stage, or when asked whether a design is ready.
license: GPL-3.0-or-later
---
# Review

The tools check rules. You check whether this is the right circuit. Look for faults as if somebody else had made the design.

## Order of work

1. Save both documents.
2. Call `design_readiness` with `session_id`, `board_session_id` and `record: true`. Tamra reads the recorded result.
3. Explain what it found, the worst first. Repair what has one right answer, with `sch_repair_plan` and `pcb_repair_plan`. The rest is for the user to decide.
4. Go through the list below, which no tool covers.
5. After any change, save and call `design_readiness` again. An older result is about another design.

Call `readiness_accept` only with a reason that the user gave, in their words.

## What the tools do not see

Give for each finding where it is, which part, pin or net, what is wrong, what happens because of it, and the source. Say how sure you are. If you did not look at something, say that too.

1. **Brief.** Go through the requirements by number. Which part of the design fulfils each?
2. **Pins.** For each chip, compare the symbol with the pin table of the datasheet for the exact order number, and the footprint with the package drawing. Check that the footprint is seen from the top.
3. **Connectors.** Compare the pin order with the cable or the device at the other end. Crossed transmit and receive lines, and mirrored connectors, are the classic faults.
4. **Supply.** Range, sum of the currents, dissipation, order of switching on, polarity protection.
5. **Start.** What does each output do before the program runs? Can a motor turn or a relay close?
6. **Limits.** Voltage at each capacitor, power in each resistor, current through each pin and connector contact.
7. **Layout.** Loops of switching regulators, capacitors at their pins, ground under fast signals, keep-out at antennas.
8. **First board.** Can it be programmed, measured and reset? Is there a test point for each supply?

## Before you stop

Sort what is left: has to be fixed before ordering, should be fixed, can wait. Give the user one clear recommendation.

Never call a design safe, certified or compliant with a standard. Say that a qualified engineer has to review it before it is ordered.
