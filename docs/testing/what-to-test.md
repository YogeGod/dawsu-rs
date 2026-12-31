# What to test

Plain test steps for the next dawsu! test build. The test helper's "What to test" tab shows the
steps added here since the last test build, grouped under each area heading.

How to add a step: put it under its `## Area` heading as one line that starts with `- `.
Write what to do, then a dash, then what you should see. Use plain words a hitsounder knows,
at most about 25 words, and no code names or commands. Steps for developers do not belong here.

## Mascot

- Leave the mascot alone for a few seconds — it bobs and does small hops.
- Move the mouse over the mascot — it perks up.
- Click the mascot — it jumps and the helper panel opens.
- Drag the mascot — it swings while you drag it.
- Send a message to Claude — while Claude thinks, the mascot tilts its head and 3 pink dots bounce above it.
- Start a bug recording — the mascot drums fast until the recording ends.
- Press Point at it — the mascot stands on tiptoe and leans toward the mouse.
- Save a bug — the mascot cheers.
- Save a bug, then press Point at it and click something — each time a pink speech bubble with a tsundere line shows.
- Save a UI idea, start a recording, click the mascot, or get a Claude reply — each time a pink speech bubble shows.
- Do two of these quickly — only one speech bubble shows at a time, and it fades after a few seconds.
- Click a speech bubble — it closes at once.
- Open More and tick Beta tester lines, then save a bug or click the mascot — the speech bubble never calls you Yoge.
- Send a message and close Claude Code before it answers — the 3 pink dots stop after about a minute.
- Drag the mascot to another place and let go — it stays there, also after you close and open dawsu!.
- Press Minimize in the helper panel — only the mascot stays; click the mascot to open the panel again.
- Look at Fit, the zoom buttons, bookmark Remove and the Save message — the mascot and panel cover none of them.
- Start a bug recording — the mascot stays where it was and does not jump over the zoom buttons.

## Beta helper

- Start the beta build for the first time — a small box asks "Use the test helper?" with Yes and No.
- Click No, then close and open dawsu! — the box does not come back and there is no mascot.
- Open Help and tick Test helper — the mascot comes back; untick it and the mascot goes away.
- Open Preferences, General — Show the test helper and Developer tools switches show, each with a hover tip.
- Click the mascot the first time — three short cards explain the helper; Next, Back and Skip work.
- Click Got it, close and open dawsu!, click the mascot — the cards do not come back.
- Write a few words under Report a bug and click Save report — a zip file appears in the reports folder.
- Untick App version and open Show what goes in — the version line is gone from the text.
- Type a path with your Windows user name, open Show what goes in — the name shows as <user>.
- Click Copy report and paste it in Notepad — the same text as Show what goes in.
- Click Open GitHub issue — the browser opens a filled-in new issue and the reports folder opens.
- In this build without the GitHub setup — a line says sending is not set up yet; no send buttons show.
- Start dawsu! with the dry run on, write a report, click Send without an account — "Dry run done: nothing was sent."
- Hover Upload my screenshot publicly — the tip names the public repository YogeGod/dawsu-report-media. The box is off when the form opens.
- With the dry run on, click Sign in with GitHub — a code shows, then "Signed in as @dry-run-tester".
- Click Turn off the helper in the panel — the mascot goes away until you turn it on in Help.

## Open from osu!

- Keep a map open in the osu! stable editor, with osu! installed outside the normal folder. Use File, Open from osu! — dawsu! opens that map.

## Lanes and hits

- On the Drums tab, press Default — the 12 skin lanes show, and lanes with other hits show under "Other lanes in this map".
- Add a whistle with W in the Inspector — the hit shows in a lane row; no hit is hidden anywhere.
- Copy two hits and paste them where one hit already is — the status says "Pasted 1 hit · 1 already there (kept)".
- In Default mode, put a skin hit on a moment that has an index 2 or file hit — both hits stay.
- In Default mode, select some skin hits and drag a Volume stroke — only the selected hits change; an index 2 or file hit on the same moment keeps its own volume.
- On a slider, press W, then Undo — the whistle lane that W added is gone again.

## Toolbar in a narrow window

- Make the dawsu! window about 800 px wide on the Drums tab — nothing in the toolbar goes past the window edge.
- At that width, look for Vol and the Focus | Studio switch — both stay in the row; the switch shows "F | S", and hovering shows the full names.
- At that width, click "…" at the end of the toolbar — the hidden controls are in that menu, Compact toolbar too.
- Make the window narrow, then wide again — the toolbar looks the same as in a window you open at that width.

## Export

- Export the same map twice into two different folders, with unsaved edits — both exports have the same sample numbers, and no sample file is written twice.
- Compare the hit counts in the status bar, the Overview and Export — they use the same words: sounds and moments.
- Export a map with a hit that does not fit — the Export button still works, and the open row says why, with a button to its time.
- Export a mapset that also has an osu!mania difficulty — its row says it is skipped, and the other difficulties are written.

## Sliders

- Double-click a slider body bar — the body sound changes. Press Ctrl+Z — the sound comes back and no extra empty lane stays.

## Sample Editor

- Change a sound, then press Undo or Reset — the Zero-crossing snap and Remove leading silence boxes show the real state.
- Tick Remove leading silence on a sound with no silence — it says "Nothing to trim: the sound starts within 0.5 ms".
- Open a sound with no edits — no A/B switch shows.

## Toolbar and playback

- Look at the top toolbar in Focus and in Studio — a "Focus | Studio" switch shows in both, with the current one lit.
- Click any button, then press Space — playback starts or stops; the button is not pressed again.

## Save

- Click the arrow next to Save — a menu opens with Silent hitnormals (on) and the reload reminder, and it stays open while you flip a switch.
- Draw a snare alone on a circle, press Ctrl+S and play the map in osu! — you hear only the snare, and the message counts it.
- Turn on "Also export to my difficulties" in the Save menu, draw a hit and press Ctrl+S — the other difficulties get it too, and one message says so.
- Turn Silent hitnormals off in the Save menu and press Ctrl+S again — in osu! the skin's hitnormal plays under the snare.
- Open a copied map where your own green line sits on a hit, change that hit's sound, then Save — the .osu has one green line there, not two.
- Copy hitsounds to another difficulty that has its own green line on a hit — that difficulty keeps one green line there.

## Songs browser

- Open the Songs browser without osu!.db — it says "BPM, stars and other map stats need osu!.db (not found)".

## Chat

- Write a message to Claude and press Send — an answer from Claude shows in the chat.
- Open the helper's chat with no Claude Code session running — it says "Claude not connected". Ask Claude Code in the repo to follow `tools/test-helper/README.md` — within a few seconds it says "Claude: listening".

## Point at it

- Press Point at it, then click a button in the app — the button gets an outline and goes with your next message.
- Press Forget it — the button is no longer attached to your next message.
- Press Point at it and click a button — the line under the chat shows the button's name in quotes, for example Pointing at: "Snap 1/4".

## Record a bug

- Press Record a bug, drag a box over the bug, press Record and wait 5 seconds — the recording ends by itself.
- Write what went wrong and press Save bug — a new bug folder with a short clip of the box and your note is saved.
- Make the dawsu! window bigger than 1920x1080 and try to record — it tells you to make the window smaller.

## What to test

- Open the What to test tab — the steps show grouped under area headings such as Mascot and Chat.
- Make the dawsu! window tall (1600x900 or more) and open What to test — about 14 steps show at once.
- Click ✗ on a step — the mascot says a short line about the failed step.
- Tick a step, close dawsu! and open it again — the tick is still there.
- Click the ✗ box next to a step — the step turns red with a cross; click it again to clear it.
- Click ✗ on a step — a box opens; write what is broken and press Save — your note shows under the step.
- In the next test build, look for steps you did not tick — they come back marked "from an earlier build".
- Press Show developer notes at the bottom of the list — notes for developers open; press it again to hide them.

## UI ideas

- Open the UI ideas tab, write an idea and press Save idea — the idea shows in the list.
- Press Create HTML/PNG mockup on an idea — once Claude has made it, a picture shows on the idea.
- Click the picture on an idea — it shows bigger in the middle of the window. Press Close picture, Esc or click outside it — it closes, and nothing in the map changes.
- Press Send to queue, then Yes, add it — the idea is added to the work queue once, never twice.

## Drum Map Setup

- Open a copied map with the Drums view off. Click the box icon next to Drums, then Drum Map Setup… — no default kit row shows Unassigned.

## Slider ticks

- Open a copied map with your own green line on a slider tick: sample index 2 or higher, changing SV or kiai — no custom tick sample shows.
- Save that map without changing that slider — your own green line stays the same in the .osu file.

## Version

- Open File, then Preferences…, then Updates — it shows the version of this test build.

## Fresh start

- Open a new test build — dawsu! starts like it does for a new user (first-run screens, default panels); your normal dawsu! settings are not changed.
