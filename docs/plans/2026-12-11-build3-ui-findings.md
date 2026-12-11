# Test build 3: UI findings and fix ideas

Source: four computer-use test runs on test build 3 (commit 0b316302, branch `feat/gui-test-helper`), 2026-12-11 15:46-16:58. Full log: the findings file (`build3-test-findings.md`, items 1-102).

This doc holds the **look, wording and feel** findings: things that work, but confuse, hide or slow the user. Broken behaviour is in the bug plan: [2026-12-11-build3-bug-fixes.md](2026-12-11-build3-bug-fixes.md). Every finding id is in exactly one of the two docs. The index at the end of the bug plan lists all ids.

Status words: **idea** (not planned yet), **queued** (a queue task exists), **owner** (needs an owner decision first).

## Ranking

The UI items are not ranked into the top 10. Do them as small batches by area, after the top 10 bug fixes. Recommended order:
1. New-user first impression (section A): cheap, and every tester sees it.
2. Overlap and layout (section B): mostly one helper change plus R-TOOLBAR-COLLAPSE.
3. Wording (section C): one sweep, about 1 hour.
4. The rest by area.

## A. New-user first impression

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 96 | Opening a real map lands in the read-only Overview, not the editor. The only way in is "Open in editor" at the far right, or a double-click on a row with no hint. The Overview line "No hitsound difficulty with hits: pick the one to compare the others with" is unclear. | Turn "Open new mapsets in the Overview" off by default (Preferences > Editor view), or add a big "Open in editor" button in the middle of the empty Overview. Add the hint "Double-click a difficulty to edit it". Rewrite the line as "Pick a master difficulty to compare the others with". | owner |
| 66 (also 32) | Keysounds tab shows a yellow "No VST3 plug-ins found" warning at once, though the built-in synth works without VST3. | Show the VST3 line only inside the Instrument list, in grey, as "No VST3 plug-ins found. The built-in synth works without them." | idea |
| 55, 18 | Tour step 4 says "The Difficulty card in the Inspector", but that card is in the side panel's Difficulty tab. Tour bubbles sit mid-top and do not point at their target. Buttons move between steps because the box height changes. "Show me" gives no visible highlight. Ctrl+K "tour" does not find "Quick start tour". | Fix the step 4 text. Anchor each bubble next to its target with an arrow. Give the tour box a fixed height so the buttons stay put. Make "Show me" draw a pulsing outline. Add "tour" as a keyword for the palette entry. | idea |
| 21 | A Stars filter "10.0 to no limit" stayed set from an earlier session and hid every mapset. | When any Songs filter is active, show a bar "Filters on: Stars 10.0+ · Clear" above the list, and say "No mapsets match your filters" (not "No matching mapsets"). | idea |
| 100, 56 | Media tab search box shows "clap", so the list shows one file. A user may think the other samples are gone. Cause (measured): it is the text typed earlier, kept in memory across tab switches (apps/native/src/browser.rs:180); nothing fills it from the lane. | Show an active search as a chip "Search: clap ×" and the count "1 of 7 files". | idea |
| 4 | Bookmarks: after Add, Go to / Rename / Remove move to the panel bottom. Empty state says "No bookmarks" twice. (The mascot covering "Remove" is T9 in the bug plan.) | Keep the action buttons in one row under the list. Show "No bookmarks" once. | idea |
| 101 | Error toasts (for example the "Open from osu!" failure) stay on screen for minutes and cover the Overview zoom and Fit controls. | Errors close after about 10 s, or on a click; keep them in a small log under the bell. | idea |
| 32 | Keysounds mode hides the Overview button. The typing hint "A– play" is unclear. (Mascot covering the Media preview is T9; the VST3 warning is 66.) | Keep Overview in the same place on every tab. Hint: "Keys A to ; play notes". | idea |
| 67 | Import .mid opens the picker in the osu! Songs folder. | Remember the last MIDI folder; start in Documents the first time. | idea |
| (no id) | Updates page has no build id (0b316302); "latest: v2.0.0-beta.2" reads odd on a newer test build. | Test builds show "Test build 0b316302 (newer than the latest release)". | idea |

## B. Overlap and layout

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 20, 30 | Half-width window: toolbar goes under the window buttons, lane names cut, helper panel covers half the editor. 125% scale cuts "Add lane". | Already queued as R-TOOLBAR-COLLAPSE (toolbar shrinks, groups fold into a "More" menu). Add: lane names get a tooltip with the full name when cut. | queued |
| 60 (also 30) | The "Base" tab sits in the difficulty tab row but opens a dialog. The Shared Base dialog changes height per tab, so its title and tabs jump. Same for the Sample Editor (78). | Give tabbed dialogs a fixed height (the tallest tab). Move "Base" out of the tab row into a button with a dialog icon, or make it a real tab. | idea |
| 38 | Lane color picker pops up on top of the lanes it colors. | Open the picker to the left of the lane header, not over the grid. | idea |
| 50 | Overview hit marks are 1-2 px tall at 1x zoom. | Minimum 6 px mark height; draw a dot per hit, not a line. | idea |
| 36 | Overview "Mapper: D" is cut off even at full width. | Give the mapper text its own column, or put it on a second line. | idea |
| 74 | Select / Draw / Erase move between tabs (Hitsounds x=320/386/440, Drums x=478/530/592). | Put the tool group first in the toolbar on every tab, so it never moves. Tab-specific buttons go after it. | idea |
| 82 | Mixer view makes the bottom panel much taller and hides lanes 9-16. | Keep the bottom panel height when switching Volume <-> Mixer; let the mixer scroll sideways. | idea |
| (UI feel) | At Fit zoom, circles 3 and 4 overlap and are hard to tell apart. | At dense zoom, shrink circle numbers or draw only every other number. | idea |

Helper and mascot overlap (4, 5, 22, 32, 49, 82 and the UI-feel list) is in the bug plan as top-10 item T9, because it hides real buttons.

## C. Wording

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 6 (also 86) | Export header reads "Normal Source17 lanes · 10 hits" (missing space). | "Normal · source: 17 lanes · 10 hits". The count words are T10 in the bug plan. | idea |
| 68 | Drums > Lane presets: "VST3 Settings & State..." and "Bounce VST3 Kit..." stay clickable when no VST3 is found. | Grey them out with the tooltip "Load a VST3 first". | idea |
| 17 | Mixer FX popup shows developer text "PDC 0 smp · Strip 0 smp". | Hide it, or show "Delay: 0 ms" only when not 0. | idea |
| 37 | Merge settings text "Priority chooses the output sample slot. A merge rule can override the priority for its combination." | "When two sounds land on one hit, the higher one in this list wins. A merge rule can change that for one pair." | idea |
| 99 (also 37) | Difficulty tab shows "Empty 0" in warning yellow at 0. | Grey at 0, yellow only above 0. | idea |
| 95 | File > "Open map folder" reads like an open command. | Rename to "Show map folder in Explorer". | idea |
| 31 | Copy hitsounds: toast "Wrote 1 reviewed files"; review dialog shows the full Temp path. | "Wrote 1 file". Show the path from the mapset folder, not the full Temp path. Grey "Review" until a target is picked. | idea |
| 52, 89 | Copy hitsounds: "Unmatched target hits" defaults to "Overwrite everything" (the riskiest choice). "Keep target hits at 5%" is unclear. | Default to "Keep target hits". Rename the toggle "Keep the target's own hits, at 5% volume" or remove it. Owner question: is "Overwrite everything" the expected default for hitsounders? | owner |
| 88 | Export: "Hitsounds Base difficulty" row has an off toggle and "Left out", with no reason. | Add one line: "Off: the Base difficulty stays out of the .osz. On: it is exported as a normal difficulty." | idea |
| 81 | Mixer (Drums): a box "No clear pitch · Flat · +3 · +4.5" with a C1-C8 axis has no title. | Title it "Sample pitch" and add a tooltip for each button. | idea |
| 61, 78 | Shared Base Rules and Sample Editor rows read backwards: "Mute lane ▾ Rule", slider, value, label. | Label first: "Rule: Mute lane ▾", "Lane: Choose a lane ▾". | idea |
| 80 | Mixer fader scale "6 0 5 10 20 30 40 ∞" has no minus signs. | "+6 0 -5 -10 -20 -30 -40 -∞". | idea |
| 26 | Drums mode lane names "Kick 2", "Snare 2", "Closed Hat 2" with no "1" lanes. | Number only when there are two of one kind; otherwise "Kick". | idea |
| 16 | After "Show 12 default lanes": "* Normal" and "Normal" side by side, the second ones have no icon. | Add a tooltip and a small label: "* = used in this map", "(default)" for the default lane. | idea |
| 29 | The Revert confirm does not say unsaved changes are lost. | "Revert to the last save? Your unsaved changes are lost." (The grey "Revert mapset to original" is in the bug plan.) | idea |
| 46 (helper) | After a pick, status says `Pointing at: Unknown "Snap 1/4"`. | Drop the raw role name: `Pointing at: "Snap 1/4"`. | idea |

## D. Controls that look like something else

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 59 | The "×" at the right end of the toolbar toggles the Compact toolbar; it reads as "close". | Use a "‹ ›" collapse icon with the tooltip "Compact toolbar". | idea |
| 63 | The "1/4" label next to the snap slider looks like a button, but a click does nothing. | Make a click open the snap menu (the same as ▾). | idea |
| 13 | The "1 issue" chip does nothing on click; only "Fix" acts. | A click opens the Difficulty tab with the issue list. | idea |
| 85 | Keysounds "Export to Hitsounds" is a bright orange button even with no notes. | Normal button style; disabled with the tooltip "Add notes first" when empty. | idea |
| 34, 93 | Right-click on a hit deletes it at once, with no menu and no hint in the grid. | Owner question: keep osu!-style right-click delete (show "R-click: delete" in the status bar), or open a context menu (Delete, Copy, Properties). Recommend: keep delete, add the hint, because hitsounders know it from the osu! editor. | owner |
| 84 | Keysounds "Delete track" is plain red text under the Track picker, with no confirm. | Move it into a "⋯" menu, or ask "Delete track X and its N notes?" (undo exists, so a toast with Undo also works). | idea |
| 44 | Inspector W/F/C buttons sit right under the volume slider; a click 10 px too high changes volume. | Add 8 px between them, or put W/F/C above the slider. | idea |

## E. Keyboard, mouse and menus

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 33 | No keyboard way to switch difficulty (Ctrl+Tab does nothing). | Ctrl+Tab / Ctrl+Shift+Tab cycle difficulties. | idea |
| 53 | (By design) Ctrl+wheel scrolls sideways; Alt+wheel zooms in "osu! editor controls" mode. A DAW user expects Ctrl+wheel to zoom; only Preferences says Alt+wheel zooms. | Show "Alt+wheel: zoom" in the status bar hints. On the first Ctrl+wheel, show a one-time toast pointing to the setting. | idea |
| 58 | View > Workspace submenu closes when the mouse crosses the "Lanes" row. | Give submenus a short grace time (about 300 ms) for diagonal moves. Needs a check of what egui allows. | idea |
| 62 | Ctrl+K shows only 2 results ("bookmark" hides "Previous bookmark"). | Show up to 8 rows, scroll for more. | idea |
| 7 | Shortcut search: filtered rows lose column alignment. | Use a fixed-width key column (egui Grid with the same column ids in both states). | idea |
| 28 | Escape and an outside click do not close the Diffs popup. Coverage opens only from its small arrow. | Close every popup on Escape and outside click (one shared helper). Make the whole Coverage row clickable. | idea |
| 2 | Stars slider track is about 100 px for 0-10, so a short drag jumps to 10.0. | Wider track, or two number boxes (min, max). | idea |
| 83 | Keysounds empty state says "double-click in the roll", but a double-click with no track does nothing. | Double-click with no track adds a track and the note. | idea |
| 51 | Quantize dialog shows only "Strength (%)", not the grid it snaps to. | Add "Grid: 1/4 (from the snap setting)". | idea |
| 25 | After "Used lanes only", the "Show 12 default lanes" link is gone; the way back is only in View > Lanes. | Keep a "Show all lanes" link at the lane list bottom in both states. | idea |

## F. Test helper (test builds and the planned beta helper)

These live on branch `feat/gui-test-helper`.

| Id | Finding | Fix idea | Status |
|---|---|---|---|
| 45 | "What to test" list shows about 2 steps at a time. | Already an idea in the queue: R-HELPER-LIST-HEIGHT (with a mockup). | queued |
| 48 | The ✗ fail mark gets no mascot reaction (a ✓ does). | Add a "step failed" quip set (sympathetic tsundere). | idea |
| 47 | The first click on "Point at it" at its top edge did nothing. | Use the full button rect for the click area. | idea |
| (no id) | Mockup thumbnail is about 120 px wide and does not open bigger on click. | Click opens the PNG in a larger window. | idea |
| (no id) | No pink thinking dots above the mascot. | Add three bouncing dots while Claude is thinking. | idea |

## G. Not confirmed (check by eye before planning)

| Id | Finding | Check |
|---|---|---|
| 102 | Maximized window on the second monitor (96 DPI, main monitor scaled) drew only a 40 px strip. | Owner: drag dawsu! to the second monitor and maximize. |
| 19 | Window across both monitors (3840 px): only the left about 1980 px drew. | Same check, window spanning both. |
| 27 | Draw tool once showed a no-entry cursor and Erase active (not reproduced). | Watch for it during normal use. |
| 72 | Ctrl+B added no visible bookmark (the side panel was blocked by the overlay at that time). | Press Ctrl+B, open Bookmarks. |
| 92 | Switching Normal > Hard > Normal clears History to "Opened difficulty". | Check whether Ctrl+Z still undoes the earlier Normal edit. If not, it is a bug (undo lost). |
