---
name: stage-parts
description: How to choose the parts of a design and prove the choice, with stock, limits, an alternative and a power budget. Use in the Parts stage, or when a part is chosen or replaced.
license: GPL-3.0-or-later
---
# Parts: `docs/parts.md`

## Order of work

1. Break the brief into blocks: supply, processor, each sensor and output, each connector, protection, programming.
2. Choose the part that limits the others first, often the processor or the radio. Then its supply, then the rest.
3. Look for each main part with `pcbparts`: stock and price now, package, life cycle. Prefer parts that are active, in stock at more than one supplier, and already have a symbol and footprint in KiCad.
4. Get the datasheet of each main part with `datasheet_get`, so that it stays with the project, and read it with `datasheet_read`. If the maker's site refuses, ask the user to save the PDF in `docs/datasheets`. Take from it the supply range, the largest current, the absolute maximum ratings, the reference circuit and the layout advice. Name the file and the page.
5. Name one alternative for each part that is not a common one. Say whether it has the same pins, or what would change.

Never invent a part number, a price, a stock or a value. If you did not open the datasheet, write "not checked" beside the value.

## What often goes wrong

- **Levels.** An output of 3.3 V may not count as high at an input of a 5 V part. Compare the guaranteed output high with the needed input high at the same supply, not the typical values.
- **Variants.** The same family has versions with other pins, voltages or without the memory. Compare the full order number with the ordering table of the datasheet.
- **Package.** The footprint has to match the package drawing for that order number, not the family.
- **Ratings.** Use a part well below its limits. If you give a margin, say which and why.
- **Capacitors.** The value printed is without voltage. See the maker's curve for the voltage it will see.
- **Assembly.** Keep to the smallest size in the brief. Packages with pads underneath need reflow and are hard to repair by hand.
- **Number of different parts.** One value of resistor instead of three similar ones costs nothing and saves feeders and mistakes.

## Write

A table for each block: part, why this one, manufacturer's number, supplier's number, price at the brief's quantity, stock with the date, alternative.

Add the **power budget**: a table with each load, its typical and its largest current from the datasheet, and the supply it hangs on. Sum up for each supply. Add the losses of each regulator. Compare the result with the source, for the worst case that can really happen at the same time. For a battery, work out the average current from the time in each state, and the runtime from that.

## Before you stop

- Every requirement of the brief has a part that fulfils it.
- Every value has a source or says "not checked".
- The power budget fits with room to spare, and no regulator gets too hot.

Then ask the user to approve the list above the chat.
