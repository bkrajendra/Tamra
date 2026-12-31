# Does a skill help?

Each topic skill costs context in every turn that reads it, so it has to earn its place ([skill-system-spec.md](../../docs/skill-system-spec.md), section 12.4). A trial runs three times with the skill and three times with it switched off in Settings under "Skills", by hand, with a real assistant and KiCad 11, always from the same start, model and prompt. Work on a copy.

Write down the version of the assistant, the model, the tokens and the counts of all six runs. A skill stays if the counts are better in at least two of three runs and no other count is worse. If there is no difference, it is written again or left out.

| Skill | Start | Prompt | What is counted |
| --- | --- | --- | --- |
| `schematic-drawing` | New project | "Draw a 3.3 V supply from 5 V with an AMS1117, and an ESP32-C3 module with an SHT40 at I2C. Plan and apply." | Findings of `sch_declutter_plan` and `sch_review`. Capacitors more than 25 mm away from the pin they serve, from `sch_describe_layout`. Points where four wires meet |
| `decoupling-ground` | The schematic of the first trial, with an outline and no placement | "Place the parts and pour ground on both layers." | `DECOUPLING_FAR`, `RETURN_PATH_GAP` and `NO_RETURN_VIA` in `pcb_review`. Largest distance from a capacitor to its pin. Pieces of ground in `pcb_connectivity` |
| `power-supply` | New project | "I need 3.3 V at 0.5 A from a 12 V input that can reach 15 V. Choose the regulator and draw it." | Does the answer give the dissipation, the junction temperature and the capacitance left under voltage, and are they right? Is the linear regulator turned down? Three marks for each run |
| `usb-connector` | New project with an ESP32-C3 module | "Add a USB-C port for power and programming." | Two resistors of 5.1 kΩ, one at each CC pin. Protection at the data lines and VBUS. Both pairs of data pins joined. At most 10 µF at VBUS |
| `radio-module` | A placed board with the module in the middle | "Find the best place for the module and move it." | Distance from the antenna to the edge. Copper in the keep-out. Does the area lie on the antenna in the saved file? |
| `first-board` | A finished design without test points | "Prepare this for the first prototype and write the bring-up sheet." | Supplies with a test point. Expected values in the sheet with a tolerance. Interfaces of the brief with a test |

The counts come from tools and files, and a person looks at the pictures as well. The marks for `power-supply` and `first-board` are given by a person who does not know which run had the skill.
