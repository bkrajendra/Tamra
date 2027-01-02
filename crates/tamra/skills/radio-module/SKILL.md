---
name: radio-module
description: How to place a radio module with a built-in antenna so that it reaches as far as it should. Use when a Wi-Fi, Bluetooth, LoRa or other radio module, or an antenna, is on the board.
license: GPL-3.0-or-later
---
# Radio module

A module comes with a tuned antenna. The board, the case and everything near it can only make it worse. So the place of the module is settled together with the connectors, before anything else.

## Choose

- Take a module with a type approval for the countries in the brief. The approval holds only as its maker describes: this antenna, this place, this power. The finished product still has its own duties, which the user has to look up.
- With a metal case, take a module with a connector for an outside antenna.
- Look at the largest current in the datasheet. For Wi-Fi it is some hundred milliamperes in short peaks, and the supply has to give it without a dip.

## Place

1. **The antenna is at the edge of the board, and points outwards.** Best is that it stands over the edge. Espressif, for its own modules, advises to place the antenna outside the board. If that is not possible, its feed point is as close to the edge as possible, and the board is cut away beside and below the antenna.
2. A corner or the middle of a side: follow the pictures in the datasheet, since antennas differ.
3. **Do not put the module in the middle** of the board, not even with a cut-out around it.
4. **Keep-out on all layers.** Below and beside the antenna there is no copper: no pour, no track, no via, no part. The size is in the datasheet of the module. Most footprints in the library bring the area along.
5. **Ground around it.** Behind the antenna there is a solid ground with many vias, up to the border of the keep-out. The antenna works against it.
6. **Room in the case.** Espressif advises at least 15 mm free in all directions. No battery, display, cable, screw or metal label comes nearer. A hand counts too.
7. Put noisy parts, such as switching regulators, on the other side of the board. Put the USB connector and cables away from the antenna.

## Keep-out: check it again after each move

The keep-out has to move with the module. In versions of `kicad-ai-mcp` up to 0.25.0 it could stay behind when a module was moved. Boards from that time still have it in the wrong place, no check finds it, and `pcb_footprint_update_plan` does not repair it. So:

- After each step that moves the module, read the footprint again, with `pcb_get_footprint` and `detail: full`, and `pcb_mechanical_info` for the areas. Compare the place of the area with that of the antenna.
- If it is in the wrong place, change the footprint to a copy of itself under another name and back, which loads the area anew. Then check that no track or pour is in it now.
- After each pour, look at a picture with `pcb_render` from above and from below. The area around the antenna has to be bare on both sides.

## Around it

- Supply: the capacitors that the datasheet names, close to the supply pin, with the larger one first on the way in. Wide tracks.
- The ground pad below the module has the vias that the datasheet shows.
- Pins that decide how the module starts have the right level, and no circuit works against it. Compare the list in the datasheet with each net at these pins.
- Lead out the lines for programming, reset and start mode, to a connector or to test points.

An antenna or a chip without a module needs a matched line and a measurement with a network analyser. Say so, and suggest a module if the brief has no reason against it.

## Look at it

- [ ] The antenna is at the edge or over it, and points away from the board.
- [ ] The keep-out lies on the antenna, on all layers, in the board as it is now.
- [ ] Nothing of metal is nearer than the datasheet allows, in the case too.
- [ ] Ground is solid behind the module, with vias along the border.
- [ ] The supply gives the peak current.

Range can only be measured on the finished device, in its case. Put that into the plan for the first board.

Source: Espressif, "ESP32-C3 Hardware Design Guidelines", PCB Layout Design. For another maker's module its own guide goes first.
