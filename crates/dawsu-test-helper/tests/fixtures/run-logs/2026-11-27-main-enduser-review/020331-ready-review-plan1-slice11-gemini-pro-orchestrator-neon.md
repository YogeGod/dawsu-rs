---
worker: ready-review-plan1-slice11
model: gemini-pro-orchestrator-neon
date: 2026-11-28
branch: t3/p0-slice11-colour-theme
commit: a5c2327e988840280de4cc9fd81f9548977407b3
base: 0cf1cc5
verdict: READY (with uncommitted review fixes in worktree)
---

# Ready Review: Plan 1 Slice 11 (Colour Theme Contrast, `inkFor`, `--ink-on-dark`, `design-colours` Guard)

LOADED: ready-review, caveman | RULES: ff5a3479 | LOG-SEEN: 014740-plan1-slice11-claude-opus-5-5.md

## Audit Verdict

**READY** after applying targeted uncommitted fixes in `C:\Users\yogem\.t3\worktrees\dawsu-rs-main\t3-179ffafd-c8e6cf406ddbe0e8` and re-running the full UI-only post-fix verification gate (`npm run build`, 428/428 UI unit tests, 403/403 frontend integration tests, `cargo build -p dawsu-tauri --locked -j 4`, and `47 of 47` `everyday-check.mjs` steps passing on a `FRESH` binary).

All review fixes are left **uncommitted** in the worktree (22 files changed relative to `0cf1cc5`; zero Rust, `Cargo.*`, `rust-toolchain.toml`, `apps/tauri/capabilities/*`, `apps/tauri/tauri.conf.json`, or `apps/tauri/icons/*` changes; all modified files use LF line endings).

## Verified Requirements Checklist

- **UI-only fast-path invariant:** `git diff --name-only 0cf1cc5 -- '*.rs' 'Cargo.*' 'rust-toolchain.toml' 'apps/tauri/capabilities/*' 'apps/tauri/tauri.conf.json' 'apps/tauri/icons/*'` returned empty.
- **Task 11.1 (`theme.js` / `--editor-warning`):** Verified `applyColorConfig` never sets `--editor-warning` for any of the 6 built-in schemes (`obsidian`, `grey`, `dark`, `blue-grey`, `teal`, `slate`); `tokens.css` preserves `--editor-warning: var(--dark-warning)` (`#ffd60a`); `tl.cycle` tracks `palette.cycle`.
- **Task 11.2 (`inkFor`, `resolvePalette`, `rulerBar`, `playhead`):**
  - Verified WCAG 2 relative luminance formula (`0.03928`, `/ 12.92`, `+ 0.055 / 1.055 ** 2.4`, `0.2126/0.7152/0.0722`).
  - Verified all 6 built-in schemes preserve their original hand-tuned `text`, `secondary`, and `muted` tokens (`inkFor(base.panel)` is `#f5f5f7` and `contrast(base.text, base.panel) >= 4.5` on all 6: `16.75`, `10.24`, `15.64`, `13.98`, `10.05`, `12.76`).
  - Verified `slateTimeline.rulerBar` and `slateTimeline.playhead` are actively consumed by `apps/tauri/ui/src/editor/canvas.js` (bar numbers at lines 109 and 127, `editorBars` lines at line 125, playhead lines on `grid`, `ruler`, `volume`, and `overview` at lines 557–563) and stay `#f5f5f7` on Obsidian.
- **Task 11.3 (`--ink-on-dark`, `--readout-value`, `design-colours.test.mjs`):**
  - Verified `tokens.css` defines `--ink-on-dark: #f5f5f7` and maps `--readout-value: var(--ink-on-dark)`.
  - Verified `#98989f` muted ink achieves `4.87:1`–`7.33:1` across all fixed dark surfaces used (`#2c2c2c` down to `#000000`), and `#c7c7cc` achieves `8.29:1`–`12.47:1`.
  - Verified `design-colours.test.mjs` CSS parser against `@media`/nested blocks, multi-line rules, comments, `background:` shorthands, and `:global(...)` rules. Fixed cascade handling (`propOf` now takes the last `color:` declaration) and added a regression test covering dark-well children and hover transitions.

## Issues Found and Fixed (Uncommitted in Worktree)

1. **Dark-well children using inherited/themed `--editor-text`, `--editor-secondary`, or `--editor-muted` inside fixed-dark parents:**
   - **Root cause:** Commit `a5c2327` fixed outer well containers (`var(--ink-on-dark)`), or allow-listed parent containers (`.insp-pill-bar`, `.ui-well`, `.readout`, `.browser-search`, `.toast-card`), leaving child selectors that explicitly declared themed `--editor-text`, `--editor-secondary`, or `--editor-muted` overriding the parent's `var(--ink-on-dark)`. On bright custom schemes (where `--editor-text` becomes `#141416`, `--editor-secondary` `#3c3c42`, `--editor-muted` `#4a4a50`), text inside those dark wells turned dark-on-black.
   - **Blast radius and fixes:**
     - `apps/tauri/ui/src/parts/pill.css` (`.ui-pill`, `.ui-pill:hover:not(:disabled)`): all toolbar tool pills, Audition/Object lines toggles, and Keysounds view toggles in `.ui-well` (`#000000`) turned dark-on-black at rest. Set `.ui-pill` to `color: var(--ink-on-dark)` and `.ui-pill:hover:not(:disabled)` to `color: var(--editor-text)` (hover background is themed `var(--editor-border)`).
     - `apps/tauri/ui/src/parts/PlayheadGroup.svelte` (`.label`, `.toggle`, `.toggle:hover:not(:disabled)`): Playhead label and inactive Follow/Centre/Return buttons inside `.ui-well` (`#000000`) turned dark-on-black. Set `.label` and `.toggle` to `#c7c7cc` and `.toggle:hover:not(:disabled)` to `var(--editor-text)`.
     - `apps/tauri/ui/src/parts/ToastStack.svelte` (`.toast-body`, `.toast-dismiss`): toast body copy and dismiss `×` button on fixed dark gradient (`#1e1e21`–`#151517`) turned invisible under bright schemes. Set `.toast-body` to `#c7c7cc` and `.toast-dismiss` to `#98989f`.
     - `apps/tauri/ui/src/parts/browser.css` (`.browser-search input`, `::placeholder`): typed search query and placeholder inside `#000000` `.browser-search` turned unreadable. Set input to `var(--ink-on-dark)` and placeholder to `#98989f`.
     - `apps/tauri/ui/src/parts/export/ExportOptionsForm.svelte` (`select.field`): `<select class="field select">` matched `select.field` (specificity `(0,1,1)`), beating `.select` (`(0,1,0)`) and applying `var(--editor-text)` on `#000000`. Set `select.field` to `var(--ink-on-dark)`.
     - `apps/tauri/ui/src/parts/inspector.css` (`.insp-pill-bar`, `.insp-pill`, `.insp-pill-mixed`): allow-listed `.insp-pill-bar` relied on `.insp-pill` setting readable colour, but `.insp-pill` used `--editor-secondary` and `.insp-pill-mixed` used `--editor-text` / `--editor-muted` on `#000000`. Set `color: var(--ink-on-dark)` on `.insp-pill-bar` (and removed it from `DARK_SURFACE_ALLOW`), `#c7c7cc` on `.insp-pill`, and `#98989f` border + `var(--ink-on-dark)` on `.insp-pill-mixed`.
     - `apps/tauri/ui/src/parts/SnapSlider.svelte` (`.label`, `.mode-pill.objects`): `"Snap"` label used `--editor-secondary` on `#000000`; `.mode-pill.objects` (and hover) used `--editor-text` on `rgba(56, 189, 248, 0.16)` over `#000000`. Set `.label` to `#c7c7cc` and `.mode-pill.objects, .mode-pill.objects:hover:not(:disabled)` to `color: var(--ink-on-dark)`.
     - `apps/tauri/ui/src/shell.css` (`.map-chip-chevron`): chevron inside `#000000` `.map-chip` used `--editor-secondary`. Set to `#c7c7cc`.
     - `apps/tauri/ui/src/parts/export/OsuDiffDrawer.svelte` (`.osu-diff-more`) and `apps/tauri/ui/src/parts/PreviewWindow.svelte` (`:global(body.preview-page .insp-summary)`): both sit inside fixed `#000000` / `#0b0b0f` containers and used `--editor-muted`. Set both to `#98989f`.
2. **Mismatched hover state transitions between themed and fixed-dark colours:**
   - **Root cause:** Several interactive elements switched only `background` (or only `color`) on `:hover`, pairing fixed light text with bright themed hover backgrounds or bright themed text with fixed dark backgrounds.
   - **Fixes:**
     - `apps/tauri/ui/src/parts/TransportBar.svelte`: `.selection:hover:not(:disabled)` changed `background` to themed `var(--editor-panel)` while keeping light `#f5f5f7`/`#98989f` children; switched hover background to fixed `var(--dark-panel)` with `color: var(--ink-on-dark)`. `.tab:hover:not(:disabled)` inherited `background: var(--editor-border)` from `.seg:hover:not(:disabled)` while keeping `#98989f`; added `color: var(--editor-text)` on `.tab:hover:not(:disabled)`.
     - `apps/tauri/ui/src/shell.css`: `#editor-header .map-chip:hover` switched background to themed `var(--editor-panel)` while keeping `#f5f5f7` / `#c7c7cc` text. Switched hover background to `var(--dark-panel)` with `color: var(--ink-on-dark)`.
     - `apps/tauri/ui/src/parts/StartScreen.svelte`: `legacy-chrome.css` `#home .home-recent-map:hover:not(:disabled)` set `color: var(--ink-on-dark)` for its `#2c2c2c` hover background, leaking onto StartScreen's themed `var(--editor-chrome)` hover background (`:global(#home .home-recent-row .home-recent-map:hover:not(:disabled))` overrode `background` only). Added `color: var(--editor-text)` to both rest and hover rules in `StartScreen.svelte`.
3. **Unthemed `--editor-tealtint` Song row in `apps/tauri/ui/src/timeline.css`:**
   - **Root cause:** `.ruler-sidebar .song-row` has unthemed `#121718` (`var(--editor-tealtint)`), while `.song-title` (`var(--editor-text)`) and `.ruler-sidebar .song-row button` (`var(--editor-secondary)` / `var(--editor-text)`) turned dark-on-dark under bright schemes.
   - **Fix:** Added `color: var(--ink-on-dark)` to `.ruler-sidebar .song-row`, `.song-title`, and `.ruler-sidebar .song-row button:hover:not(:disabled)`, and `#c7c7cc` to `.ruler-sidebar .song-row button`.
4. **`hexToRgb` malformed and 4-digit hex parsing (`apps/tauri/ui/src/lib/theme.js`) + `theme.test.mjs` EOL:**
   - **Root cause:** `hexToRgb` accepted arbitrary strings with `|| 0` fallback on `parseInt`, mis-parsed 4-digit hex (`#0f0f` sliced to `0f0f` -> blue instead of green), and mis-parsed invalid-suffix hex (`#12345z` parsed `12345`). `apps/tauri/ui/tests/theme.test.mjs` also had mixed CRLF/LF endings (`w/mixed`).
   - **Fix:** Tightened `hexToRgb` with regex validation for 3/4/6/8 hex digits and whitespace trimming, expanded `theme.test.mjs` with edge-case assertions, and normalized `theme.test.mjs` to pure LF.
5. **Cascade bug and missing coverage in `apps/tauri/tests/design-colours.test.mjs`:**
   - Updated `propOf` to match the last `color:` declaration in a CSS rule instead of the first, removed `.insp-pill-bar` from `DARK_SURFACE_ALLOW`, and added `"dark-well children and hovers keep readable inks under bright schemes (slice 11.3)"`.

## Issues Reported but Not Fixed (Out of Scope / Follow-ups)

1. **`--ms-idle` (`rgba(0, 0, 0, .5)`) mute/solo wells (`LaneHeaders.svelte`, `MixerStrip.svelte`) and `.fx-pill` (`MixerStrip.svelte`):** On very bright panels (`#f2f2f2`), blending 50% black yields `#797979`, where `#3c3c42` reads `2.52:1` and `#141416` reads `4.23:1` (while `#f5f5f7` reads `4.00:1`). Requires design choice (opaque dark well vs lighter/themed idle tint).
2. **`--editor-rowfocus` (`#084266`, unthemed dark blue):** Bright-scheme `--editor-text` (`#141416`) reads `1.74:1` on `--editor-rowfocus` in `CommandPalette.svelte` (`.cmdp-row.active:not(:disabled)`) and `inspector.css` (`.insp-mark[aria-current]`, `.insp-step[aria-current]`). (`coverage-review.css` `.cov-chip[aria-pressed="true"]` and `.cov-row[aria-current="true"]` pair `--editor-rowfocus` with `--editor-white` `#ffffff`, which keeps contrast high.)
3. **`--editor-white` (`#ffffff`, unthemed white) on themed hover/panel backgrounds:** `inspector.css` (`.insp-head:hover`, `.insp-audition-btn:hover`, `.insp-dock-btn:hover`), `node-graph.css` (`.ng-seg-btn[aria-pressed="true"]`), and `preferences.css` hover/active rules use `var(--editor-white)` over themed `var(--editor-panel)`/`var(--editor-hover)`/`var(--editor-selected)`. On bright custom schemes, white text loses contrast.
4. **Other unthemed tint surfaces:** `DrumDetectWindow.svelte` `.strip` (`var(--editor-tealtint)`) renders no inherited text directly (only `.label.snare` and `.label.kick` with `--editor-clap`/`--editor-kick`); `node-graph.css` `.ng-btn-*`/`.ng-stage-*`/`.ng-banner-*` pair unthemed tint backgrounds with bright accent foreground tokens.
5. **Pre-existing Canvas/theme edge cases (no regression from Slice 11):**
   - `canvas.js` line 102 still draws standard ruler beat/bar ticks in `snapColours[1]` (`#ffffff`), while `slateTimeline.rulerBar` controls bar numbers (lines 109, 127) and `editorBars` lines (line 125). Setting `rulerBg` very bright makes regular white ruler ticks low-contrast even though bar numbers switch to `#141416`.
   - When `rulerBg` is bright while `canvas` stays dark, the playhead line drawn across all 4 canvases (`canvas.js` lines 557–563) uses `inkFor(base.canvas)` (`#f5f5f7`) on the bright ruler too.
   - `canvas.js` `overviewBaseCache` key (line 977) omits `slateTimeline.overview`, so changing schemes mid-playback can show stale overview background until playback pauses or `paint()` runs.
   - Saturated mid-brightness HSB schemes can dip slightly below `4.5:1` (`~4.11:1` worst case across full HSB sweep) because binary light/dark ink (`#f5f5f7` vs `#141416`) intersects around `4.1:1` against mid-luminance backgrounds.

## Untested Behaviour & Remaining Risks

- Live WebView2 rendering under a custom bright scheme (Manual Check 11.4) is not automated by `everyday-check.mjs`, which runs with the default Obsidian scheme.
- Hovering interactive controls in Preferences / Inspector under bright schemes using `--editor-white` remains untested and will show low-contrast white-on-light text until a follow-up slice switches those to `--editor-text` or themes `--editor-white`.

## Verification Results (After Final Edits)

- `npm --prefix apps/tauri/ui run build` -> exit `0` (`dist/ui/ui.css` 200.84 kB, `dist/ui/ui.js` 780.70 kB).
- `npm --prefix apps/tauri/ui test` -> `tests 428`, `pass 428`, `fail 0`, exit `0` (includes `theme.test.mjs` with new `inkFor` edge cases).
- `$tests = @(Get-ChildItem apps/tauri/tests/*.test.mjs | Sort-Object Name | ForEach-Object { $_.FullName }); node --test @tests` -> `tests 403`, `pass 403`, `fail 0`, exit `0` (includes `design-colours.test.mjs` and `ui-bundle.test.mjs`).
- `cargo clean -p dawsu-tauri && cargo build -p dawsu-tauri --locked -j 4` (with isolated `CARGO_TARGET_DIR`, `TEMP`, `TMP`, `LIBCLANG_PATH`, `DAWSU_PLAYWRIGHT_CORE`) -> exit `0` in `1m 46s`.
- `node tools/everyday-check.mjs --exe target/debug/dawsu-tauri.exe` -> `provenance freshness: FRESH`, `everyday check: 47 of 47 steps passed`, exit `0`.
- Cleanup and working tree verification: removed `target/everyday-check` and `E:\dawsu-build\t3-p0-slice11\tmp`; `git status --short --untracked-files=all` lists only the 16 uncommitted review-fix files; `git ls-files --eol` reports `i/lf w/lf` across all 22 changed files vs `0cf1cc5`.

## Manual Test Scenarios (Yoge — Check 11.4 + Review Verification)

1. **Bright scheme chrome, TransportBar, and toolbar pills:** Open **Preferences > Colours**, enable **User Color Scheme**, and drag Brightness to ~90%. Verify all labels stay readable, including toolbar tool pills (`Select`/`Draw`/`Erase`), `Playhead` label and buttons, `Snap` label, `TransportBar` `TIME`/`BPM`/`SELECTION`, and hovered `SELECTION` / top-bar map chip (which stay light text on a dark `#151517` hover surface).
2. **Solo, warning marks, and Song row:** Verify **Solo** and warning indicators remain yellow (`#ffd60a`), and the **Song · objects** sidebar row (`M`, `S`, waveform toggle, and title) remains crisp light ink on its dark teal tint (`#121718`).
3. **Toasts, Start Screen recent maps, and Export form:** Trigger a toast with body text (stays light `#f5f5f7`/`#c7c7cc` on dark card), check Start Screen recent map cards on hover (stay dark text on bright `--editor-chrome`), and open **Export…** to verify `Sample format`, `Write to`, and `Fallback sound` `<select>` controls remain light ink on black.
