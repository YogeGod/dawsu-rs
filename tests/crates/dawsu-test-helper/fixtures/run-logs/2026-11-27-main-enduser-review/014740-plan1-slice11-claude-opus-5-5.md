---
worker: plan1-slice11
model: claude-opus-5-5
date: 2026-11-28
branch: t3/p0-slice11-colour-theme
commit: a5c2327e988840280de4cc9fd81f9548977407b3
base: 0cf1cc5 (origin/main)
---

# Plan 1 Slice 11: colour theme contrast (tasks 11.1-11.3)

LOADED: tdd, caveman | RULES: ff5a3479 | LOG-SEEN: 012139-plan1-slice8-pr-gemini-pro-orchestrator-neon.md

## Setup

- Worktree started on 5fad64d (not origin/main). Ran `git reset --keep origin/main`, so HEAD is now 0cf1cc5. Branch already named `t3/p0-slice11-colour-theme`.
- `setup-worktree.ps1` ran, then `target` was re-junctioned to `E:\dawsu-build\t3-p0-slice11\target`. CARGO_TARGET_DIR, TEMP and TMP were set per call.
- Not pushed. No PR. Not merged.

## Skills used

`mattpocock-skills:tdd`, plus caveman (always on). The advisor was consulted once before implementation.

## Commit

`a5c2327 fix(ui): keep colour themes readable on bright and dark surfaces`. One commit on origin/main.

## Files changed (20, UI only, zero Rust, Cargo, capabilities, config or icons)

- `apps/tauri/ui/src/lib/theme.js`: removed the `--editor-warning` set (it was line 250, not 238). Added `inkFor`, internal WCAG `luminance` and `contrast`, the ink-keeping rule in `resolvePalette`, and `rulerBar`/`playhead` on the palette and timeline.
- `apps/tauri/ui/src/tokens.css`: `--ink-on-dark: #f5f5f7` and `--readout-value: var(--ink-on-dark)`.
- `apps/tauri/ui/tests/theme.test.mjs`: 5 new tests. The existing 2 tests are kept.
- `apps/tauri/tests/design-colours.test.mjs`: new dark-surface guard plus allow-list.
- Foreground fixes: `legacy-chrome.css`, `shell.css`, `parts/browser.css`, `parts/inspector.css`, `parts/pill.css`, and these Svelte components: TransportBar, ToastStack, StartScreen, MicroHud, MapsetIntakeCard, PianoKeyboard, PreviewWindow, SnapSlider, KeysoundRollSurface, export/ExportOptionsForm, export/OsuDiffDrawer.

## Red to green

1. 11.1 `applyColorConfig leaves --editor-warning alone ...` was red ("obsidian must not overwrite --editor-warning"). It went green after the delete.
2. 11.2 `inkFor picks ...` was red (SyntaxError: no export `inkFor`). It went green after adding `inkFor`.
3. 11.2 preservation and contrast tests were red ("obsidian timeline rulerBar"; rulerBar and playhead did not exist). They went green after the resolvePalette change. The configs were the 6 SCHEMES plus bright (b .95), mid-bright (b .58, which the old `b > .62` cutoff failed at about 3:1), bright with dark grid, and dark with bright ruler.
4. 11.3 guard was red: first the token regex, then a list of 58 rules. It went green after the fixes plus the allow-list.

## Decisions

- Light ink is `#f5f5f7`, so Obsidian's rulerBar and playhead stay pixel-identical. Dark ink is `#141416`, `#3c3c42` and `#4a4a50`.
- The brief has no rule for the case where inkFor(panel) is light but the scheme text is under 4.5:1. That case falls back to light ink for `text` only, and no test asserts it.
- Guard scope is exactly what the brief names: literal colours darker than `#303030` (luminance), plus `var(--editor-ink)`, `var(--transport-rec-on)` and `var(--dark-*)` when they resolve dark. A colour only counts if alpha is above 0.5; half-transparent tints over a themed surface are not surfaces. Fallbacks in `var(--x, fb)` are stripped. The themed token set comes from running `applyColorConfig` on a fake document. A foreground passes only if it resolves to a fixed (non-themed) colour with contrast of at least 4.5 against the surface. The scan must find TransportBar `.readout` and browser `.browser-search`, and every allow-list entry must still match a rule.
- To keep the default look pixel-identical, muted and secondary text on fixed-dark surfaces uses literals (`#98989f`, `#c7c7cc`). Full text uses `var(--ink-on-dark)`. In the default scheme, inherited editor text is legacy `--text` (`#f5f5f7`, fixed), so adding `--ink-on-dark` is identical there.
- No popup decisions were made (non-interactive worker).

## Audited literal-dark rules (58)

Fixed with a light `color` (25 rules, plus 5 child rules):

| Rule | Colour set |
|---|---|
| legacy `.row[aria-label="Lane view"]`, `.tint-preview`, `.shortcut-row.conflict`, `#editor-ribbon #grid-options`, `#home .home-recent-map:hover` | ink-on-dark |
| browser `.browser-search` | #98989f |
| ExportOptionsForm `.field` | #98989f |
| ExportOptionsForm `.select` and child `.field input` | ink |
| OsuDiffDrawer `.osu-diff-body` and children `.osu-diff-line.added/.removed` | ink |
| inspector `.insp-field` (was themed `--editor-readout`) | ink |
| KeysoundRollSurface `.ks-key.black` | #98989f |
| MapsetIntakeCard `.intake-close` | ink |
| MicroHud `.micro-hud` | ink |
| PianoKeyboard `.pk-key` | #c7c7cc |
| PianoKeyboard `.pk-key.black` | #98989f |
| pill `.ui-well` | ink |
| PreviewWindow `body.preview-page` | ink |
| SnapSlider `.snap` | ink |
| StartScreen `.home-song-diff` and its `:hover` | ink |
| StartScreen child `.home-song-diff small` | #98989f |
| ToastStack `.toast-card` | ink |
| TransportBar `.tab` | #98989f |
| TransportBar `.readout` | ink |
| TransportBar children `small` (BPM/TIME) and `.copy` | #98989f |
| shell `#editor-header .map-chip` | ink |
| shell `#editor-ribbon .lane-mode` and child `button` | ink |

Allow-listed (33 rules, each with a reason in the test):

- 12 modal backdrops: dialog::backdrop, cmdp, dme, export, kb, intake, midi, ng-checklist-overlay, pref, sb, ss, vb.
- Decorative, no text: checkbox knob, Fader `.track` and `.meter`, MapPreview `.preview-frame`, PreviewCanvas `.frame canvas`, `.spectrum-canvas`, `.sb-curve-svg`, `.osz-track`, SnapSlider `.between .thumb`, `.intake-hero-scrim`, `.home-song-scrim`, and the six `.home-art-0..5` (aria-hidden).
- Containers whose children set their own colour: `.insp-pill-bar`, `.ks-keys`, `.pk-col`, TransportBar `.bar`.

## Final gate (on a5c2327, after `cargo clean -p dawsu-tauri`)

- `npm --prefix apps/tauri/ui run build`: exit 0.
- `npm --prefix apps/tauri/ui test`: 428 tests, 428 pass, 0 fail. Exit 0.
- `node --test @tests` (apps/tauri/tests, expanded): 402 tests, 402 pass, 0 fail. Exit 0.
- `cargo build -p dawsu-tauri --locked -j 4`: exit 0.
- `node tools/everyday-check.mjs --exe target/debug/dawsu-tauri.exe`: `provenance freshness: FRESH`, `everyday check: 47 of 47 steps passed`. Exit 0.
- `target/everyday-check` and `E:\dawsu-build\t3-p0-slice11\tmp` were removed. `git status --short` is clean, 1 commit ahead of origin/main.

## Handoff: manual check 11.4 (Yoge)

Open Preferences, then Colours. Set the User Color Scheme row to a bright colour (Brightness about 90%). Expected:

- Every label is readable, including the TransportBar time, BPM and TIME readout, which stays light on its black well.
- Solo and warning marks are yellow.
- Toasts keep light text on their dark card.

Known risks for this check, not covered by the guard because they are out of the brief's scope:

- Rules with a fixed `--editor-*tint` background: `.ruler-sidebar .song-row`, DrumDetectWindow `.strip`, node-graph tint buttons. The node-graph buttons use fixed bright inks and should be fine.
- `--ms-idle` mute/solo wells (alpha exactly .5).
- Themed children inside allow-listed containers: `.insp-pill` (themed secondary on the black pill bar) and TransportBar `.seg` (themed text on themed `--transport-seg`; probably fine).
- Hovers that switch to a themed background while keeping the light ink: `.map-chip:hover`, TransportBar `.selection:hover`.

If any of these is unreadable, it is a follow-up. Widen the guard to all fixed tokens that resolve dark, or rebind themed tokens inside the wells.

Next: `/ready-review` on branch `t3/p0-slice11-colour-theme` @ a5c2327 (orchestrator).
