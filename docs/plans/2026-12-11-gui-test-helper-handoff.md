# GUI Test Helper: handoff (2026-12-11, evening)

For the next agent (ChatGPT 6.3 Astra). Read this file first, then the sources in section 2. Everything you need to continue is here or linked from here.

## 1. Where the work is

| What | Value |
|---|---|
| Repo | `YogeGod/dawsu-rs` (Rust + egui 0.37 osu! hitsounding DAW; app is `apps/native`, package `dawsu-native`) |
| Your worktree | `E:\dev-caches\wt-helper-astra` (work ONLY here) |
| Your branch | `feat/gui-helper-astra`, made from `1d931b6c` (= `feat/gui-test-helper` tip, with local `main` `ba6eb881` merged in) |
| Main helper branch | `feat/gui-test-helper` in `E:\dev-caches\wt-gui-helper`. Do NOT edit that folder: the previous agent runs the test build 4 check there until about 22:15. Your branch gets merged into it later by the orchestrator or the owner. |
| Main checkout | `F:\GitHub\dawsu-rs` on `main`. Do not touch it. |
| Pushed? | Nothing is pushed. `feat/gui-test-helper` is local only. |
| Last test builds | Build 3: `E:\dev-caches\dawsu-test-build-3\` (commit `0b316302`). Build 4 is being made from `1d931b6c`. |

## 2. Read first (in this order)

1. This file.
2. Plan (the full design, 439 lines): `E:\Obsidian\Workspace\dawsu-rewrite\plans\2026-12-11-gui-test-helper.md`. Sections 3.1-3.9 are the design; the "S0 done" to "S8 done" sections are what each slice built.
3. Owner decisions: `E:\Obsidian\Workspace\dawsu-rewrite\DECISIONS.md`, section "2026-12-11: GUI Test Helper in test builds" (line ~215) and "2026-12-11: Tsundere mascot voice + issue roasts" (line ~245), plus every bullet below them that names the helper or the mascot. These are binding.
4. Claude-side skill (how a chat session answers the app): `.agents/skills/test-helper/SKILL.md`.
5. Owner wiki page: `docs/wiki/GUI-Test-Helper.md`. Build 3 findings for the helper: `docs/plans/2026-12-11-build3-ui-findings.md` section F, and `docs/plans/2026-12-11-build3-bug-fixes.md` T9 and the rows for 97 and "Recording?!".
6. Repo rules: `AGENTS.md`, `CLAUDE.md`, `apps/native/AGENTS.md`, `crates/dawsu-test-helper/AGENTS.md`.

## 3. What the helper is (one paragraph)

A test build of dawsu! (built with cargo feature `dawsu-native/test-helper`, never in releases) has a mascot (the owner's pink drum) with a chat panel. Tabs: chat, Record a bug (drag a box, Record 5 s, saves PNG frames + GIF + note + app state into `%LOCALAPPDATA%\dawsu-rs\test-helper\bugs\<id>\`), Point at it (AccessKit pick of a widget), What to test (checklist built at build time from CHANGELOG, commits and run-log "manual test" steps; ✓ / ✗ with a "What is broken?" note; unticked items carry over), and UI ideas (idea + context picture, "Create HTML/PNG mockup" and "Send to queue"). The app talks to a Claude Code session only through JSON files in `test-helper\outbox` and `inbox`, read by the `dawsu-helper` CLI (`crates/dawsu-test-helper`). No network, no API key in the app. The mascot says tsundere lines in pink speech bubbles (`quips.rs`, `bubble.rs`). Test builds use their own settings profile and reset it to new-user defaults once per new build (`profile.rs`).

## 4. Code map

| Area | Files |
|---|---|
| Channel crate (protocol, inbox/outbox, claim, lock, recording buffer, bug writer, checklist builder, ticks, ideas, tokens schema, CLI `dawsu-helper`) | `crates/dawsu-test-helper/src/` (`protocol.rs`, `mailbox*`, `lock.rs`, `recording*`, `bug*`, `checklist*`, `ideas*`, `tokens*`, `listener.rs`, `marker.rs`, `cli*`, `bin/`) |
| App UI (all behind `#[cfg(feature = "test-helper")]`) | `apps/native/src/test_helper/`: `mod.rs` (plugin + `end_frame`), `panel.rs`, `layout.rs` (saved mascot spot + minimized, `panel.json`), `mascot.rs` (faces per state + motion), `bubble.rs`, `quips.rs` (line sets per event), `picker.rs`, `box_tool.rs`, `recorder*.rs`, `clip.rs`, `checklist_ui.rs`, `ideas_ui.rs`, `ideas_io.rs`, `state.rs`, `tokens.rs`, `profile.rs`, `worker.rs`, `tools.rs`, `tests.rs` |
| Mount point (0 lines in `lib.rs`) | `apps/native/src/debug_drawer.rs` (`#[path]` module line, plugin add, `end_frame` call) |
| Mascot pictures | `apps/native/assets/test_helper/` |
| Smoke tests | `apps/native/src/smoke_tests/test_helper*.rs` |
| Test build script | `tools/make-test-build.ps1` (separate target dir, marker check, copies exe + CLI, builds the checklist) |
| Release proof | `crates/dawsu-application/tests/architecture.rs` (feature not reachable from default), marker scans in `tools/package-*.ps1/.sh` and `.github/workflows/release.yml` |

Hard rules from the design (keep them):
- Draw from `test_helper::end_frame(ctx)`, never inside egui plugin hooks (debug-build deadlock in `on_widget_under_pointer`, plan 3.2).
- ROOT viewport only; every hook returns early otherwise.
- Inbound messages carry ids, never paths; resolve under `test-helper\ideas\` with a containment check.
- No file IO on the egui thread: the worker does it (60 Hz rule).
- All writes through `dawsu_foundation::safe_write`.
- Files under 600 LOC (hard cap 800 non-test LOC).

## 5. Status

Plan slices S0-S8 are DONE, and so are these owner additions:

| Done | Commit(s) |
|---|---|
| Tsundere speech bubbles, TEST line set | `890ab699`, `89887379` |
| What to test: plain steps by area, developer notes hidden; edited step counts as new | `866f85c9`, `fcdf3612` |
| ✗ fail mark + "What is broken?" note | `4c885f44`, `c15d84c6` |
| Own test profile, fresh once per build | `b6fd4198`, `a7939b4e` |
| "Claude: listening / not connected" from the `wait` heartbeat (`listener.json`) | `1516ebd0`, `a43e2ab9` |
| Owner's drum mascot, 6 faces (one per state) + motion per state | `289719be`, `ff96addc`, `037eb64e`, `41233429`, `98c97a49` |
| T9: mascot + panel stop covering controls (saved spot, Minimize, nearest free corner while recording) | `65ec16c8`, `bcf1434c` |
| Recording quip timing (Astra item 1) | Record and Enter trigger the line only on success. Hide it when the crop would catch it. |
| Owner addition on Astra, 2026-12-11 | Pink floral helper, continuous idle drumming and Japanese greeting and bug-saved clips. The owner requested voice for these two events, superseding the earlier text-only decision. More → Mute mascot lasts for the session. (`ef065653`, `b337d062`) |
| Backlog items 2-9 (Claude Opus 5.5, after Astra ran out) | `3dc6c578` (2), `e2cfecfb` (3), `5733d348` (4), `e6c3c6d9` (5), `c26791dd` (6), `6f6e6771` (7), `91ee89b4` + `8eebd243` + `214bb524` (8), `4aa99e03` (9), `d072cc89` (fmt) |
| Item 10: beta-user helper plan, waiting for the owner | `264637d1` (`docs/plans/2026-12-11-beta-helper.md`) |

Note: S6 (UI ideas tab) was committed as `95e4b20e wip(...)`; later steps built on it and its tests pass, but give the ideas flow one manual check.

## 6. Backlog, in the order to do it

Do these on `feat/gui-helper-astra`, tests first, one commit per item. Items 1-6 are small and found in build 3 testing; 7-10 are bigger owner ideas.

1. **Recording quip timing. Done.** Five recording smoke tests passed, including the tight crop and early stop.
2. **✗ gets a mascot reaction (48). Done** (the line set and trigger were in `4c885f44`; `3dc6c578` adds the smoke check). Add a "step failed" quip set (sympathetic tsundere, same voice as the others) and trigger it on ✗.
3. **"Point at it" top edge (47). Not reproduced:** a click at every edge arms it at 1x, 1.25x and 1.5x, with a full list and a long chat (`e2cfecfb`, guard test only). Re-check on build 4. The first click at the button's top edge did nothing. Use the full button rect for the click area.
4. **Pick label (46). Done.** Status says `Pointing at: Unknown "Snap 1/4"`. Drop the raw role name: `Pointing at: "Snap 1/4"`.
5. **Thinking dots. Done** (the dots existed; they now stop after 60 s, and an earlier run's message does not start them). Three bouncing pink dots above the mascot while Claude is thinking (after a chat is sent, until a reply or 60 s).
6. **Checklist accessibility (97). Done.** A row scrolled out of view keeps its AccessKit box over the "More" button, so a screen-reader click toggles a step. Do not register widgets for rows outside the visible scroll area.
7. **List height (45). Done:** the list grows with the room above or below the mascot, up to 440 pt (about 14 steps at 1600x900); the drag grip was left out. The owner can close `R-HELPER-LIST-HEIGHT`. "What to test" shows about 2 steps at a time. Queue task `R-HELPER-LIST-HEIGHT` has a mockup (`ravenseat info R-HELPER-LIST-HEIGHT --json`, read only). Tell the owner when you do it, so the queue task is closed; never run other `ravenseat` write commands.
8. **Mockup thumbnail. Done:** a click on the thumbnail shows the picture up to 85% of the window, as an in-app overlay over a dimmed backdrop (the closing click never reaches the editor). About 120 px and does not open bigger. Click opens the PNG in a larger window.
9. **Tsundere step 2: public line set. Done:** `LineSet::Public`, 54 lines (47 tested TEST lines + 7 new), previewed with More → Beta tester lines. Owner decision: step 1 was a large TEST set (done). Step 2 is a public/beta set that includes the owner's tested lines. Roast only the owner (the dev), never the user. Keep it built in, no AI at runtime.
10. **Beta-user helper: PLAN ONLY, no code. Plan written** (`docs/plans/2026-12-11-beta-helper.md`); next: owner approval, then `/plan-review`. Owner decision ("Beta-user helper", DECISIONS.md): a separate build flavour for beta users with bug report + box recording, Point at it, UI ideas (no mockups) and the mascot; no Claude chat, no checklist. Delivery: the helper pre-fills a GitHub issue (text + app info) and opens it in the user's browser; the user attaches the GIF and presses Submit (no server, no key in the app). Write `docs/plans/<date>-beta-helper.md` and stop for the owner's approval. It changes the "test builds only" release proof (3.9), so it needs a red-team review before any code.

Not yours (owner decided elsewhere, leave alone): the GitHub issue roast agent (generated by an agent per issue, not in the app), the crate-split plan, the UX Lab (`E:\dev-caches\wt-ux-lab`), queue tracks in `F:\GitHub\dawsu-rs`.

## 7. Build and test (this PC)

Before EVERY cargo command, in the same PowerShell call (other builds run on this PC at the same time; this picks the target dir and job count so builds do not run out of memory):

```powershell
. C:\Users\yogem\.agents\skills\dawsu-parallel-builds\scripts\build-env.ps1 -Worktree E:\dev-caches\wt-helper-astra
```

Checks (from the plan, section 6):

```powershell
cargo nextest run -p dawsu-test-helper
cargo nextest run -p dawsu-native --features test-helper
cargo clippy -p dawsu-native -p dawsu-test-helper --features dawsu-native/test-helper --all-targets -- -D warnings
cargo check -p dawsu-native --locked
cargo fmt --all -- --check
node tools/verify-handoff.mjs --auto
```

Run targeted tests while you work; run `node tools/verify-handoff.mjs --auto` once before you hand back. Show exit codes in your report.

Making a test build is the orchestrator's job (`tools/make-test-build.ps1` into a new `E:\dev-caches\dawsu-test-build-N\` folder). Do not overwrite `dawsu-test-build-3` or the build-4 folder.

## 8. Rules

- Never push, open a PR, post on GitHub, merge into `main`, tag, or run `cargo clean`.
- Never delete or weaken a test. Red first, then green; keep both runs in your report.
- Commit with a path list: `git commit -m "..." -- <files>`. End each message with a `Co-Authored-By:` line for your model.
- Never open, copy or edit the owner's maps, osu! install or `%LOCALAPPDATA%\dawsu-rs` real settings. Test on `tests/fixtures/` or copied maps.
- Strip `\\?\` from canonical paths before showing them (`display_path`).
- No new third-party dependency without the owner's yes.
- UI text: read `docs/research/` and `docs/DESIGN.md` first; plain osu! hitsounder words.
- Questions for the owner: one at a time, recommendation first, plain words.
- Write one run-log entry: `E:\Obsidian\Workspace\dawsu-rewrite\agents\runs\2026-12-11-gui-test-helper-astra\<HHMMSS>-helper-astra.md` (make the folder; earlier slices are in the sibling `2026-12-11-gui-test-helper-s*` folders) (files changed, checks with exit codes, decisions, what is left). Keep section 5 and 6 of this file current and commit it.

## 9. Done when

Items 1-8 are committed on `feat/gui-helper-astra` with tests; item 9 has its line set and a test that every set is non-empty and has no repeats; item 10 is a plan file waiting for the owner. The checks in section 7 exit 0. Report: tip SHA, commits per item, check exit codes, what is left, owner questions.
