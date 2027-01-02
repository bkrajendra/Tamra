---
name: stage-files
description: How to make and check the manufacturing files, what the user has to look at before ordering, and how to write the bring-up sheet for the first board. Use in the Files stage, or when Gerbers, a BOM, placement files or a bring-up sheet are asked for.
license: GPL-3.0-or-later
---
# Manufacturing files

## Order of work

1. Save both documents.
2. Look at the last review. If it is not about the design as it is now, run it again first.
3. Call `pcb_fab_package` with the preset for the manufacturer in the brief, and leave `output_dir` at its default, the folder `fab`. Use `accept_problems` only if the user asked for that after seeing the problems.
4. Read the checks report that comes with the files, and tell the user what it says.

If the design changes after this, the files are old. Make them again. Never repair a Gerber file.

## What to tell the user

Say where the files are, and give the numbers that the order form asks for: size, layers, thickness, copper weight, smallest track and gap, smallest hole, finish, and whether the board needs controlled impedance. Take them from the design and not from memory.

Then name what a person has to look at before paying:

- **The drawing in the manufacturer's viewer:** outline, holes, cut-outs, texts that are not mirrored.
- **The placement preview,** if they assemble: the turn of each chip, diode, electrolytic capacitor and connector. Part libraries disagree about the zero position, so this goes wrong even with good files. Name the parts that `pcb_fab_package` turned.
- **The parts list:** the number, not only the value, and the stock on that day.
- **Parts that are not assembled,** and whether that is intended.

For a first board, advise a small number, and to test it before more are made.

## The bring-up sheet: `docs/bring-up.md`

Offer it when the files are made, and write it if the user agrees. Someone who has the board, a meter and a supply with a current limit has to be able to follow it without this chat. Take every value from the design, its parts list and the datasheets, and name the source. Write "not checked" where you have none.

Write the steps in this order, each with what to do, what to expect with a tolerance, and what to suspect otherwise:

1. **Look,** without power: turn of chips, diodes, electrolytic capacitors and connectors, solder bridges, missing parts.
2. **Measure resistance,** without power: each supply net to ground, by the name of its test point or part pin. Say what to expect from the parts on the net: a processor core supply or a heater can be a few ohms and healthy. Charging capacitors make the value climb. Suspect a short where the value is far below what the parts explain, stays near zero, or differs between two boards.
3. **First power,** with nothing else connected: the voltage to set, and a current limit with the sum that you got it from: what the board draws at start with its processor empty, with some margin, and below what the weakest part in the path may carry. The supply may limit for a moment while capacitors charge. Switch off if it still limits after about a second, if the voltage does not come up, or if a part gets hot.
4. **Supplies,** in the order in which they start: a table with net, where to measure, expected voltage, lowest and highest from the regulator's and the divider's tolerances.
5. **Clock, reset and boot pins:** the level of each while the board starts.
6. **First program:** how to connect, and the smallest program that proves that the processor runs.
7. **Each interface by itself:** one test with a clear pass or fail, such as the address that a sensor answers to.
8. **Under load:** the largest current, for how long, and which parts to check for heat.

If the sheet is there already and the design changed since, go through all its values when you make the files again, and correct them. An old voltage or current limit can destroy a new board. Write at its top on which day it was compared with the design, also if nothing had to change.

Leave room for the measured value in each table. Warn first of anything on the board that can hurt: mains, lithium cells, charged capacitors, heaters, motors.

Say that a qualified engineer has to review the design before it is ordered. Never order anything or upload the files.
