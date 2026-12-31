# Run Log: /ready-review Audit of Plan 1 Slice 7 (Audio tab, Speed menu, Record, ASIO & Tap-record guards)

- **Reviewer:** Orchestrator (Neon) (`gemini-pro-orchestrator-neon`)
- **Rules hash:** `ff5a3479`
- **Previous entry seen:** `003650-plan1-slice7-claude-opus-5-5.md`
- **Skills loaded:** `ready-review`, `caveman`
- **Worktree / branch:** `C:\Users\yogem\.t3\worktrees\dawsu-rs-main\t3-1a9f1439-67000a45f25da1d5` on `t3/p0-slice7-audio-speed-record`
- **Base:** `0cf1cc5` (`origin/main`)
- **Audited commit:** `0c87e68247cf0cacb61b1393024ae9e1adfb1ea4`
- **Uncommitted review fixes in worktree:** `apps/tauri/ui/src/parts/PreferencesModal.svelte`, `apps/tauri/ui/src/parts/preferences/AudioTab.svelte`, `apps/tauri/ui/tests/audio-prefs.test.mjs` (plus freshly rebuilt ignored bundle artifacts in `apps/tauri/dist/ui/`)
- **Verdict:** **READY** (with two small uncommitted UI fixes applied and verified through the full Slice 7 verification gate; pre-existing out-of-scope issues documented below)

## Slice 7 Checklist Audit Findings

1. **Scope, clean working tree, LF index EOL, and `ui-bundle.test.mjs` `playback-speed` guard:**
   - Commit `0c87e68` changes 18 files (`225 insertions(+), 45 deletions(-)`), cleanly scoped to Tasks 7.1 through 7.5 with no stray or untracked files.
   - `git ls-files --eol` confirms all 18 files changed in `0c87e68` and all 3 files modified during this review have `i/lf` in the index, and all `.svelte`/`.js` files under `apps/tauri/ui/src/` have `text eol=lf` (`i/lf`, `w/lf`). `apps/tauri/ui/tests/audio-prefs.test.mjs` also has `i/lf` and `w/lf`.
   - Checked `apps/tauri/tests/ui-bundle.test.mjs:24`, which removed `playback-speed` from `shared = /data-(?:action|command|volume|locator|map|doc)\b|editor-tool-button/`. Verified via `git grep` across `apps/`, `crates/`, `tools/`, and `apps/tauri/dist/` (excluding `apps/tauri/dist/ui/`) that zero consumers or `boot.js` event listeners read `[data-playback-speed]`. Removing `playback-speed` from the guard matches the deletion of `speedButtons` in `boot.js` while keeping all remaining runtime-wired selector guards (`data-action`, `data-command`, `data-volume`, `data-locator`, `data-map`, `data-doc`, `editor-tool-button`) and CSP/static-style checks intact.

2. **Task 7.1 (`audioPrefs.js`, `PreferencesModal.svelte`, `AudioTab.svelte`):**
   - `loadError` (from `audio_outputs`), `bufferProblem` (derived on every keystroke via `bufferError(selectedBackend, bufferMs)`), and `applyError` (from Apply failures) are tracked separately.
   - `loadError` disables only the Device `<select>` (`AudioTab.svelte:47`) and gates Apply via `canApply`.
   - `applyError` never disables Apply (`canApply` omits it) and clears on any backend, device, or buffer edit (`onaudioedit`) as well as on Apply retry (`applyError = ""` in `applyAudioOutput`) and now on `loadAudio` (see Fix 1 below).
   - `bufferError` enforces integer values within `10..=500` ms for `mme`/`direct_sound` and `2..=500` ms for `system`/`asio`, treating `""`, `null`, and `undefined` as valid (device default) while rejecting `"   "`, `0`, `-1`, decimals, `NaN`, and `Infinity`.

3. **Task 7.2 (ASIO guard in UI and Rust `app_playback.rs`):**
   - `crates/dawsu-application/src/app_playback.rs:148-156` places the guard `preferences.audio_backend == OutputBackend::Asio && preferences.audio_device_id.as_deref().map(str::trim).is_none_or(str::is_empty)` immediately after `if self.busy || self.is_playing()` and before both the active-ASIO branch (`:157-166`) and `open_preferred_audio` (`:168`), returning `Err("Choose an ASIO driver first.".into())` without touching `self.audio` or `self.preferences`.
   - UI (`audioPrefs.js` + `AudioTab.svelte`) disables Apply when `asioDriverMissing(selectedBackend, selectedDevice)` is true and shows `"Choose an ASIO driver first."` when Device selection is available (`&& !loadError`, per Fix 2 below).

4. **Task 7.3 (Speed submenu and `data-playback-speed`):**
   - `apps/tauri/ui/src/editor/menus.js:2,143-147` sources Speed submenu choices directly from `PLAYBACK_SPEEDS` (`[0.25, 0.5, 0.75, 1, 1.25, 1.5]`) and matches `current: () => getView().speed`.
   - `boot.js` (`elements.speedButtons` and global property descriptor) and `menus.js` (`getSpeedButtons`) removed the boot-time DOM snapshot plumbing cleanly.
   - `StatusBar.svelte:32-36` renders `data-playback-speed={speed}` and `aria-pressed={view?.speed === speed}` on all six buttons.
   - `apps/tauri/tests/menus.test.mjs` and `apps/tauri/ui/tests/status-bar.test.mjs` verify all six options, active `aria-checked`, and pressed `data-playback-speed` state.

5. **Task 7.4 (Record & Tap-record symmetry and Plan 3 additive compatibility):**
   - `crates/dawsu-application/src/app_save_io.rs:721-757` updates `toggle_midi_recording` to check `if self.tap_recording_armed()`, disarm `self.midi_recorder` only when `self.midi_recorder.armed` is true, clear `self.tap_recording_armed = false`, drain `self.tap_recorded_hits`, commit via `commit_captured_midi_and_taps`, and bump `view_revision`.
   - `crates/dawsu-application/src/lib.rs:916` aligns `ViewStateToken.tap_recording_armed` to `self.tap_recording_armed()`.
   - `apps/tauri/ui/src/parts/TransportBar.svelte` deletes the local `armed` state, derives `recordArmed = $derived(!!view?.tapRecordingArmed)`, and calls `await act(null, !status?.armed && !!status?.committedNotes)`.
   - Plan 3 coordination: `toggle_midi_recording` keeps its `(port_index, drum_map, snap_divisor)` signature and `TransportBar.svelte` keeps `recordArgs(...)`, so Plan 3's `target`/`target_track` and `portIndex: null` additions compose additively.

6. **Task 7.5 (`tools/everyday-check.mjs`) and PR #136 (`fix/draw-note-flicker`) overlap:**
   - `tools/everyday-check.mjs:570-585` adds step 11 `"Playback › Speed lists six speeds and 75% sticks"` (matching menu chevron style), checks all six rows in the Playback menu, selects `75`, verifies `window.view.speed === 0.75` and pressed `data-playback-speed="0.75"` on `#playback-rates`, and restores `100%` (`data-playback-speed="1"`).
   - Inspected PR #136 (`https://github.com/yogegod/dawsu-rs/pull/136`, head `6d061e6cbebb51f61ac9d0332bfa855c034cf2ed`). It modifies `apps/tauri/tests/draw-paint-stroke.test.mjs`, `apps/tauri/tests/marquee-and-draw-perf.test.mjs`, `apps/tauri/ui/src/editor/boot.js`, `apps/tauri/ui/src/editor/canvas.js`, `apps/tauri/ui/src/editor/ipc.js`, `apps/tauri/ui/src/editor/state.js`, and `apps/tauri/ui/src/editor/timeline.js`. It does not touch `TransportBar.svelte`; only `boot.js` overlaps by file, and the hunks are disjoint (PR #136 updates Escape drag cancellation around lines 526–545, whereas Slice 7 removes `speedButtons` at lines 105 and 721).

## Issues Found and Fixed (Left Uncommitted)

1. **Stale `applyError` persisted across Preferences close/reopen (`apps/tauri/ui/src/parts/PreferencesModal.svelte`):**
   - **Root cause:** Splitting `audioError` into `loadError` and `applyError` cleared `applyError` on edits (`onaudioedit`) and retry (`applyAudioOutput`), but `loadAudio()` did not reset `applyError = ""`. Closing Preferences after a failed Apply and reopening it calls `openModal()` -> `loadAudio(null)`, leaving the old red error message visible on a freshly loaded Audio tab.
   - **Blast radius:** Preferences › Audio output UI whenever a previous Apply failed and Preferences was reopened (or backend reloaded programmatically).
   - **Fix:** Added `applyError = "";` at the start of `loadAudio` in `apps/tauri/ui/src/parts/PreferencesModal.svelte:136`.

2. **Contradictory ASIO hint shown while Device `<select>` was disabled by `loadError` (`apps/tauri/ui/src/parts/preferences/AudioTab.svelte`):**
   - **Root cause:** `AudioTab.svelte:65` rendered `{#if needsAsioDriver}` unconditionally. When `selectedBackend === "asio"` failed `audio_outputs` enumeration (`loadError` non-empty, `devices: []`, `selectedDevice: ""`), the Device dropdown was disabled (`Boolean(loadError)`), yet the tab still prompted `"Choose an ASIO driver first."`.
   - **Blast radius:** Audio output tab when switching to or loading ASIO on builds or systems where ASIO enumeration fails.
   - **Fix:** Changed `AudioTab.svelte:65` to `{#if needsAsioDriver && !loadError}`.

3. **Added unit and SSR coverage (`apps/tauri/ui/tests/audio-prefs.test.mjs`):**
   - Added edge-case assertions for `bufferError` (`500`, `0`, `-1`, `"   "`, `NaN`, `Infinity`).
   - Added SSR test case asserting that `AudioTab` with `selectedBackend: "asio"`, `selectedDevice: ""`, and `loadError` disables Device select and Apply while hiding `"Choose an ASIO driver first."`.
   - Added source assertion verifying `PreferencesModal.svelte` clears `applyError = ""` in `loadAudio` and wires `onaudioedit={() => (applyError = "")}`.

## Pre-existing Out-of-Scope Issues Reported (Not Fixed)

1. **`--no-default-features` build failure in `dawsu-application` (pre-existing on base `0cf1cc5`):** `cargo check -p dawsu-application --locked --no-default-features --all-targets -j 4` fails with `error[E0599]: no method named is_running found for struct StemSeparationManager` at `crates/dawsu-application/src/lib.rs:947` because the disabled stub at `crates/dawsu-application/src/stem_separation.rs:1360` lacks `is_running(&self) -> bool`. Tracked by Plan 1 Slice 8 task 8.1.
2. **Document close does not reset `midi_recorder.armed`:** `close_document` and `close_document_nonblocking` (`crates/dawsu-application/src/app_save_io.rs:251,302`) reset `self.tap_recording_armed = false` without disarming `self.midi_recorder.armed`, so `self.tap_recording_armed()` would stay true if a difficulty closed while hardware MIDI recording was armed.
3. **`loadAudio` in `PreferencesModal.svelte` lacks an in-flight sequence guard:** Rapidly changing audio backends while `audio_outputs` resolves slowly could let an earlier response overwrite a newer selection.
4. **`bridge.svelte.js:358` `act` helper drops its second (`full`) argument:** `export const act = action => bridge.callAction("act", action)` ignores extra parameters, so `TransportBar.svelte:65` (`await act(null, !status?.armed && !!status?.committedNotes)`) always performs a full refresh on toggle (benign).

## Verification Commands and Exact Observed Results

### Pre-edit checks on `0c87e68`

- `cargo test -p dawsu-application --locked -j 4 --lib -- audio_output tap_record`: exit `0` — `4 passed; 0 failed; 0 ignored; 505 filtered out`.
- `cargo check -p dawsu-application --locked --no-default-features --all-targets -j 4`: exit `101` — pre-existing `E0599` on `StemSeparationManager::is_running` (`lib.rs:947`).
- `npm --prefix apps/tauri/ui test`: exit `0` — `429 passed, 0 failed`.
- `node --test apps/tauri/tests/menus.test.mjs apps/tauri/tests/ui-bundle.test.mjs apps/tauri/tests/audio-output.test.mjs`: exit `0` — `50 passed, 0 failed`.

### Post-edit full verification gate (after the 3 uncommitted review edits)

Run with `CARGO_TARGET_DIR=E:\dawsu-build\t3-p0-slice7\target`, `TEMP`/`TMP=E:\dawsu-build\t3-p0-slice7\tmp` (cleaned afterward), `LIBCLANG_PATH=E:/Claude/drum-onnx/venv311/Lib/site-packages/clang/native`, and `DAWSU_PLAYWRIGHT_CORE=E:\Codex-tools\npm-cache\_npx\da7caeae9db9c589\node_modules\playwright-core`:

1. `npm --prefix apps/tauri/ui run build`: exit `0` (`356 modules transformed`, `../dist/ui/ui.css 200.46 kB`, `../dist/ui/ui.js 780.87 kB`, built in `6.46s`).
2. `npm --prefix apps/tauri/ui test`: exit `0` — `430 passed, 0 failed` (`0 cancelled`, `0 skipped`).
3. `$tests = @(Get-ChildItem apps/tauri/tests/*.test.mjs | Sort-Object Name | ForEach-Object { $_.FullName }); node --test @tests`:
   - Run 1: exit `1` (`400 passed, 1 failed`) — `frame-budget.test.mjs:254` hit a transient CPU spike (`Scrolling full-paint p95 (94.04 ms) exceeded 16 ms CI budget`).
   - Run 2: exit `0` — `401 passed, 0 failed` (`0 cancelled`, `0 skipped`).
4. `cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`: exit `0`.
5. `cargo test --workspace --locked -j 4 -- --test-threads=4`:
   - Run 1: exit `101` — hit pre-existing unrelated `dawsu-audio` test flake `callback_benchmark::send_command_never_drops_critical_stop_or_unload_under_full_ring` at `crates/dawsu-audio/src/lib.rs:2926`.
   - Run 2: exit `0` — `82` test suites, `1320 passed; 0 failed; 7 ignored`.
6. `cargo clean -p dawsu-tauri` then `cargo build -p dawsu-tauri --locked -j 4`: exit `0`.
7. `node tools/everyday-check.mjs --exe target/debug/dawsu-tauri.exe`: exit `0` — `provenance freshness: FRESH (newer than HEAD 0c87e68 [2026-11-27T23:11:16.000Z] and build-stamp.json [2026-11-27T23:55:35.562Z])`, `PASS 11 Playback › Speed lists six speeds and 75% sticks — 25 | 50 | 75 | 100 | 125 | 150; 75% pressed`, and final line `everyday check: 48 of 48 steps passed` (`run time: 31 s`).
8. Cleaned `target/everyday-check` and `E:\dawsu-build\t3-p0-slice7\tmp` (`TMP_EXISTS=False`, `EC_WORKTREE_EXISTS=False`, `EC_TARGET_EXISTS=False`); `git status --short --branch` shows only the 3 modified review files.

## Untested Behavior and Remaining Risks

- **ASIO active-session hardware path:** Default test builds exclude the `asio-local` feature, so switching to ASIO with a real driver (`audio.backend() == OutputBackend::Asio`), attempting to change ASIO device/buffer while active, and retaining an active ASIO engine on invalid-driver rejection are verified only by guard placement in `app_playback.rs` rather than hardware runtime tests.
- **Live DOM event clearing of `applyError` and `loadAudio`:** UI tests render `AudioTab.svelte` via SSR (`svelte/server`); live DOM `oninput` / `onchange` event wiring for `onaudioedit` and modal close/reopen `loadAudio` clearing are verified by source assertions and bundle compilation rather than an interactive DOM test.
- **Chromium `<input type="number">` `badInput` quirk:** On non-numeric typing (for example, `"abc"` or `"1e"`), HTML `<input type="number">` with `bind:value` may report `""` in DOM bindings, which `bufferError` treats as device default (`""`); standard numeric bounds (`1`, `2`, `500`, `501`, `2.5`, negative/zero) behave as tested.

## Manual Test Scenarios

1. **Preferences › Audio output error isolation and ASIO guard:**
   - Open `Edit › Preferences… › Audio output`.
   - With `WASAPI` selected, type `1` in `Buffer (ms)`. Expected: inline error `Buffer must be between 2 and 500 ms.`, `Apply output` button disables, `Device` dropdown stays enabled. Change buffer to `10`. Expected: error clears immediately on input and `Apply output` re-enables without changing backends.
   - Switch backend to `ASIO` (if available on your machine with no driver picked yet). Expected: if drivers loaded, hint `Choose an ASIO driver first.` appears and `Apply output` stays disabled until a driver is selected; if ASIO enumeration failed with an error, `Device` dropdown disables and the `Choose an ASIO driver first.` hint is hidden.
   - Trigger an apply failure (if reproducible), verify `Apply output` stays enabled for retry, then close and reopen Preferences. Expected: the previous apply error banner is cleared on reopen.
2. **Playback › Speed menu and Status bar sync:**
   - Open any difficulty and click `Playback` in the top menu bar. Expected: `Speed · pitch stays the same` shows six segmented choices (`25`, `50`, `75`, `100`, `125`, `150`) with the active speed checked (`100` initially).
   - Click `75` in the menu, close the menu, and inspect the bottom status bar. Expected: `75%` is pressed (`aria-pressed="true"`). Click `100%` on the status bar, reopen `Playback`, and verify `100` is checked again.
3. **Tap record and Transport Record button symmetry:**
   - Open any difficulty, choose `Playback › Tap record (A–L / Numpad 1–9)` to arm tap recording. Expected: the transport bar `MIDI Record` button shows armed/pressed (`aria-pressed="true"`), and `Playback › Tap record` shows checked.
   - Tap a lane key (`A` or `Numpad 1`), then click the transport bar `MIDI Record` button to stop. Expected: the tapped hit commits to the timeline (`Recorded 1 hits.`), `MIDI Record` returns to unarmed, and no recorded taps are lost.
   - Repeat in reverse: click the transport bar `MIDI Record` button to arm, tap a lane key, then disarm via `Playback › Tap record`. Expected: the tapped hit commits and both controls disarm together.
