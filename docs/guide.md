# Guide

You need KiCad, because its `kicad-cli` makes the drawings. Use KiCad 11; its nightly builds and release candidates are fine too. [KiCad 10](#kicad-10) works in part.

## Start and stop

```sh
tamra                             # runs in the background, without a terminal
tamra open                        # starts without a project, to choose one in the browser
tamra open path/to/project        # a folder, .kicad_pro, .kicad_sch, or .kicad_pcb
tamra serve path/to/project       # prints the address and starts no browser
tamra quit                        # stops the Tamra in the background
```

`--port <n>` chooses the port and `--kicad-cli <path>` the KiCad to use; otherwise Tamra takes the newest one it finds. `TAMRA_LOG=debug` logs more. Ctrl+C stops Tamra and removes its temporary files.

`tamra` alone is what an icon starts. It opens the start page, and starting it again shows the same Tamra. It ends with "Quit Tamra" in the File menu, or ten minutes after its last page was closed. Its log is `tamra.log` in `~/.local/state/tamra`, or `%LOCALAPPDATA%\Tamra` on Windows.

The address holds a key that is new on every start, so other pages in your browser cannot read the project. Open the full address as printed.

On macOS the program is `Tamra.app/Contents/MacOS/tamra`.

## Look at a project

Tamra redraws what you save, usually within two seconds, and only the sheets and layers that changed. Your view stays where it is. While a file is half-written or KiCad cannot draw it, the last good drawing stays, marked "Out of date" with the reason. Changes you have not saved in the KiCad window do not show.

"Open project" in the File menu, or Ctrl+O (⌘O), opens another project in the same window. It lists the folders of your computer and the KiCad projects in them, and takes a typed path. The projects opened last are in the File menu, behind the project's name, and on the start page. Every page of the same Tamra shows the same project; start a second Tamra to see two at once.

"New project" on the start page and in the File menu creates an empty schematic and board in a new folder. It never overwrites anything. With the chat, it also takes a first message, such as what you want to build, and under "More options" details such as units, the smallest part size, assembly and layers. The details are kept in the project as `docs/preferences.md`, which the assistant reads and you can edit. The assistant proposes the size of the board once the parts are known, and asks you before it draws the outline. KiCad 10 and 11 open the files.

Tamra has a chat in which an AI assistant designs with you. It needs [Claude Code](https://code.claude.com/docs/en/setup) or [Codex](https://learn.chatgpt.com/docs/codex/cli), signed in with your own account, and `kicad-ai-mcp` for changes to the design. The first start and "Settings" show what is there, with a button to sign in, which happens in a terminal window that Tamra cannot read. What you write, and what the assistant reads of your project, goes to its maker. "Settings" also has a switch that hides the chat, and "Details for a bug report", which leaves out your prompts and account.

The chat stays closed until you press "Chat" at the top, or give a new project its first message. The button says "Waiting for you" when the assistant needs an answer.

Above the chat are the stages from a brief to manufacturing files: brief, parts, schematic, board, review and files. Press one to see how far it is and what to do next. You approve the brief and the list of parts after reading them. The others turn green by a check: ERC, DRC, the review by `kicad-ai-mcp`, and the files in the folder `fab`. A stage goes back when the design changes. You can start at any of them, and nothing is ordered or uploaded. An engineer has to review the design before you order it.

The model is chosen above the chat. With both Claude Code and Codex on your computer, the same menu chooses the assistant for a new conversation. What the assistant may do is chosen below the message field. Model and permission can be changed in the middle of a conversation: "Ask before changes", "Edit the design", which makes a checkpoint first, and "Only look". An approval says in words what will happen, with the exact call under "Details".

When the assistant starts on the other view, the chat offers to show it. "Always", or "Follow the assistant" in the View menu, switches without asking.

Proposed connections come as a diagram, with a table of all pins below. Click a diagram to enlarge it, or copy it as Mermaid text.

"Usage" in the chat counts the model calls, tokens and tool calls of the conversation. The list price is what the tokens cost with an API key, not what a plan is billed. Codex reports no price.

To ask about something in the drawing, pick a part, a net or a finding, and press it above the message field. What is sent about it shows when you press it again.

The left panel has the sheets, the layers, or what is shown in 3D. The right one has "Details" with the title block, the board's figures and stackup and the parts, "Checks", and "Activity" with what an AI assistant did. Both can be hidden in the View menu. Double-click a part in the schematic or on the PCB to open the right one with its details. The status bar names the versions of KiCad, `kicad-ai-mcp` and Freerouting that are on your computer. "About Tamra" in the Help menu lists them too, with their licences and those of the software in Tamra. Only KiCad is needed.

"Settings" in the File menu has the theme, light, dark or as the system is, and the colour of the interface. The View menu has the theme too. In the dark theme, schematic sheets are dark as well, unless you keep them white in Settings. The 3D view's background goes with the theme until you choose one. The PCB is on a dark background in both themes, because KiCad's layer colours are made for one.

In the sheet list, the up and down arrows go from sheet to sheet. "Keyboard shortcuts" in the Help menu lists the keys.

Click a part, pin, wire, pad or track to pick it. The panel then shows what it is, lists its pins and nets, and has buttons that bring its counterpart into view on the PCB or on the right sheet. Parts and nets can also be found by name in the panel. A net is highlighted on the layers you have on. Escape clears the choice.

"Checks" shows what KiCad's own rule checks find: ERC for the schematic, DRC for the board, which also compares it with the schematic. They run when you press "Run", and after an assistant in the chat changed the design, on what is shown, with unsaved changes included. Pick a finding to go to the place. Results are marked "Out of date" once the design changes; a change in a library is not noticed. Zones are checked as they were last filled.

"3D" shows the board as KiCad exports it, to turn with the mouse. It is made when you open the view, which can take a minute and shows the layers of your board coming together meanwhile, and again after changes while the view is open. Models that KiCad did not find are listed under "Details". Parts, silkscreen, solder mask, copper and the board itself can be hidden. A change in the file of a 3D model is not noticed: use "Make again" after one.

The first time, Tamra asks how the 3D view should look. "Realistic" shows the solder mask with the copper below it, plated pads, the layers of the board's edge, shadows and reflections, and asks more of the graphics chip. "Standard" has plain colours. The menu at the top right of the view switches between them, and has the colour of the solder mask: as designed, green, black or blue. That changes only the view, never the design. Pads are drawn in gold, or in tin if the stackup names such a finish.

For the realistic view, the left panel has the direct and the ambient light, reflections, exposure, tone mapping, and a switch for each effect. Turning effects off also makes it faster. Tamra remembers these choices.

## Tools

The first start shows which tools are there. "Settings" in the File menu shows the same later, also when you skipped it.

- **KiCad** is the only one that is needed. It has its own installer. If Tamra does not find it, name its folder with "Locate…".
- **kicad-ai-mcp** lets an AI assistant edit the design. Tamra downloads the newest release of [thingsvu-tools](https://github.com/bkrajendra/thingsvu-tools), checks it, and runs its installer. You choose whether to add it to Claude Code and Claude Desktop.
- **Freerouting** routes boards for `kicad-ai-mcp`. The same installer sets it up, with a Java runtime if one is needed.
- **pcbparts** is an online service that finds parts. Tamra adds its address to Claude Code. The values and packages that the assistant searches for go to that service.

Without KiCad you can look at a sample board.

## Updates

Tamra looks for a new version on GitHub once a day and offers it. "Update and restart" downloads it, checks the publisher's signature and the checksum, and starts it with the same project. If the new version does not start, the one before comes back. "Settings" has a switch for the daily look and "Check now". Nothing about you or your projects is sent.

Tamra has to be in a folder that you may write to, as after the usual installation. A copy that you built yourself does not update itself.

## KiCad 10

What does not work with it:

- Changes that are not saved in KiCad do not show, neither yours nor an AI assistant's.
- There is no plugin for the schematic editor, so `kicad-ai-mcp` works on the files of a schematic.
- Boards take longer to draw, because KiCad 10 has to export them twice to get their place on the page.

## Watch an AI assistant work

Tamra can show each change that [`kicad-ai-mcp`](https://github.com/bkrajendra/thingsvu-tools) applies, before it is saved. This is on if Tamra installed it. Otherwise turn it on in Tamra's settings, which sets `"viewer": true` in the server's `config.json`, and restart the assistant. Then start Tamra on the same project. The dot beside "AI" turns green within five seconds of the assistant opening it.

- Unsaved changes need KiCad 11 or 10.99. With KiCad 10, changes show as they are written to the files.
- KiCad gives out only the first sheet of an unsaved schematic. Changes on other sheets show once they are saved.
- The label over the drawing's upper right corner says whether you see saved files, unsaved changes, or something out of date.

[bridge.md](bridge.md) describes the protocol, for other tools.

