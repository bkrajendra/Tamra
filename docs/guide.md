# Tamra user guide

Tamra opens KiCad projects in your browser and lets you design them by chatting with an AI assistant. You can look at a schematic or board without any assistant. To change a design, you connect one first.

- [First start](#first-start)
- [Connect an AI assistant](#connect-an-ai-assistant)
- [Start a new project](#start-a-new-project)
- [Design in the chat](#design-in-the-chat)
- [From a brief to manufacturing files](#from-a-brief-to-manufacturing-files)
- [Look at a project](#look-at-a-project)
- [Tools](#tools)
- [Use an assistant outside Tamra](#use-an-assistant-outside-tamra)
- [Updates](#updates)
- [KiCad 10](#kicad-10)
- [Command line](#command-line)
- [When something does not work](#when-something-does-not-work)

## First start

[Install Tamra](../README.md#install) and start it. It opens in your browser and lists what it found on your computer:

| What you want to do | What you need |
| --- | --- |
| Look at a sample board | Nothing else |
| Open and check your projects | KiCad, version 11 if you can |
| Design with an assistant | KiCad 11, `kicad-ai-mcp`, and Claude Code or Codex |

KiCad 11 nightly builds and release candidates work too. [KiCad 10](#kicad-10) works in part.

Press "Continue" when you are ready, or "Skip for now" if KiCad is still missing. The same lists are under File > Settings whenever you want them again.

If you want to design, start KiCad itself once before you begin. It sets up its symbol and footprint libraries on that first run, and the assistant cannot place parts without them.

## Connect an AI assistant

Tamra has no AI model of its own. It works with a program on your computer, called a provider, and uses the account you have with it. Two are supported: Claude Code and Codex. One is enough.

![The list of AI assistants. Claude Code is not signed in and has a "Sign in…" button, Codex is ready.](screens/assistants.png)

1. Open the list. It is on the first-start page under "AI assistants", and later in File > Settings under "Chat".
2. If the assistant says "Not found", press "Get it". This opens the official installation page for [Claude Code](https://code.claude.com/docs/en/setup) or [Codex](https://learn.chatgpt.com/docs/codex/cli). Install it, come back and press "Check again".
3. If it says "Not signed in", press "Sign in…". A terminal window opens and runs the provider's own sign-in. Finish there and return to Tamra. If the list has not changed by then, press "Check again".
4. When you see a version and the kind of account, such as "Claude max plan" or "API key", the assistant is ready.
5. On the same page, install `kicad-ai-mcp` under "Tools". Without it the assistant can read your project and answer questions, but it cannot change the design.

Now open a project and press "Chat" at the top.

If you prefer to sign in from your own terminal, the commands are `claude auth login` and `codex login`.

### Good to know about accounts

- The Claude desktop app has a separate sign-in, so you still have to sign in to Claude Code. The Codex desktop app shares its sign-in, and on Windows and macOS Tamra also looks for the copy of Codex inside that app.
- The provider bills you, or counts the use towards your plan, as it does outside Tamra. The kind of account is shown below the message field. Look there if you have an API key set up on your computer, because Claude Code may use the key instead of your plan.
- Tamra never sees your password, sign-in code or token.
- Your messages, and whatever the assistant reads from your project, go to the company that makes the assistant.

### Use both, or switch

Press "+" in the chat to start a new conversation, then open the menu at the top of the chat. With both assistants ready, it lists them above the models. A conversation stays with the assistant it began with, but you can change the model at any time.

Codex support is newer than Claude Code support and has had less use on real KiCad designs.

### Add a different provider

There is no setting for this yet. A new provider needs a small adapter in Tamra's source code, and [providers.md](providers.md) explains to developers how to write one.

## Start a new project

Choose "New project" on the start page or in the File menu. Give it a name and a folder, and describe what you want to build. For example:

> A USB-C powered ESP32-C3 board with a temperature and humidity sensor, a status LED and a reset button, two layers, at most 50 × 30 mm.

The description is optional. "More options" has choices you may already have made: units, the smallest part size, who assembles the board, copper layers, quantity and budget. Tamra saves them in the project as `docs/preferences.md`. The assistant reads that file, and you can edit it later.

Tamra creates a new folder with an empty schematic and board, and never overwrites an existing project. KiCad 10 and 11 can both open the files. If an assistant is ready, your description is sent as the first message. Otherwise it waits in the message field until you have connected one.

"Page settings" has the paper size, orientation, title block and template for the sheets of the schematic. See [Page settings and title block](#page-settings-and-title-block).

"Fab" has the board houses whose limits Tamra knows. See [Choose a fab](#choose-a-fab).

You do not have to know the board size yet. The assistant proposes one once the parts are chosen, and asks you before it draws the outline.

## Design in the chat

Open a project, press "Chat", and write what you want in plain words: "Add a 100 nF capacitor at each supply pin of U3" or "Why does ERC complain about this net?" Enter sends the message, and Shift+Enter starts a new line. The square button stops the assistant while it works.

### Approve changes

The assistant reads and plans freely. Before it changes the design, it shows you the plan and waits. Press "Allow once" to accept it. If you press "Deny", you can say why, and the assistant gets your reason. An approval nobody answers within 30 minutes counts as denied.

You choose how much the assistant may do in the menu below the message field:

| Setting | What the assistant may do |
| --- | --- |
| Ask before changes | Read, check and plan freely. It waits for you before every change. This is the default |
| Edit the design | Change and save the design without asking. It still asks before running commands, writing other files, or going back to a checkpoint |
| Only look | Read, check and answer. It cannot change anything |

You can change this in the middle of a conversation. A new conversation always starts with "Ask before changes".

If the chat is closed or minimised when the assistant needs you, its button says "Waiting for you".

### Save the changes

A change you allow appears in the drawing at once. If the button says "Apply, save and run ERC" (or DRC), it is also saved and checked. Otherwise it may not be in the file yet. The chat then says "Not saved yet" and has a "Save" button. Tamra warns you before you quit or switch projects with unsaved changes, because they would be lost.

Avoid editing the same file in KiCad while the assistant is working on it.

### See what changed, and undo it

After a turn that changed the design, a line in the chat says so. "Show" lists the parts, nets and board items that are different, and draws the sheets and the board before and after. Drag the slider to compare the two.

"Undo" puts the design back to what it was before that turn, and "Redo" brings the change back. On an older turn the button says "Go back to before this", and the turns after it go back too. Tamra asks first, also if you changed the files yourself in the meantime. Close the files in KiCad before you undo.

Undo covers the design, its project settings, and the brief, parts list and similar papers. Datasheets and manufacturing files stay. Tamra keeps the last 50 changes of a project on your computer, outside the project, and lets the oldest go earlier if they get large. Settings has a button to clear them. This does not replace Git or a backup.

### Point at something

Pick a part, pin or net in the drawing, or a finding under "Checks", then press its name above the message field. Your message is now about that item. Press the name again to see exactly what will be sent.

### Follow the work

When the assistant moves from the schematic to the board, the chat offers to show it. "Always" makes the view follow from then on. You can turn that off with "Follow the assistant" in the View menu.

Proposed connections appear as a diagram with a table of pins below it. Click the diagram to enlarge it, or copy it as Mermaid text.

"Usage" counts the model calls, tokens and tool calls of the conversation. The price shown is what the tokens would cost with an API key, so it is not your bill if you use a plan. Codex reports no price.

With a plan, it also shows how much of its limits you have used and when they start again, as far as the provider says so.

### Move the chat

The chat is a window at the bottom right of the page. It covers the side panel and leaves the drawing free. Drag its title to move it and its edges to change its size. The buttons in its title are:

- **Pin to the side** puts the chat into a column of its own at the right, so that it covers nothing. "Let it float", or dragging the title away, makes it a window again.
- **Minimise** leaves only the title. It still says when the assistant works or waits for you, and keeps what you typed.
- **Maximise** fills the drawing's place. A double click on the title does the same.
- **Full screen** fills the whole page. Press Esc to go back.

Tamra remembers the place, the size and whether the chat is pinned. With the keyboard, go to the handle at the left of the title: the arrow keys move the window, and with Shift they change its size.

You can hide the chat altogether in Settings.

### Get a second opinion

ERC and DRC find broken rules. They can't tell that a chip's enable pin is active low. For that, a second assistant can review the design:

1. Save the design, then press "Start" in "Review" under "Checks". The Review stage and the Inspect menu have the same.
2. Choose the assistant and model. Another one than the one that made the design is better. The review uses your plan with that provider, and the chat waits until it is done or stopped.
3. It reads a private copy and can't change your design. It asks you before it opens a web page or downloads a datasheet. With Codex it can't open web pages, but it can still ask for a datasheet.

Each finding says how serious it is, what it is about and where the reviewer has it from. One without a source is marked "suspected". Pick a finding to go to the place. "Fix this" puts it into the chat, where you can add to it before you send it. "Not a problem" asks why, and keeps your reason with that review.

The list also says what the reviewer did not look at. After a change to the design, the review is marked "Out of date". It can be wrong and can miss faults, so it never turns a stage green.

### Skills

A skill is a text with a method for one kind of work, such as how to lay out a board step by step. Tamra comes with one for each stage. The chip at the message field, such as "Board: 1 skill", shows what Tamra tells the assistant to read with your message. Press it to see the exact text, leave a skill out or add another one. After you have sent the message, a line in the chat says which skills the assistant opened. It cannot tell whether the assistant followed them.

In Settings under "Skills" you can read each skill, switch it off, or stop Tamra from suggesting any. To use skills of your own, press "Add a folder…". A skill is a folder with a file `SKILL.md` that begins like this:

```markdown
---
name: house-style
description: How we draw our schematics. Use when a sheet is drawn or changed.
---
```

The folder has the same name as the skill. A project can bring skills too, in `.tamra/skills`. They stay off until you have read and allowed them in Settings, and again when their text changes, because a project may come from somebody else.

No skill changes what the assistant may do. What it reads of a skill goes to the company that makes the assistant.

### Datasheets

The assistant can read the PDFs in your project. It searches one for a word, or reads single pages, which takes far less of your plan than a whole datasheet. It can also download one. Tamra shows you the address and asks each time.

Datasheets are kept in `docs/datasheets`, and `index.md` there says where each download came from and when. You can put PDFs there yourself, and add a line for them if you like. That also helps when a maker's website refuses the download, as some only answer a browser. If your project is public, check first that the maker allows you to pass the file on.

Only the text is read. What stands in a drawing or a curve should come back as "not checked", so look at those yourself.

## From a brief to manufacturing files

The strip above the chat shows six stages. Press one to see how far it is and what to do next.

| Stage | What happens | When it turns green |
| --- | --- | --- |
| Brief | The assistant asks what is missing and writes down the requirements | You read and approve it |
| Parts | It chooses the parts and writes a list | You read and approve it |
| Schematic | It draws the circuit one block at a time | ERC finds no errors |
| Board | It places and routes the board | DRC finds no errors and every net is routed. If you chose a fab, the board's rules also have to be as strict as its limits |
| Review | `kicad-ai-mcp` reviews the whole design | The review calls the design ready |
| Files | It makes the Gerber and drill files, the parts list and the placement file | The files are in the project's `fab` folder and were made from the design as it is saved now, and the Review stage is green |

You can begin at any stage, also with a project you made in KiCad. If the design changes later, the stages it affects go back.

The Files stage also offers a bring-up sheet, `docs/bring-up.md`. It says how to test the first board step by step: what to look at, which resistances to measure before you connect power, the current limit, and the voltage to expect at each point. During the design the assistant notes why it chose something in `docs/decisions.md`, so that the reasons are still there when the chat is gone.

After you have uploaded the files, press "I sent these files to the fab" in the Files stage and give the order a name. Tamra keeps the files and the design on your computer. Months later, "Sent to a fab" still has them, and "What changed since?" compares that design with the one you have now.

Green means that these checks passed. It does not prove that the circuit works. **Have an engineer review the design before you order it.** Tamra never orders a board and never uploads your files to a manufacturer.

## Look at a project

"Open project" in the File menu, or Ctrl+O (⌘O on a Mac), lists the folders on your computer and the KiCad projects in them. You can also type a path. Recent projects are on the start page and in the File menu.

Opening, viewing and checking a project never changes its files. KiCad does not have to be running. When you save in KiCad, Tamra redraws the sheets and layers that changed, usually within two seconds, and keeps your view where it was. Changes you have not saved in the KiCad window do not show. If a file cannot be drawn, the last good drawing stays, marked "Out of date" with the reason.

All browser pages of one Tamra show the same project. To see two projects at once, start a second Tamra from the [command line](#command-line).

### Find your way around

The three icons at the top switch between schematic, PCB and 3D. The keys 1, 2 and 3 do the same. Drag to move, scroll to zoom, and press F to fit the drawing to the window.

The left panel lists the sheets, the layers, or what is shown in 3D. The right panel has three tabs: "Details" for the title block, board figures and parts, "Checks" for ERC and DRC, and "Activity" for what an assistant did. Both panels can be hidden in the View menu. "Keyboard shortcuts" in the Help menu lists all keys.

### Page settings and title block

"Project settings" in the File menu has the page of all sheets: paper size, orientation, title, company, revision, issue date and comments. It also has the template, which is the frame and title block around the drawing:

| Template | What it draws |
| --- | --- |
| KiCad standard | KiCad's own frame, with zones along the edge |
| Compact | A frame and a single row with company, title, revision, date and sheet number |
| Sign-off | A larger title block. Comments 1 to 3 become "Drawn by", "Checked by" and "Approved by" |
| Frame only | A frame without a title block |
| Blank | Nothing |

A project with a template of its own keeps it until you choose another one.

To give one sheet its own values, open it and press "Page settings" in its properties. What you change there stays when you change the project later, until you press "Use the project's". A value you set in KiCad counts as the sheet's own too. Sheets drawn from the same file share one page, and the template is always the same for all sheets, because KiCad has it that way. The page of the PCB is not changed.

When a new sheet is added, its properties say that it does not have the project's settings yet. Save the project settings again to give them to it.

Tamra writes these settings into the KiCad files, so KiCad shows the same page. It remembers what each sheet has for itself in `.tamra/pages.json`. Keep that file with the project. Close the schematic in KiCad before you save, and save or discard an assistant's changes first. Tamra refuses otherwise.

"Page frame" in the View menu shows or hides the frame in Tamra. It is turned on when you save page settings.

### Choose a fab

Choose the board house in "New project", or later with "Project settings" in the File menu. Tamra comes with profiles for JLCPCB, PCB Power and PCBWay, each for 2 and 4 layers. "Limits" lists what the fab can make, when that was checked, and the page it is from. "Ask the fab about" lists what the page leaves open.

Compare the limits with the fab's page before you order, because a fab can change them at any time. After 180 days Tamra reminds you of that.

The Board stage compares the board's rules with these limits. If a rule is looser, the stage says which one and does not turn green. Press "Ask for the fab's rules" there, and the assistant plans the change for you to approve. Rules that are stricter stay as they are. "Not checked by DRC" lists what you have to compare yourself, and what the fab has not confirmed.

The project keeps a copy of the profile in `.tamra/fab.json`, so an update of Tamra does not change the limits of a finished design. Keep that file with the project.

For another fab or service, copy such a file, change its `id`, its names, the values and their sources, and put it in this folder:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Tamra\fabs` |
| macOS and Linux | `~/.local/state/tamra/fabs` |

It is in the list the next time you open one of the two windows. If something is wrong with the file, the window says what.

### Pick parts and nets

Click a part, pin, wire, pad or track. The right panel shows what it is, with its pins and nets, and has buttons to find it on the PCB or on its sheet. Double-click a part to open the panel if it is closed. You can also search for parts and nets by name. A picked net is highlighted on the layers you have turned on. Press Escape to clear the choice.

### Run ERC and DRC

"Checks" runs KiCad's own rule checks: ERC for the schematic, and DRC for the board, which also compares it with the schematic. Press "Run", then pick a finding to go to the place. Unsaved changes from an assistant are included, and the checks run again after the chat has changed the design.

Results are marked "Out of date" when the design changes. Two things to remember: a change in a library is not noticed, and zones are checked as they were last filled.

### See the board in 3D

Tamra makes the 3D view when you open it, which can take a minute. Drag to turn the board, and drag with the right button to move it.

The first time, you choose a look. "Realistic" has solder mask, plated pads, shadows and reflections, and needs more from the graphics chip. "Standard" uses plain colours. You can switch at the top right of the view, where you can also see the board in green, black or blue. That colour changes only the view. The design stays as it is.

In the left panel you can hide parts, silkscreen, solder mask, copper or the board itself. For the realistic look it also has the lighting and effects. Turn some off if the view is slow.

Models that KiCad did not find are listed under "Details". If you changed a 3D model file, press "Make again", because Tamra does not notice that by itself.

### Change the look

Settings has light and dark themes and the colour of the interface. In the dark theme schematic sheets are dark too, unless you choose to keep them white. The PCB always has a dark background, because KiCad's layer colours are made for one.

## Tools

These are listed on the first-start page and in Settings.

| Tool | Do you need it? | What it does |
| --- | --- | --- |
| KiCad | Yes | Makes the drawings and runs ERC and DRC. It has its own installer. If Tamra does not find it, press "Locate…" and name its folder |
| kicad-ai-mcp | To design with an assistant | Makes the changes to schematics and boards. Tamra downloads it from [thingsvu-tools](https://github.com/bkrajendra/thingsvu-tools), checks it and installs it |
| Freerouting | Optional | Routes a whole board. Install `kicad-ai-mcp` first. A Java runtime is added if one is needed |
| pcbparts | Optional | An online service for parts, stock and prices. The values and packages the assistant searches for are sent to it |

When you install `kicad-ai-mcp`, Tamra offers to add it to Claude Code and Claude Desktop. That is for using them outside Tamra. The chat in Tamra finds it either way.

pcbparts is set up through Claude Code, so Tamra can only add it if Claude Code is on your computer. Once added, it is there for Codex in Tamra's chat too.

## Use an assistant outside Tamra

You can also keep working in Claude Code, Claude Desktop or another assistant that uses [`kicad-ai-mcp`](https://github.com/bkrajendra/thingsvu-tools), and watch in Tamra. Open the same project in both. Each change shows in Tamra as it is made, before it is saved, and "Activity" lists it. The dot on the "Chat" button turns green within about five seconds of the assistant opening the project.

This is on if Tamra installed `kicad-ai-mcp`. Otherwise turn on "Show its changes in Tamra at once" in Settings and restart the assistant.

KiCad gives out only the first sheet of an unsaved schematic, so changes on other sheets show once they are saved. The label at the top right of the drawing tells you whether you see saved files, unsaved changes or something out of date.

[bridge.md](bridge.md) describes the protocol for people who build other tools.

## Updates

The status bar shows the version of Tamra you have. Each time you start Tamra, it looks for a new version on GitHub in the background. When there is one, the version gets a dot and a message tells you about it. Close the message if you want to wait: the dot stays, and a click on the version brings the message back. "Update and restart" downloads it, checks the publisher's signature and the checksum, and opens your project again. If the new version does not start, the old one comes back. Settings has "Check now" and a switch for the check at each start. Nothing about you or your projects is sent.

Tamra must be in a folder you can write to, which is the case after a normal installation. A copy you built yourself does not update itself.

## KiCad 10

Tamra works with KiCad 10, with these limits:

- Changes show only once they are written to the files, including those of an assistant.
- KiCad 10 has no plugin for the schematic editor, so `kicad-ai-mcp` works on the schematic's files.
- Boards take longer to draw, because KiCad 10 has to export them twice to get their place on the page.

Use KiCad 11 for the whole way from a brief to manufacturing files.

## Command line

```sh
tamra                             # runs in the background, without a terminal
tamra open                        # starts without a project, to choose one in the browser
tamra open path/to/project        # a folder, .kicad_pro, .kicad_sch, or .kicad_pcb
tamra serve path/to/project       # prints the address and starts no browser
tamra quit                        # stops the Tamra in the background
```

`--port <n>` sets the port and `--kicad-cli <path>` the KiCad to use. Without the second one Tamra takes the newest KiCad it finds. Ctrl+C stops a Tamra that runs in a terminal and removes its temporary files.

`tamra` alone does the same as the icon. If it is already running, you get the same Tamra again. It stops when you choose "Quit Tamra" in the File menu, or ten minutes after you close its last page, unless an assistant still has unsaved changes.

On macOS the program is `Tamra.app/Contents/MacOS/tamra`.

The address in the browser holds a key that is new on every start, so other web pages cannot read your project. If you copy the address that `tamra serve` prints, copy all of it.

## When something does not work

| What you see | What to try |
| --- | --- |
| KiCad is not found | Settings > Tools > "Locate…", then name the folder KiCad is installed in |
| The assistant is "Not found" although you installed it | Press "Check again". If that does not help, quit Tamra and start it again |
| Still "Not signed in" | Finish the sign-in in the terminal window, then press "Check again". For Claude Code, being signed in to the desktop app is not enough |
| "Sign-in unknown", or only a version | Tamra could not read the state. Try a message, or sign in again |
| The assistant answers but does not change the design | Check that `kicad-ai-mcp` is installed, and that the menu below the message field does not say "Only look" |
| The assistant cannot place parts | Start KiCad once, so that it sets up its libraries |
| A drawing says "Out of date" | The reason is next to it. The file is often half-written or cannot be read by KiCad |

To report a problem, choose "Report a problem" in the Help menu. For trouble with an assistant, add the text from Settings > Chat > "Details for a bug report". It has versions and error messages, and leaves out your prompts and account name. Read it before you post it.

Tamra's log is `tamra.log` in `~/.local/state/tamra`, or in `%LOCALAPPDATA%\Tamra` on Windows. Start Tamra with `TAMRA_LOG=debug` set to log more.
