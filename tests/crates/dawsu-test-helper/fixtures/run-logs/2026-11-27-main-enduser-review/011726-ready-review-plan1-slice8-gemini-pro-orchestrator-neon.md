# Ready Review: Plan 1 Slice 8 — Stem Separation (2026-11-28 01:17:26 +01:00)

- **Reviewer:** `gemini-pro-orchestrator-neon` (Orchestrator (Neon))
- **Audited commit:** `488174cf49cd2e01b70bf7d50fa7a6cd33b7bd82` (`488174c`)
- **Base commit:** `0cf1cc5`
- **Branch / Worktree:** `t3/p0-slice8-stem-separation` at `C:\Users\yogem\.t3\worktrees\dawsu-rs-main\t3-c8f99f1a-c89da97430f2dd5f`
- **Verdict:** **READY WITH UNCOMMITTED FIXES** — three UI/test issues were confirmed and fixed directly in the worktree (left uncommitted for orchestrator review and amend/commit before opening the PR), and the full workspace + everyday verification gate passed on the final working tree.

## High-risk Slice 8 checklist audit

1. **Scope, clean tree, LF index EOL, feature-off build:**
   - Audited `git diff 0cf1cc5...HEAD` (14 tracked files, +673/-105 lines, all `i/lf w/lf`).
   - Verified `cargo check -p dawsu-application --locked --no-default-features --all-targets -j 4`: `StemSeparationManager::is_running()` returning `false`, empty `Application::poll_stem_separation()`, and `active_stem_loaded: self.has_drum_stem() || self.drum_stem_loading` compile cleanly when `stem-separation` is disabled.

2. **Task 8.1 (`poll_stem_separation`, `take_unapplied_done`, `active_stem_loaded`, `apply_drum_stem_job_result`):**
   - `poll_stem_separation()` checks `self.stem_separation.has_unapplied_done()` first, avoiding any `open_song_path()` (`canonicalize`) disk I/O on idle ticks or once a `Done` job is settled.
   - `take_unapplied_done` sets `self.applied_generation = job.generation` on any `Done` job and returns `Some(stem_path)` only when `job.song_path.is_some() && job.song_path.as_deref() == current_song`, preventing both cross-song auto-loading and no-song auto-loading.
   - `active_stem_loaded` equals `self.has_drum_stem() || self.drum_stem_loading` in both enabled and disabled modules, and `load_drum_stem` bumps `view_revision` with status `"Loading drum stem…"`.
   - `apply_drum_stem_job_result` sets `"Drum stem ready. Press T to flip between Song and Drums."` once WAV decoding completes (`auto_monitor` branch). Manual `"Attach drum stem…"` shares that branch and no callers or tests break on the updated status copy.

3. **Task 8.2 (`DownloadingRuntime`, `ensure_onnxruntime_library` progress callback):**
   - `DownloadingRuntime { downloaded_bytes, total_bytes }` serializes as `{ "state": "downloadingRuntime", "downloadedBytes": ..., "totalBytes": ... }`, matching `stemSeparation.js`.
   - Initial `SharedJob` state starts with `{ downloaded_bytes: 0, total_bytes: None }` so the UI shows an indeterminate bar rather than flashing `0%`; `ensure_onnxruntime_library` emits `on_progress(0, Some(ORT_PACKAGE_SIZE))` strictly after `find_onnxruntime_library(data_root, true)` returns `None`.
   - Cancellation checks before download, per read chunk, and post-extract remove temp files and report `Cancelled` cleanly.

4. **Task 8.3 (`download_bytes_needed`, `job_matches_open_song`):**
   - Pinned constants sum to `287_015_333` with nothing on disk, `165_612_636` with runtime only, `121_402_697` with model only, and `0` with both.
   - `open_song_path()` uses `crate::safe_child(folder, &name)` (canonicalizing both `folder` and `child`), so `job.song_path` and `open_song_path()` compare canonicalized `PathBuf`s consistently on Windows.

5. **Tasks 8.4–8.7 (`stemSeparation.js`, `StemSeparationModal.svelte`, docs):**
   - `formatBytes` uses decimal (`/ 1000`) units (`287015333` -> `"287 MB"`, `165612636` -> `"166 MB"`); `firstUseCopy` produces `"Downloads about 287 MB once"` on first use; `dialogButtons` handles all three button states; `removeDownloadedModel` asks via `confirm` with `danger: true` before invoking `delete_cache`; Escape obeys `bridge.onlyModalOpen("stem-separation")`; `docs/FAQ.md`, `docs/wiki/FAQ.md`, and `docs/wiki/Drums-Stems-and-Keysounds.md` reflect `about 287 MB (166 MB model, 121 MB runtime package)`.
   - Three UI edge-case bugs were discovered and fixed (see below).

6. **Task 8.8 (`+ Stem` menu & `#song-stem`):**
   - `commands.js` adds `menus.stem = ["separateDrumsAi", "attachDrumStem"]`, excluded from `menuBar`, with real Unicode ellipses (`…`).
   - `boot.js` opens the `stem` menu on `#song-stem` click only while `!state.view.stemLoaded && !state.view.stemLoading`, ignores clicks while loading, and dispatches `toggle_stem_monitor` once loaded.
   - `apps/tauri/dist/index.html` adds `aria-haspopup="menu"` and the updated tooltip `"Add a drum stem: separate with AI or attach a file"`.
   - Found and fixed `ipc.js` using `stemButton.ariaHasPopup = ... ? "menu" : null` instead of `setAttribute`/`removeAttribute`.

## Issues found and fixed (left uncommitted in worktree)

1. **`#song-stem` `aria-haspopup` IDL reflection and stale `aria-expanded` (`apps/tauri/ui/src/editor/ipc.js`, `apps/tauri/tests/menus.test.mjs`)**
   - **Root cause:** `ipc.js` toggled the attribute via `stemButton.ariaHasPopup = !stemLoaded && !stemLoading ? "menu" : null;`. Early WebKit / Safari 15 builds have conformance gaps where setting `ARIAMixin` properties to `null` does not reliably remove the DOM content attribute (compared with explicit `removeAttribute`), and transitioning `#song-stem` into loading/loaded left any prior `aria-expanded` attribute in place after menu close.
   - **Blast radius:** Assistive technology on Safari 15 / WebKitGTK (an explicit compatibility target in `AGENTS.md` and `ui-bundle.test.mjs`) could still announce `#song-stem` as a menu trigger after a stem was loaded.
   - **Fix:** Switched to `stemButton.setAttribute("aria-haspopup", "menu")` when `!stemLoaded && !stemLoading` and `stemButton.removeAttribute?.("aria-haspopup"); stemButton.removeAttribute?.("aria-expanded");` otherwise. Updated `apps/tauri/tests/menus.test.mjs` element stub with `attributes`, `setAttribute`, and `removeAttribute` and verified both attributes clear on loading and loaded transitions.

2. **`progressPercent` rounding to 100% mid-separation and wrong-song `done` status copy (`apps/tauri/ui/src/lib/stemSeparation.js`, `apps/tauri/ui/tests/stem-separation.test.mjs`)**
   - **Root cause:** `Math.min(100, Math.round(((chunk - 1) / total) * 100))` rounds to `100` whenever `total >= 201` and `chunk == total` (e.g., `204 / 205 = 0.9951...`), violating the requirement that `100%` appears only for `done`. Additionally, `formatJobStatus` returned `"Drums ready — press T to flip between Song and Drums."` for any `done` job without checking `jobMatchesOpenSong`.
   - **Blast radius:** Long songs (>= ~26 minutes at 44.1 kHz / 257,985-sample hop) could hit `100%` on the last chunk while still running inference; switching songs before re-opening the modal could show `"Drums ready — press T..."` when the finished job belonged to the previous song.
   - **Fix:** Clamped separating chunk progress in `progressPercent` to `Math.min(99, ...)`, added `jobMatchesOpenSong = true` to `formatJobStatus(job, jobMatchesOpenSong = true)` returning `"Drum stem cached for another song — open that song's map to use it."` when `false`, and added matching unit tests in `stem-separation.test.mjs`.

3. **Modal close/error/wrong-song polling races (`apps/tauri/ui/src/parts/StemSeparationModal.svelte`, `apps/tauri/ui/tests/stem-separation.test.mjs`)**
   - **Root cause:** (a) Closing the modal while `openStemSeparation()` or `startSeparation()` was awaiting its initial IPC still called `startPolling()` (`400 ms` fast mode) while `open === false` instead of switching to the background toast watch; (b) `pollStatus()` `catch (err)` unconditionally called `stopPolling()`, so an in-flight `statusNow()` failure arriving right after `closeModal()` switched `poller` to `"slow"` would kill the background watch timer without raising a toast; (c) the open-dialog `done` `notice` and `formatJobStatus(status.job)` did not check `jobMatchesOpenSong`.
   - **Blast radius:** Rapidly closing the modal immediately after opening or clicking Start could skip the completion toast and keep a fast timer polling; a transient error overlapping close could kill background toast delivery; re-opening on another song could claim the drum stem loaded on the open map.
   - **Fix:** Added `startBackgroundWatch()` and `syncPollingFor(next)` (used in `openStemSeparation`, `startSeparation`, and `closeModal`), added `if (poller.mode !== "fast") return;` at the top of `pollStatus()`'s `catch`, passed `status.jobMatchesOpenSong` into `formatJobStatus`, and branched `notice` on `next.jobMatchesOpenSong`. Added source-contract checks in `stem-separation.test.mjs`.

## Issues reported but not fixed

- **Re-clicking `#song-stem` while its menu is open (`apps/tauri/ui/src/editor/menus.js`, `apps/tauri/ui/src/editor/boot.js`):** Clicking `#song-stem` while `stem` is open closes the popup on `pointerdown` (`menus.js:854`) and immediately re-opens it on `click` because `boot.js` attaches only a `click` listener (matching existing `ToolPills.svelte` `data-more-tools` behavior). Left unchanged as a pre-existing menu trigger pattern.
- **FAQ wording vs `delete_cache` (`docs/FAQ.md`, `docs/wiki/FAQ.md`):** Line 43 says the model and runtime "can be deleted anytime from the same dialog", while `stem_separation_delete_cache` removes only the 166 MB model file (`DEFAULT_MODEL_FILENAME`) and keeps the extracted ONNX Runtime library (~12 MB on disk, 121 MB NuGet download). Left unchanged as out of Slice 8 scope.
- **`cancel()` transient state overwrite (`crates/dawsu-application/src/stem_separation.rs`):** Calling `cancel()` while the worker thread is blocked inside `download_file_atomic`'s `response.read()` sets `Cancelled`, and the next read chunk can briefly invoke `on_progress` before the loop checks `cancel.load(Ordering::SeqCst)` and finishes with `Cancelled`. Pre-existing behavior in `download_file_atomic`, left unchanged.

## Verification commands and results (all run after final edit)

Working directory: `C:\Users\yogem\.t3\worktrees\dawsu-rs-main\t3-c8f99f1a-c89da97430f2dd5f` with isolated `CARGO_TARGET_DIR=E:\dawsu-build\t3-p0-slice8\target`, `TEMP`/`TMP=E:\dawsu-build\t3-p0-slice8\tmp`, `LIBCLANG_PATH=E:/Claude/drum-onnx/venv311/Lib/site-packages/clang/native`, `DAWSU_PLAYWRIGHT_CORE=E:\Codex-tools\npm-cache\_npx\da7caeae9db9c589\node_modules\playwright-core`, `-j 4`.

- `git status --short` & `git ls-files --eol -- @mod`: exit `0`; only the 5 expected tracked files modified (`apps/tauri/tests/menus.test.mjs`, `apps/tauri/ui/src/editor/ipc.js`, `apps/tauri/ui/src/lib/stemSeparation.js`, `apps/tauri/ui/src/parts/StemSeparationModal.svelte`, `apps/tauri/ui/tests/stem-separation.test.mjs`), all `i/lf w/lf`. (`apps/tauri/dist/ui/*` rebuilt and gitignored.)
- `npm --prefix apps/tauri/ui run build`: exit `0`; 355 modules transformed, `../dist/ui/ui.css 200.46 kB`, `../dist/ui/ui.js 782.98 kB` (`4.81s`).
- `npm --prefix apps/tauri/ui test`: exit `0`; `430 passed, 0 failed`.
- `node --test @tests` (`apps/tauri/tests/*.test.mjs`, sorted): exit `0`; `403 passed, 0 failed`.
- `cargo check -p dawsu-application --locked --no-default-features --all-targets -j 4`: exit `0` (`5.22s`).
- `cargo clippy --workspace --all-targets --locked -j 4 -- -D warnings`: exit `0` (`21.32s`).
- `cargo test --workspace --locked -j 4 -- --test-threads=4`: exit `0`; `1325 passed, 0 failed, 7 ignored` across `82` test result summaries.
- `cargo build -p dawsu-tauri --locked -j 4`: exit `0` (`22.34s`).
- `node tools/everyday-check.mjs --exe target/debug/dawsu-tauri.exe`: exit `0` (`34s`); `provenance freshness: FRESH (newer than HEAD 488174c [2026-11-27T23:43:44.000Z] and build-stamp.json [2026-11-28T00:11:00.500Z])`; final line: `everyday check: 47 of 47 steps passed`.
- Cleanup verified: removed `target/everyday-check` and `E:\dawsu-build\t3-p0-slice8\tmp`; final `git status --short` shows only the 5 uncommitted tracked files above.

## Untested behavior and remaining risks

- **Real network download & runtime progress callback:** `DownloadingRuntime` and `DownloadingModel` network streaming (`download_file_atomic` against `api.nuget.org` and `huggingface.co`) and multi-step `on_progress` updates were verified by code inspection and pre-cancelled cache-miss test, not against live network endpoints.
- **Cached runtime no-`0%` early-return path:** Tested by inspection (`ensure_onnxruntime_library` returns before emitting `on_progress(0, Some(ORT_PACKAGE_SIZE))`), not executed with a real SHA-256-matched `onnxruntime.dll` on disk.
- **End-to-end AI inference & real `StemSeparationModal` WebView interaction:** `everyday-check.mjs` verifies editor boot, menus, and 47 core workflows, and does not open the Separate drums dialog or run HT-Demucs ONNX inference.
- **Safari 15 / WebKitGTK runtime:** Attribute behavior (`setAttribute`/`removeAttribute("aria-haspopup")`) was verified against Node `menus.test.mjs` stubs and `ui-bundle.test.mjs` bundle CSP/compat rules, not inside a live macOS/Linux WebKit view.

## Manual test scenarios for the user

1. **Unloaded `+ Stem` menu and disabled/enabled states:** Open a map without a stem (`tests/fixtures/save-pack/` or a copied map). Hover `#song-stem` (`+ Stem`): verify tooltip `"Add a drum stem: separate with AI or attach a file"`. Click `+ Stem`: verify a 2-row menu opens with `"Separate drums (AI)…"` and `"Attach drum stem…"`, and pressing Escape closes it.
2. **First-use copy & 3 dialog button states:** Open `Playback › Separate drums (AI)…` with no cached runtime/model: verify copy mentions `"Downloads about 287 MB once"` and the primary button is `"Separate drums"`. After separating once and clearing the stem (`right-click` the `Song`/`Stem` pill or `Playback › Clear drum stem`), re-open `Separate drums (AI)…`: verify primary `"Load cached drums"` + secondary `"Separate again"`. Click `"Load cached drums"`, confirm the button changes to `"Separating…"` -> `"Separate again"`, status reports `"Drum stem ready. Press T to flip between Song and Drums."`, and `#song-stem` reads `"Stem"` (toggling between `"Song"` and `"Stem"` on click or `T`).
3. **Background watch toast & single timer on close/reopen:** Start a separation (or `"Separate again"`) and click `Close` while progress is running. Verify one toast (`"Drum stem ready"` or error) appears when it completes. Start another separation, close, re-open mid-job, and confirm progress continues smoothly without duplicate notifications. Switch to another song while a job finishes and verify an info toast `"Drum stem cached for another song"` appears without attaching the wrong song's stem to the newly open map.
4. **Model deletion confirmation:** With the model downloaded, click `"Remove downloaded model"`: confirm Cancel leaves the model (`Ready on this computer (166 MB)`), and confirming Remove deletes the model file and updates copy back to `"Downloads about 166 MB once"` (or `287 MB` if runtime was also absent).
