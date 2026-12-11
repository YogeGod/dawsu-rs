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
- Open More and tick Beta tester lines, then save a bug or click the mascot — the speech bubble never calls you Onii-sama.
- Send a message and close Claude Code before it answers — the 3 pink dots stop after about a minute.

## Chat

- Write a message to Claude and press Send — an answer from Claude shows in the chat.
- Open the helper's chat with no Claude Code session running — it says "Claude not connected". Start /test-helper in Claude Code — within a few seconds it says "Claude: listening".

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
