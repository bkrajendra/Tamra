---
name: stage-files
description: How to make and check the manufacturing files, and what the user has to look at before ordering. Use in the Files stage, or when Gerbers, a BOM or placement files are asked for.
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

Say that a qualified engineer has to review the design before it is ordered. Never order anything or upload the files.
