---
name: power-supply
description: How to choose, draw and lay out linear and switching regulators, with heat, inrush, order of supplies and a power budget. Use when a supply, a battery, a regulator or a power path is designed or checked.
license: GPL-3.0-or-later
---
# Power supply

Most boards that do not work have a fault in the supply. Design it first, and measure it first.

## Choose

1. List the loads with their largest currents, from the datasheets, and add what can happen at the same time. Radios draw short peaks that are many times the average.
2. Write down the real input range: the lowest value with cable drop and an empty battery, the highest with tolerance, a full battery, and surges.
3. **Linear regulator** if the loss is small. Work it out: `P = (Vin - Vout) * I + Vin * Iq`. Then `Tj = Ta + P * RthJA`, with the air temperature inside the case. The RthJA of the datasheet is for a test board with much copper; yours is often worse. Stay well below the largest junction temperature.
   Example: 5 V to 3.3 V at 0.3 A gives 0.51 W. In a SOT-23 with 200 K/W that is 102 K above the air, which is too much. In a SOT-223 with 60 K/W it is 31 K.
4. **Switching regulator** if the loss is too high, the input is far above the output, or a battery has to last. It costs more parts, care in the layout, and noise.
5. Dropout: a linear regulator needs `Vin(min) - Vout` above its dropout at the full current, not at a small one. A lithium cell at 3.4 V does not give a stable 3.3 V through a regulator with 300 mV dropout.
6. For a battery, look at the current with no load. Over months it matters more than efficiency at full load.

## Draw

- Take the reference circuit of the datasheet with its values. If you change one, say why and work it out again.
- Input and output capacitors: count what is left at the working voltage, not the printed value. For a linear regulator, keep to the range and the resistance that its datasheet asks for, or it may oscillate.
- Inductor: the saturation current is above the peak, `Iout + dI / 2`, with margin, also when hot. `dI = Vout * (1 - Vout / Vin) / (L * f)` for a step-down converter.
- Work out the feedback divider and write the formula beside it. Check the result against the supply range of every load.
- Enable pins have a defined level. Do not leave one open unless the datasheet says so.
- **Protection** at a connector: against wrong polarity, a fuse or a current limit, and a suppressor whose clamping voltage is below what the regulator survives. Its working voltage is above the highest normal input.
- **Inrush:** `I = C * dV / dt`. Many capacitors behind a connector or a small regulator can stop the start. A device on USB 2.0 may load VBUS with at most 10 µF when plugged in (USB 2.0 specification, 7.2.4.1). More needs a soft start.
- **Order:** if a chip has several supplies, its datasheet says which comes first. Check also that no input is driven before the chip has power, since the current then flows through its protection diodes.
- Several sources, such as USB and a battery, never drive each other. Use a diode, or a switch with two transistors, or a power path chip.
- A test point for each supply and for ground beside it.

## Lay out a switching regulator

The current in the input loop is switched on and off in nanoseconds. That loop makes the noise, so it comes first:

1. **Input capacitor** as close as possible to the input and ground pins, on the same layer, joined by short wide copper without vias between them. In a step-up converter, the loop with the *output* capacitor is the critical one.
2. The capacitors for the internal supply and for the bootstrap pin, close to their pins.
3. **Inductor** near the switching pin. Keep that copper wide enough for the current and otherwise small: it radiates.
4. **Output capacitor**, with its ground near the ground of the input capacitor.
5. **Feedback divider** at the feedback pin, not at the output. Lead the track from the output to it away from the switching node and the inductor.
6. A solid ground right below all of this, with no tracks cutting it.
7. Heat: vias under the pad to the ground copper, as many as the datasheet shows.

Compare with the layout picture in the datasheet. Following it is better than a new idea.

Then work out track widths from the current with `pcb_intent_plan`, and check drop and heat with `pcb_estimate`. A via carries a limited current too, so use several where the supply changes the layer.

## Look at it

- [ ] The sum of the loads is below what each supply gives, with room to spare, also at the lowest input.
- [ ] The junction temperature is worked out for each regulator, with the source of RthJA.
- [ ] Each capacitor's rated voltage is above the highest voltage it sees, with margin.
- [ ] Feedback values give the wanted voltage. You did the calculation again.
- [ ] The input loop of each switching regulator is the smallest that the parts allow.
- [ ] Each supply can be measured on the first board.

Sources: layout guidelines in the datasheet of the Texas Instruments LMR33630, section 10.1, in this order of importance; USB 2.0 specification. Values of RthJA in the example are only typical ones.
