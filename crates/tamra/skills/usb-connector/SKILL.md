---
name: usb-connector
description: How to connect USB-C or other USB connectors, with CC resistors, protection, routing of the data pair, shield. Use when a design has a USB port for power, data or programming.
license: GPL-3.0-or-later
---
# USB connector

This is for a device that takes power from USB, with USB 2.0 data or without data. Power Delivery, hosts and USB 3 need the datasheet of their controller.

## Schematic, USB-C

1. **CC1 and CC2 each get their own resistor of 5.1 kΩ to ground.** Without them a source with a USB-C connector gives no voltage at all. One resistor for both pins together does not work with some cables. Use 1 %, because the source's offer is only told reliably with 10 % or better (ST AN5225).
2. The connector has the data pins twice, for both ways to plug it in. Join both D+ pins and both D- pins at the connector. Join all VBUS pins, and all ground pins.
3. **Current.** Without looking at CC, count on what a plain USB port gives: 500 mA with USB 2.0, after the device was accepted, and 100 mA before. If the design needs 1.5 A or 3 A, it has to measure the voltage at CC and hold back until it is there: about 0.70 to 1.16 V says 1.5 A, and 1.31 to 2.04 V says 3 A (ST AN5225, table 7).
4. **VBUS** has at most 10 µF directly behind the connector (USB 2.0 specification, 7.2.4.1). Anything more goes behind a switch or a regulator with a soft start.
5. **Protection:** an array against ESD with low capacitance for D+, D- and CC, and a suppressor for VBUS. Think about a fault in which VBUS touches CC next to it: the pins lie side by side, and a source with Power Delivery can have 20 V there.
6. Series resistors in the data lines only if the datasheet of the processor asks for them. Many have them inside.
7. A pull-up at D+ is inside most processors. Do not add a second one.
8. **A board that has its own supply** never drives VBUS. It looks at VBUS to know that it is plugged in, through a divider that its input can stand.
9. **Shield:** there is no rule for all. Joined to ground directly at the connector is a sound start for a small board in a plastic case. With a metal case, join it to the case. Write down what you chose.

Check the footprint against the drawing of the exact connector. Connectors with 16 pins look alike and are not.

## Board

1. The connector goes to the edge, with its front as far over the edge as its drawing says, and with its legs in the board, since cables pull. Leave room for the plug's housing.
2. Protection right behind the connector, before anything else, and on the way: the track goes to the part and then on, without a branch. Its ground has its own vias.
3. The pair runs together, with no branches, few vias, and a solid ground below all the way. Never over a gap.
4. How exact it has to be depends on the speed:

| | Full speed, 12 Mbit/s | High speed, 480 Mbit/s |
| --- | --- | --- |
| Edges | 4 ns or slower | 0.5 ns or slower |
| 90 Ω as a pair | Good practice. On a short way it hardly matters | Needed |
| Difference in length | 10 mm is about 0.06 ns, which is no trouble | At most 1.3 mm (50 mil), TI SPRAAR7 |

   So look up what the processor has. An ESP32-C3 or an RP2040 has only full speed. Do not bend a short pair into meanders to win a millimetre there, but do not let the two lines go separate ways either.
5. Set the pair with `pcb_intent_plan`, take the width from `pcb_impedance` with the real stackup, route it with `pcb_diff_pair_plan`, and check with `pcb_diff_pairs`. On two layers with 1.6 mm a pair of 90 Ω gets wide. For full speed, keep the way short instead.
6. VBUS is wide enough for its current and does not run beside the pair for long.

## Look at it

- [ ] Two resistors of 5.1 kΩ, one at each CC pin.
- [ ] D+ and D- are not swapped, from the connector to the processor.
- [ ] Protection comes first on the way in.
- [ ] No gap in the ground below the pair.
- [ ] The current that the board draws is allowed by what it looked at.
- [ ] A plug fits, also with a thick housing, and beside the neighbour connector.
