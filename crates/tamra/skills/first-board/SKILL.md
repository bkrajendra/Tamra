---
name: first-board
description: How to make a first board easy to bring up, with test points, programming, options and a written test plan. Use when a prototype is prepared, or when docs/bring-up.md is written.
license: GPL-3.0-or-later
---
# The first board

A first board almost never works at once. What decides is how fast the fault is found. An hour of care in the design saves days at the bench.

## In the design

- **Test points** for each supply, for ground beside them, for reset, for clocks if the datasheet allows a load there, and for each bus. Name them on the silkscreen for what they are, `+3V3` and not `TP4`.
- **Ground to clip onto:** at least one loop or hole that holds the clip of an oscilloscope.
- **Programming:** the connector or pads for it, tried against the pinout of the real programmer. Reset and the pins for the start mode can be reached.
- **A way to talk:** a serial line on a connector or on pads, even if the product does not need it.
- **Supplies one by one:** a resistor of 0 Ω or a jumper of solder between each regulator and its load. The supply can then be measured before anything hangs on it, and the current too.
- **A light** at the supply, and one that the program can switch. On a battery device, make the first one removable.
- **Options where you are not sure:** places for a second pull-up, another capacitor or a filter, marked as not fitted. Do this for real doubts, not everywhere.
- **Unused pins** of the processor on pads, if there is room. They become the wires of the next idea.
- **Revision and date** on the board, and a field to write a number on.

## `docs/bring-up.md`

Write it now, while you know what to expect. Each step has what to do, what to expect with its tolerance, and what to look at if it is different. Take the values from the design and work them out; never write a value without knowing where it comes from.

1. **Look**, without power: the right parts, the turn of chips, diodes and electrolytic capacitors, bridges of solder, pins that are not soldered.
2. **Measure resistance** from each supply to ground, without power. A short shows as a few ohms or less. Write down the value of a good board, to compare the next ones.
3. **First power** from a bench supply with a current limit, a little above the current that you worked out for this step, and with the loads still separated if possible. Say the voltage and the limit. Feel or measure whether anything gets hot.
4. **Each supply**, in the order in which they start: expected voltage and tolerance at which test point. Ripple, with a short ground spring at the probe.
5. **Join the loads,** one after the other, with the expected current for each.
6. **Processor:** is it found by the programmer? Then a small program that blinks and writes to the serial line.
7. **Each interface** by itself, the simplest test first: for I2C, do all expected addresses answer?
8. **Limits of the brief:** lowest and highest supply, largest load, temperature, range of the radio, current when asleep.

End with a table for each board: its number, date, results, and what was changed by hand.

If a lithium battery or a voltage that can hurt is part of it, the first tests run without it or with a supply in its place, and a second person is there for the rest.

## Look at it

- [ ] Each supply can be measured and separated.
- [ ] The programmer that the user has fits.
- [ ] Each expected value in the sheet has a tolerance and a source.
- [ ] Each interface of the brief has a test.
