# GUI Test Helper (test builds only)

[← README](../../README.md) &nbsp;|&nbsp; [Reporting Bugs](Reporting-Bugs.md) · **GUI Test Helper**

The GUI Test Helper is a pink drum with a floral chat panel. It lives only in **test builds** of dawsu!. You can point at an element, record a short clip of a bug, tick off what to test, and write down UI ideas.

Click the drum to open the panel and hear “おっす！” The drum teases Yoge in Japanese after a bug report saves successfully. Both clips play locally through the sample preview output and can interrupt a preview. They stay out of your map and exports. Choose **More → Mute mascot** to silence both for this session. **More → Beta tester lines** makes the drum's speech bubbles use the lines planned for beta builds, so you can try them (this session only).

> [!NOTE]
> This page is for the owner and testers. Normal dawsu! releases never contain the helper. The proof is in [Never in a release](#never-in-a-release).

---

## 0. The public beta helper

The beta build (`--features beta-helper`) has a smaller helper made for public beta testers: report a bug or share an idea in about 30 seconds.

- **First start:** a small box asks **Use the test helper?** with **Yes** and **No**. It says you can change this later. The answer is kept; the box never comes back.
- **On and off:** **Preferences → General → Show the test helper**, or **Help → Test helper**. When it is off there is no mascot, no panel and no background thread. **Help → Report a bug or share an idea…** turns it on and opens the form.
- **Intro:** three short cards the first time the panel opens (**Next**, **Back**, **Skip**, **Got it**). Every control has a hover tip in plain words.
- **The form:** **Report a bug** or **Share an idea**, one text box, and a tick box for each item that goes in: **Screenshot of the window**, **App version**, **Windows version** (**System version** on Linux), **Crash log** (the last 200 lines of `crash.log`). **Show what goes in** shows the exact text, and below it the exact issue text each send button sends (with its footer). Your user name is replaced by `<user>` everywhere.
- **Ways out:**
  - **Send to GitHub** (after **Sign in with GitHub**): the issue is made in the tester's name. Sign-in shows a code; the tester types it on GitHub. The sign-in is kept in the Windows Credential Manager; **Sign out** forgets it. The screenshot is never uploaded on this route.
  - **Send without an account:** the [report relay](../../tools/report-relay/README.md) makes the issue, marked `anonymous`. The screenshot goes along only when **Upload my screenshot publicly (it may show private info)** is ticked (off by default); it then goes to the public repository `YogeGod/dawsu-report-media`.
  - **Save report:** a zip file in `%LOCALAPPDATA%\dawsu-rs\reports\` (`report.md` and `screenshot.png`). It is also saved before every send.
  - **Copy report** and **Open GitHub issue** (a prefilled issue in the browser; drag the zip file in).
- **Not set up yet:** a build without the GitHub App's client id and the relay address shows no send buttons. It says so in plain words and keeps the zip and the prefilled issue. The owner's setup steps are in the [relay README](../../tools/report-relay/README.md#owner-setup-about-10-minutes).
- **Dry run:** start the exe with `DAWSU_HELPER_DRY_RUN=1`. Both send routes show, nothing is sent, and each call is listed in `%LOCALAPPDATA%\dawsu-rs\reports\dry-run.log`.
- **Developer tools** (**Preferences → General → Developer tools**, off by default): the chat with Claude, **Point at it**, **Record a bug**, **What to test** and **UI ideas** below. A test build (`--features test-helper`) turns them on after **Yes**.

Nothing leaves the PC before a click on a send button. Sent reports are public on GitHub.


## 1. Make a test build

1. Close any test build that is open.
2. In the repo folder, run `pwsh tools/make-test-build.ps1`.
3. Start `E:\dev-caches\dawsu-test-build\dawsu-native.exe`. The title bar starts with the build number, for example **dawsu! TEST #25**. Click the number beside the helper's name to copy the full title, including the local build time, Git revision and app version.

Each new test build gets the next number, even if the code is unchanged. Reopening it or copying it into a playtest keeps its number. The first number follows the local helper's recorded build count. Checklist refreshes leave the counter alone. A `-dirty` suffix means the working folder had uncommitted changes when the build started.

The script:

- builds into its own folder (`E:\dev-caches\cargo-target-test-helper`), never into the repo's `target` folder;
- checks that the new exe carries the test-build marker;
- copies `dawsu-native.exe` and `dawsu-helper.exe` to `E:\dev-caches\dawsu-test-build\`;
- makes the "What to test" list for this build.

The script stops with "Close the test build first" when the test build is still open. It refuses the `inspection` feature: Claude does not click in the app.

## 2. Start the Claude Code side

Open a Claude Code session in the repo and ask it to follow [`tools/test-helper/README.md`](../../tools/test-helper/README.md). The session waits for your messages with `dawsu-helper wait` and answers in the chat box. The app and the session talk only through files on this PC (see [Where the files are](#where-the-files-are)). There is no network port and no API key in the app.

Only that Claude Code session answers. A line above the message box shows whether it reads your messages:

- **Claude: listening** — the session runs `dawsu-helper wait` (or answered in the last 15 seconds).
- **Claude not connected: ask Claude Code to follow tools/test-helper/README.md** — nobody reads. A message you send now still goes out, with the note "Sent. Claude will see it when it connects."

Replies that Claude wrote while dawsu! was closed show in the chat the next time it starts, marked "Claude (earlier reply)". When the message folder fills up with no session reading it, the panel shows "Claude is not reading".

## 3. The helper panel

Click the mascot in the main window to open or close the panel. Drag the mascot to move it. The helper is in the main window only, never in a detached Map Preview.

| Tool | What it does |
| :--- | :--- |
| **Chat** | Write what you see and press **Send**. Claude answers in the same box. While Claude thinks, three pink dots bounce above the mascot; they stop when the reply comes, or after 60 s if no reply comes. Claude can also light up an element with a short outline. |
| **Point at it** | Click the element you mean (Esc cancels). The click does not reach the app. The status line names it, for example `Pointing at: "Snap 1/4"`. The element goes with your next message. On a drawn area (timeline, waveform) the helper sends the spot and a small box around it. |
| **Record a bug** | Drag a box over the bug, then press **Record** (or Enter). See [Recording a bug](#4-recording-a-bug). |
| **What to test** | Plain click-and-check steps for what is new since the last test build, grouped by area (Mascot, Chat, Drum Map Setup and so on). The steps come from `docs/testing/what-to-test.md`. In a tall window the list grows to show more steps at once (about 14 at 1600x900); in a small window the panel stays inside the window. Tick the ✓ box when a step works. Tick the ✗ box when it is broken: the step turns red and a box opens for what is broken (Enter or **Save** keeps the note; Shift+Enter makes a new line). Click ✗ again to clear it. Steps you did not tick come back in the next build, marked "from an earlier build"; broken steps come back too, marked "failed in an earlier build" with your note. Notes for developers (commits, CHANGELOG lines, agent run-log steps) stay hidden; **Show developer notes** at the bottom opens them. |
| **UI ideas** | Write a UI idea, if you like with **Point at it** or a dragged box. **Create HTML/PNG mockup** asks Claude for a mockup in dawsu!'s own look (default dark palette). **Send to queue** turns the idea into a work-queue proposal, only after you confirm the click. Each idea shows a thumbnail and a status: new, mockup asked, mockup ready, sent to queue. Click a thumbnail to see the picture bigger, in the middle of the window over a dimmed app; **Close picture**, Esc or a click outside closes it. The click that closes it never reaches the map. |

## 4. Recording a bug

1. Click **Record a bug**.
2. Drag a box over the area of the bug. Drag again to change it, or press Esc to cancel.
3. Press **Record** or Enter. The panel shrinks to the mascot with a red dot and a 5-second countdown. Its recording bubble appears only once recording starts and only if it fits outside your box.
4. Make the bug happen. Press Esc or click the red dot to stop early.
5. Write a note and click **Save bug**, or click **Discard**.

What is recorded:

- Only the area inside your box. There is no always-on recording: nothing is recorded before you press **Record**.
- At most 5 seconds, 4 pictures a second (20 pictures).
- One bug folder holds the pictures as PNG files, `clip.gif` (at most 960 px wide), your note, `state.json` (screen, mode, playhead, selection, the open map's path) and `meta.json`.

Limits:

- **Recording is blocked in windows larger than 1920x1080 pixels** (screen pixels, so 125 % scaling counts). The helper says "make the window smaller to record". Make the window smaller, then try again.
- A hidden or minimised window gives no pictures. The recording ends after 7 seconds with what it has.
- A box over very busy content can fill the 64 MiB limit before 5 seconds. `meta.json` then says why the recording ended.

## 5. Privacy

> [!IMPORTANT]
> The app sends nothing off this PC. It only writes files in its own folder.
>
> When the Claude Code session reads a bug or idea folder, those pictures, notes and paths go to the model provider as part of that session, as with any file Claude reads. The listener reads only the bug or idea folder. It never opens the map, its `.osu` files or its audio unless you ask for that in the Claude Code chat. Bug folders store the map's path only, never a copy of the map.

## 6. How close a test build is to a release

A test build is not the same exe as a release. It has the helper code, the GIF writer and the "dawsu! TEST" title. After you use **Point at it** once, the app also keeps its accessibility tree on (the same tree a screen reader uses).

With the panel closed and **Point at it** not used, the difference is one flag check per frame and no extra redraws. Check timing-sensitive problems (audio, playback feel) in a real release too.

While a recording runs, the app takes a picture of the whole window every 250 ms. Measured on this PC at 1920x1080: about 2-5 ms extra for each picture, and the slowest frame was about 11-12 ms. That is under one 60 Hz frame (16.7 ms), so you should not see a stutter. Larger windows were not measured, so recording is blocked there.

## Where the files are

Everything is in `%LOCALAPPDATA%\dawsu-rs\test-helper\`:

| Folder or file | What it holds |
| :--- | :--- |
| `outbox\`, `inbox\` | Messages from the app to Claude, and from Claude to the app. |
| `bugs\<id>\` | One folder per saved bug. |
| `ideas\<id>\` | One folder per UI idea, with `mockup.html` and `mockup.png` when Claude made a mockup. |
| `checklist.json`, `ticks.json`, `builds.json` | The "What to test" list, your ticks and the list of test builds. |
| `chat.jsonl` | The last 200 chat lines. |
| `listener.json` | When the Claude Code session last showed it reads the messages (for "Claude: listening"). |

The helper never deletes bug or idea folders. Delete old ones yourself when you no longer need them.

## Never in a release

- The helper code is behind build switches (`beta-helper`, and `test-helper` on top of it) that are off in every normal build.
- The checks (`tools/verify-handoff.mjs` and CI) prove that a normal build does not link the helper or its GIF writer, and they lint and test the helper with the switch on.
- A test build carries a marker. The Windows, macOS and Linux package scripts and the release workflow refuse an exe that has it, also when the build step is skipped.
- Test builds go to their own build folder, so a release package cannot pick one up by mistake.
