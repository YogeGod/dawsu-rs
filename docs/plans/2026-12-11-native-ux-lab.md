# Native egui UX Lab for dawsu-rs: build plan

Dec 11, 2026 · @Ravian Mirande

## What gets built

A design lab that runs the real dawsu! editor instead of a web copy, and swaps one part of the screen at a time for another version while it is running. It replaces the AI Studio mockup as the place to try layouts.

It has to keep three promises:

1. **The baseline is the real editor.** The lab draws "Current" with the same code the app uses (`Native::draw_ui`), on a copied practice map, so fonts, spacing, scrolling and click areas are identical.
2. **Swaps are live and use real egui libraries.** Every version of every part is built into the lab, so switching is instant, needs no rebuild, and keeps the open map and scroll position.
3. **Replacements work.** A swapped-in part is wired to the same editor actions as the original: its mute button mutes, its fader changes volume, its tools draw and erase. No look-only versions.

The picking workflow from the mockup carries over as designed: Pick mode, cycling one part in place, the Keep tray with undo, the guided pass, and the Markdown export of what to carry into the app.

The repo already has the starting point. `apps/ui-workbench` opens the real editor on fixed test maps with no audio, and it is 251 lines. The lab is that idea plus the swapping and picking tools.

This plan is based on the `dawsu-rs` main branch at commit `281bdd4` (11 December 2026) and on Gemini's brief from the AI Studio chat.

It also takes on part of the build 3 UI findings (test build 3, commit `0b316302`, branch `feat/gui-test-helper`). The layout and control findings become things to try in the lab; the section after the build order lists which ones.

## Changes to Gemini's brief

The brief's workflow is right; five of its technical choices do not fit the repo as it stands.

| The brief says | The plan does | Reason |
| --- | --- | --- |
| Build the lab inside `dawsu-native` behind a feature flag | A new sibling app, `apps/ux-lab`, modelled on `apps/ui-workbench`. `dawsu-native` gets only a small switchable hook and no new libraries | A repo test limits which libraries the app and the workbench may use, and the shipped app should not carry eight extra libraries |
| Use the newest version of each egui library | Pin the versions that match egui 0.37, listed under Risks | dawsu is on egui 0.37. Libraries built for a different egui version do not work together with it |
| Icons through the `egui-phosphor` library | Load the Phosphor icon font file directly, or keep dawsu's own icons | `egui-phosphor` has no release for egui 0.37 |
| Versions A to H for all 12 areas | Port G first, then only the items on the carry-over list | Each version has to be written by hand in Rust. 12 areas times 8 versions is 96 pieces |
| Follow `UX_RULES.md` | Copy those rules into the repo first | That file exists only in the AI Studio remix. The repo's design reference is `docs/DESIGN.md` |

Everything else in the brief stays: one saved state per library so nothing resets on a swap, separate ids per version, the fixed-position Keep tray buttons, diamonds for hitsounds, and mode tabs that always match Current.

## Build order

Seven steps, smallest risk first. Each step ends with a check that can be run, and the lab is usable from step 4 on.

1. **Swap points in the real editor.** Add a `ux-lab` switch to `dawsu-native`. With it on, each of the 12 areas records where it was drawn and asks the lab "is there a replacement for me?" before drawing itself. A replacement gets the same editor state and the same actions as the original, so it works. The areas map to existing files: `top_bar.rs`, `transport.rs`, `ribbon.rs`, `mode_tabs.rs`, `shared_base.rs`, `workspace_zones.rs` (inspector and side panels), `lanes.rs`, `cycle_ruler.rs`, `hit_paint.rs`, `mixer.rs`, `status.rs`, `start.rs`, `export.rs`, `theme.rs`.
   - Done when: with the switch off, the app builds exactly as before. With it on and no replacements, a headless screenshot test shows no pixel difference from Current.
2. **The lab app shell.** Create `apps/ux-lab` from the workbench pattern: fixed test maps, no audio, viewport and zoom buttons. Add a half-width window preset next to the three existing sizes, because the build 3 layout problems show at half width and at 125% scale (findings 20, 30). Add the app to the repo's dependency test with its allowed libraries.
   - Done when: `cargo run -p dawsu-ux-lab` opens the real editor on a practice map, and one click puts it at half width and 125%.
3. **Picking logic, with no screen code.** The catalog of changes, pick-one groups, undo and redo, the guided-pass steps, the "show result" resolver, the Markdown export and saving to disk, all as plain Rust. Each catalog entry can carry the build 3 finding ids it fixes, and the export prints them.
   - Done when: unit tests pass for contradictory picks being impossible, undo restoring a Clear, and picks surviving a restart.
4. **Lab controls.** The lab bar, Pick mode with the outline and the docked panel, cycling one area in place, and the Keep tray. One trivial replacement (a restyled status bar) proves the swap works.
   - Done when: you can pick the status bar, flip it between Current and the test version, keep it, and export the list.
5. **First real library swaps: toolbar and toasts.** The tools row laid out with `egui_flex` and with `egui_taffy`, and toasts with `egui-notify`. The new toolbar versions also carry the build 3 toolbar fixes: Select, Draw and Erase first on every tab so they never move (74), wrapping or a "More" menu at half width (20, 30, the queued R-TOOLBAR-COLLAPSE), a collapse icon in place of the "×" (59), and a clickable "1/4" snap label (63). The Pick panel shows the library name and a frame-time readout.
   - Done when: each version can be flipped live on the same map at full and half width, the three tools sit at the same position on all three tabs, and a smoke test draws every version without a crash.
6. **Port layout G, with the build 3 fixes for each area.** Rebuild the parts of G you kept, area by area, as real egui versions: compact top bar, lane headers with the sample file name, the one-row Shared Base strip, the rule link on faders. Each area's new version also takes that area's findings from the table in the next section. The export review list is rebuilt on the `egui_extras` table here.
   - Done when: "All G" in the lab matches the AI Studio G layout, the mode tabs and diamonds are unchanged, and every finding marked step 6 can be shown fixed in the lab.
7. **Panel docking swap.** The whole panel shell in three versions: Current, `egui_dock` and `egui_tiles`, so panels can be dragged and rearranged. All three keep the bottom panel's height when it switches between Volume and Mixer (82).
   - Done when: the inspector, lanes and mixer can be rearranged in both libraries without losing the open map.

The guided pass screen is built at the end of step 4 if time allows, otherwise after step 6. The full repo gate (`node tools/verify-handoff.mjs --auto`) runs before each step is handed over.

## Build 3 findings the lab takes on

Nineteen of the build 3 UI findings are layout or control choices inside the areas the lab swaps, so each new version is built with the fix already in it. In the lab the fix can be flipped against Current before it goes into the app.

| Finding | Area | What the new version does | Step |
| --- | --- | --- | --- |
| 20, 30 | Toolbar | Wraps or folds into a "More" menu at half width and 125% scale. Cut lane names get a tooltip with the full name | 5 |
| 74 | Toolbar | Select, Draw and Erase come first on every tab, so they never move | 5 |
| 59 | Toolbar | The compact-toolbar button gets a collapse icon and the tooltip "Compact toolbar" | 5 |
| 63 | Toolbar | A click on the "1/4" label opens the snap menu | 5 |
| 53 | Toasts | A one-time "Alt+wheel zooms" toast on the first Ctrl+wheel | 5 |
| 60 | Shared Base | "Base" leaves the difficulty tab row and becomes a button, or a real tab. Both are built so you can compare | 6 |
| 61 | Shared Base | Rules rows read label first: "Rule: Mute lane", "Lane: Choose a lane" | 6 |
| 13 | Status bar | A click on the "1 issue" chip opens the issue list | 6 |
| 99 | Difficulty tab | "Empty 0" is grey at 0 and yellow only above 0 | 6 |
| 26, 16 | Lane headers | Lanes are numbered only when there are two of one kind. Default lanes are marked "(default)" | 6 |
| 25 | Lane headers | A "Show all lanes" link stays at the bottom of the lane list in both states | 6 |
| 38 | Lane headers | The colour picker opens to the left of the lane header, not over the grid | 6 |
| 44 | Inspector | The W/F/C buttons move clear of the volume slider | 6 |
| 80, 81, 17 | Mixer | Signed fader scale (+6 to -∞), a "Sample pitch" title, no developer text in the FX popup | 6 |
| 82 | Mixer | The bottom panel keeps its height when switching Volume and Mixer; the mixer scrolls sideways | 6, 7 |

The other UI findings do not need the lab and stay in their own batches: most of the wording sweep (section C), the new-user items (section A), the Overview screen (36, 50), keyboard and menu behaviour (section E), the test helper (section F) and the unconfirmed items (section G). When the lab rebuilds an area, it uses the corrected wording for that area.

Three findings wait for your decision and are not built either way: 96 (a real map opens in the Overview), 52 and 89 (the default for unmatched hits when copying hitsounds), and 34 and 93 (right-click deletes a hit).

## Risks and open questions

The library versions are settled: eight of the nine libraries in the brief have a release for egui 0.37, and those eight work together in one project.

| Library | Version for egui 0.37 | Used for |
| --- | --- | --- |
| `egui_dock` | 0.22.0 | Draggable, dockable panels |
| `egui_tiles` | 0.18.0 | Tiled panel layout, the alternative to docking |
| `egui_taffy` | 0.16.0 | Web-style flexible and grid layouts for toolbars |
| `egui_flex` | 0.9.0 | Wrapping rows for toolbars |
| `egui-notify` | 0.24.0 | Pop-up notifications |
| `egui_animation` | 0.14.0 | Short fades and slides |
| `egui_plot` | 0.38.0 | Graphs, as an experiment for the volume panel |
| `egui_extras` | 0.37.0 | Tables for the export review and lane rows |
| `egui-phosphor` | none | Icons. Its releases skip 0.37 (0.14.0 is for egui 0.36, 0.15.0 for 0.38) |

Versions were read from the crates.io index on 11 December 2026. The eight were checked by resolving them together in a scratch project, which gave a single egui 0.37.0. They were not compiled against dawsu.

Moving dawsu to egui 0.38 would not help: `egui_taffy`, `egui_flex` and `egui-notify` have no 0.38 release yet.

**Risks**

- **The swap points touch the real drawing code in about a dozen places.** The switch keeps the shipped app unchanged, and the pixel comparison in step 1 is the proof.
- **Working replacements cost more than look-only ones.** Each new version has to be wired to the real editor actions and tested, which is why only G and the kept items get ported first.
- **Docking is the hardest swap.** The editor's panels have fixed sizes and are drawn in one long function (`draw_ui` in `lib.rs`, with `editor_screen.rs` and `workspace_zones.rs`). The docking libraries need each panel as a separate piece, so step 7 may need those files split first.
- **The build 3 findings come from a different branch.** They were logged on `feat/gui-test-helper` (commit `0b316302`), and this plan was checked against main (`281bdd4`). That branch and the queued task R-TOOLBAR-COLLAPSE were not visible from here, so the lab work has to be lined up with both before step 5.
- **The file-size rule.** No source file may pass 800 lines, and `start.rs`, `export.rs` and `inspector.rs` are already past it by raw line count. Swap points in those files may need a small extraction first.
- **The area-to-file list in step 1 is from file names.** It was not confirmed line by line and gets checked when step 1 starts.
- **Every change needs the repo's merge gate and an independent review**, so the lab arrives as several pull requests, not one.

**Open questions**

- [ ] A new `apps/ux-lab` app (recommended), or grow the existing `apps/ui-workbench`?
- [ ] Port only G and the carry-over list (recommended), or more of A to H?
- [ ] Phosphor icons through the font file, or keep dawsu's current icons for now?
- [ ] Which library swap matters most to see first? The plan starts with toolbar layout and toasts and leaves docking for last.
- [ ] Should the lab have sound? The workbench it copies runs with no audio device. A sound switch would go into step 2; how much work that is has not been checked.
- [ ] Finding 60: should "Base" become a button or a real tab? The lab builds both unless you already know.
