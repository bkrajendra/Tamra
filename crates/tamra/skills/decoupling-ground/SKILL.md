---
name: decoupling-ground
description: How to choose and place decoupling capacitors and how to build a ground that currents can return in. Use when a chip gets its supply, when capacitors are placed, or when ground is poured, split or stitched.
license: GPL-3.0-or-later
---
# Decoupling and ground

A chip draws its current in short pulses. The wire to the regulator has too much inductance to deliver them, so a capacitor beside the pin does. What counts is the whole loop: from the capacitor to the supply pin, through the chip, out of its ground pin and back. A small loop is good. A good capacitor in a large loop is useless.

## In the schematic

1. Take the values from the datasheet of the chip, for each supply pin. Its reference circuit is better than any rule.
2. If it says nothing: 100 nF for each supply pin, and one of 1 to 10 µF for each chip or each group of small chips. This is common practice and not a calculation, so note it as assumed.
3. Use X7R, or X5R where it stays cool. Look up what is left of the value at the voltage it will see. In a comparison by Analog Devices, a 4.7 µF X7R capacitor in 0805 had 1.5 µF left at 12 V, and the same value in 1206 had 3.4 µF. The code X7R says nothing about this; only the maker's curve does.
4. A larger package at the same value keeps more of it. A higher rated voltage in the same package often changes little.
5. Check the regulator that feeds the supply: some get unstable with too much capacitance or with too little resistance in it. Its datasheet names the range.
6. An analogue supply gets its own filter if the datasheet asks for one. Check a ferrite bead for its resistance at direct current and for a resonance with the capacitor behind it.
7. Draw each capacitor beside the pin it serves, so that the layout knows.

## On the board

1. Place these capacitors right after the chip and before anything else around it. The smallest value goes nearest to the pin.
2. Keep them on the same side as the chip, if that is possible.
3. Keep the track between capacitor and pin short and wide. Put the vias at the capacitor's own pads, close beside them, and not at the end of a track. Short tracks and vias matter more than the last tenth of a millimetre in distance.
4. Give each ground pin and each capacitor its own via to the ground plane. Do not share one between several.
5. With a plane for supply and one for ground close together, distance matters less. On two layers it matters most.
6. The pad under a chip is often its main ground. Join it with as many vias as the datasheet shows.

`pcb_review` reports `DECOUPLING_FAR`. `pcb_place_plan` places capacitors at their pins; check the result, since it cannot know which pin you meant if a supply has several.

## Ground

- The current of a fast signal returns right below its track, in the nearest plane. A slot in that plane forces it around, and the loop becomes an antenna. **So no fast signal crosses a gap in its ground.** `pcb_review` reports `RETURN_PATH_GAP`.
- Where a fast signal changes the layer, put a ground via beside its via, so that the return current can change too. See `NO_RETURN_VIA`.
- Keep one solid ground. Do not split it into analogue and digital parts. Separate them by where you place them: noisy parts and their currents on one side, sensitive ones on the other. Split only if a datasheet asks for it and says where to join.
- On two layers, keep the bottom as ground. Lead a track there only for a short way, and not several side by side, because together they cut the plane.
- Pour ground on both outer layers, and join them with `pcb_stitch_plan`. Pieces of copper that hang on nothing are taken out.
- Use thermal reliefs for pads that are soldered by hand. Pads that carry large currents or heat are joined fully.
- Check with `pcb_connectivity` that ground is in one piece, with `spokes: true` for the reliefs.

## Look at the board

- [ ] Each supply pin has a capacitor beside it, and you can trace the short loop with a finger.
- [ ] Each of these capacitors has a via for ground right at its pad.
- [ ] No USB, clock, radio or switching signal crosses a gap in the ground below it.
- [ ] Ground is in one piece, without long narrow necks.
- [ ] The value left at the working voltage was looked up for each capacitor above 1 µF, or is marked "not checked".

Sources: Analog Devices, "Temperature and Voltage Variation of Ceramic Capacitors"; Texas Instruments SPRABV2 on trace length and vias at capacitors; Texas Instruments SPRAAR7 on reference planes and stitching vias.
