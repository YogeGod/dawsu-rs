# Roadmap to v2.0 and an autonomous Opus slice harness

Status: **superseded.** The harness (Phase H) was dropped (plan entry PL-HARNESS, drop); work runs through the Ravenseat queue instead. Phases 0-2 shipped under the `roadmap-tasks.json` ids P0-01 to P2-05, which differ from this plan's P1-xx numbering. Phases 3-5 live in plan entries PL-P3-01 to PL-P5-04. Kept for its acceptance criteria.
Date: 2026-12-03. Baseline: `main` @ `44f9b73`, workspace `1.6.0-alpha.1`.
Supersedes: `C:\Users\yogem\Downloads\dawsu_rs_opus_5_5_autonomous_plan_harness.md` (rejected in review on 2026-12-03: wrong crate names, a gate the agent certifies itself, no acceptance criteria, and CLAUDE.md overwritten).
Product source of truth: the "Master Manifesto & Roadmap (v1.6.0-alpha.2 to v2.0)" pasted on 2026-12-03, with one exception: the user decided to **remove** Drum Detection and Node Graph entirely rather than quarantine them.

## 1. Goal and non-goals

**Goal.** Ship alpha.2, then alpha.3, then beta, then v1.7, then v2.0, in small verified slices. Each slice runs in a fresh `claude -p` (Opus 5.5) session driven by a PowerShell runner. The runner checks every slice itself and does not trust the agent's own "passes" claim. Each phase lands on `main` through one PR, reviewed by Neon and merged by the user.

**Non-goals (deferred until named here or approved):**
- New layout crates (`egui_taffy`, `egui_tiles`, `egui_table`, `egui_flex`). Each would be a new third-party dependency, and DECISIONS.md L69 says to keep custom egui widgets. Each slice uses plain `egui` layout unless the user approves a crate in the decision popup (D4).
- `apps/ui-workbench`, the F12 Dev Drawer, Penpot, subsecond/`dx serve` and `egui_mcp`. These are dev-loop tooling with no shipped user value. Add them when a UI slice fails twice for layout reasons.
- Upgrading to egui 0.38. Stay pinned at `eframe = "0.37.0"` ([apps/native/Cargo.toml:16](../../apps/native/Cargo.toml#L16)).
- Mapset Verifier HTTP bridge (`POST localhost:5005`). This is a new network feature; it is parked.
- Windows ASIO, macOS/Linux builds, osu! Client Link, Starter Packs. Parked post-1.0, as the manifesto also says.
- `.cargo/config.toml` rust-lld and `split-debuginfo`. `~/.cargo/config.toml` already sets rust-lld + sccache (AGENTS.local.md). `unpacked` is not supported on MSVC.

## 2. Current state (verified 2026-12-03)

### Repo facts that the old plan got wrong
- **UI crate.** The UI is `dawsu-native` (`apps/native`). There is no `dawsu-ui`, `dawsu-osu-client` or `dawsu-graph-stems`. Members are listed at [Cargo.toml:3-23](../../Cargo.toml#L3-L23).
- **`CLAUDE.md`.** It is just `@AGENTS.md`. The harness leaves it untouched. Harness instructions are passed per run with `--append-system-prompt-file`.
- **Feature-gate check.** `--no-default-features` on the workspace is a no-op for `bundle-osu-defaults`. `apps/native` pulls `dawsu-application` with default features ([apps/native/Cargo.toml:11](../../apps/native/Cargo.toml#L11)), so Cargo merges them back in. Check this per crate instead: `-p dawsu-application --no-default-features`.
- **FIX-01..11 / FEAT-01..05.** These IDs have no source spec in the repo or the vault; they came from the manifesto. Acceptance criteria below come from the manifesto plus vault `plans/2026-12-03-issue-205-alpha-test.md` (Wave 1 tables).
- **Draft PR #206** (`codex/issue-205-timeline`, review: CHANGES REQUESTED) already implements Follow Off, the drumstick cursor, horizontal pan and diamond sizing. It is not merged.
- **Claude Code 2.1.335.** `--effort`, `--permission-mode` (including `dontAsk`), `--permission-prompts none`, `--settings` and `--setting-sources` all exist. `--max-turns` is not listed in `--help`. Under `--permission-prompts none`, anything that would prompt is denied automatically, so the harness needs an explicit allow list.

### Feature state relevant to this roadmap

| Area | State | Evidence |
|---|---|---|
| Playhead clock | f64 ms accumulated per block, published as f64 bits | `crates/dawsu-audio/src/lib.rs:1304,1497,2580` |
| Output latency on playhead | none | `apps/native/src/main.rs:1175` |
| MP3 delay | symphonia `gapless(true)`; no lazer fixture | `crates/dawsu-audio/src/decode.rs:108` |
| VST3 retrigger | Note Off and Note On at the same sample; CC123+CC120; no CC64 | `crates/dawsu-application/src/drum_vst.rs:17,267-274,407` |
| Keysound VST3 live playback | missing; offline bounce + preview only | `keysound_session.rs:612,1991` |
| Hitsound-mode first draw | no dirty flag, no repaint | `apps/native/src/drums.rs:270-275` |
| Ruler snap / FollowMode | raw seek; Follow is a bool | `timeline.rs:909-911`, `main.rs:1182-1189` |
| Invert scroll / middle-mouse pan | missing | `status.rs:65-66` |
| Double cursor | Crosshair + badge | `timeline.rs:1919-1920` (fixed in #206) |
| Diamond size | `r = 8.0` | `timeline.rs:1645` (fixed in #206) |
| Bookmarks | parse, save, step OK; not drawn | `dawsu-application/src/bookmarks.rs:7`, `commands.rs:536` |
| Transport centering | centred in leftover slot using a 528 px guess | `main.rs:902-915` |
| VST3 editor window | top-level, no owner, no TOPMOST | `native/vst3-host/host.cpp:565-571` |
| Timeline perf | lanes use `partition_point`; song objects linear; one shape per hit; no galley cache | `timeline.rs:1323,1376,1620,1646` |
| `\\?\` display | `prompts::display_path` used only in export/prompts; raw `.display()` elsewhere | `prefs.rs:503,553,596`, `start.rs:534,665` |
| Recent dedupe | exact `PathBuf` only | `app_save_io.rs:1613-1615` |
| Jargon / spelling | "Right Zone" (about 10 places), "colour" (4) | `menus_data.rs:107`, `prefs.rs:766`, `ribbon.rs:232`, `inspector.rs:577`, `lane_menu.rs:31,227` |
| Export contradiction | always shows "0 matched" next to "Read-back passed" | `apps/native/src/export.rs:198-199,1636-1642` |
| Duplicated prefs / toggles | yes | `prefs.rs:551,557,595,600`; `copy_dialog.rs:212,230` vs `export.rs:1197,1241` |
| Copy matcher | one matcher already | `dawsu-hitsounding/src/copy.rs:321,335` |
| Index packer, `.drm` import, Ctrl+K, Shortcut Editor, `.dawsuset`, updater, revert/snapshots, sidecar VST3 host, insert FX + PDC | **done** | see the Phase 2-5 audit in the run log |
| Live RC checks | export-time only; no MP3 / peak-delay / 44-byte checks | `apps/native/src/export.rs:1203`, `bounce.rs:17-59` |
| v128 to v14 cross-version test | missing (same-version round-trips only) | `crates/dawsu-osu-format/tests/format.rs:36-48` |
| Mapset overview, FX sends, named keysound overlap ops | missing | — |

### LOC ratchet pressure
The ratchet is in `crates/dawsu-application/tests/architecture.rs:16-60`. These files are already over the 800-line cap, so any slice touching them **must extract a submodule first**:

| File | Total LOC | Ratchet cap |
|---|---|---|
| `apps/native/src/timeline.rs` | 2397 | 1980 |
| `apps/native/src/main.rs` | 1527 | 1480 |
| `apps/native/src/export.rs` | 2185 | 1927 |
| `apps/native/src/prefs.rs` | 1091 | 1013 |
| `apps/native/src/mixer.rs` | 1003 | 897 |
| `crates/dawsu-audio/src/lib.rs` | 3962 | 2758 |

## 3. Design

Sections 3.1 to 3.6 described the dropped harness. Older text: this file at commit edda3c21.

### 3.7 Decisions to record before running anything
Record these in vault `DECISIONS.md` and in this plan.
- **D1. Remove Drum Detection and Node Graph entirely** (user, 2026-12-03). This supersedes ADR 0009 and ADR 0017, and moves the now.md "Parked M4" item to "Removed".
  - Rationale: osu! RC requires that hit objects, hitsounds and timing come only from direct human input (vault `research/osu-rules/osu-hitsound-rules.md` L283).
  - `+ Stem` stays as a listening aid.
- **D2. Starting point.** Baseline is `main` after PR #206 lands. Phase 1 ships as alpha.2.
- **D3. Delivery.** One PR per phase, Neon `/ready-review`, the user merges. The runner never touches `main`.
- **D4. Layout crates.** Do not add new layout crates by default (see non-goals).
- **D5. Drum bounce filenames.** Changing from `vst-{slug}-v{tier}.wav` (`vst3.rs:295`) to osu! slot names changes output file names. Ask before Phase 2 opens.

## 4. Tasks

Each task is one slice: one fresh session and one commit. Default effort is `medium`; `high` is marked.

An "Accept" bullet without a named test is not done.

Task fields from the dropped harness: `needs_user` waits for the user, `red_on_base` means the named test must first fail on the base, `manual_gui` needs a check by hand, `verify_cmds` and `oracle_cmd` are the commands to run, and `allow_test_removal`, `protected_whitelist` and `extra_allow` are exceptions the user grants.

### Phase 0: preconditions (orchestrator and user)

- **P0-01.** Land PR #206 after fixing its review finding (internal map open/reload sends the explicit-navigation signal), with a READY comment.
  - That covers FIX-06, FIX-07, Follow Off and the pan part of FIX-05.
- **P0-02.** Record D1-D5 and cut `roadmap/phase-R` from `main`.

### Phase R: remove Drum Detection and Node Graph (part of alpha.2)

Old project files keep loading after removal: `SessionSettings` is `#[serde(default)]` (`project.rs:67-68`), and no struct uses `deny_unknown_fields`. Old revert snapshots load the same way. R-03 covers them with the same fixture.

Grep acceptance uses one shared pathspec:
- `$EX = ':!CHANGELOG.md' ':!docs/adr' ':!docs/plans' ':!crates/dawsu-keysounding/src/midi_import.rs'`
- In `midi_import.rs:222`, "drum detection" means MIDI channel 10, so that file stays excluded.

<a id="r-01"></a>**R-01. Relocate shared helpers.**
- Move `node_graph::fixed` (used by `bounce.rs:21,75`, `browser.rs:115`, `start.rs:142,1135`, `stems.rs:25`) and `js_number` (`prefs.rs:8`) into `apps/native/src/format_num.rs`.
- **Also move** their test `the_node_graph_helpers_equal_the_recorded_js` (`node_graph.rs:712`).
- Move `DrumVst3Config` / `read_drum_vst3` / `write_drum_vst3` (`prefs.rs:113-145,911`) into `apps/native/src/drum_vst_prefs.rs`.
- Tests: the moved helper test (renamed `format_num::tests::matches_recorded_js`).
- Accept:
  - no behaviour change;
  - nothing outside `node_graph.rs`/`drum_detect.rs` imports from them.
- Verify: `cargo test -p dawsu-native --locked`.

<a id="r-02"></a>**R-02. Remove the native UI.** `allow_test_removal: true`: drum_detect.rs has 6 tests and graph_window.rs has 1; the PR lists them.
- Delete `apps/native/src/{drum_detect.rs,graph_window.rs,node_graph.rs}` and `cases/{drum-detect,node-graph}.json`.
- Clean up call sites: `main.rs` (graph fields, viewer passed to timeline), `closing.rs:24`, `timeline.rs:1267-1275`, `menus_data.rs:91-92`, `menus.rs:23`.
- Remove the ratchet entries for the deleted files.
- Tests: new smoke test `menus_have_no_detection_or_graph_items`.
- Accept: `git grep -n -e graph_window -e drum_detect -- apps/native $EX` is empty.

<a id="r-03"></a>**R-03. Remove the application layer (high).** `allow_test_removal: true`: drum_detect.rs has 16 tests, node_graph.rs has 1, plus `tests/node_graph_app.rs` and `tests/node_graph_e2e.rs`; the PR lists them.
- Delete those modules and test files.
- Clean up call sites: `lib.rs:34,47,93,146-147,479-480,709,823`; `app_save_io.rs:389,392,1186,1360,1590,2973-2976`; `document.rs`; `async_jobs.rs:1029`.
- Simplify the listen-owner arbitration in `media_preview.rs:18,246-260`.
- Remove `drum_lanes` and `node_graph_bindings` from `project.rs:111-119,188-190`.
- Tests:
  - new `legacy_project_with_node_graph_fields_loads`: a fixture holding both keys loads, and re-saves without them, while keeping `drum_vst` and `drum_map_json`;
  - the adapted listen-owner test at `media_preview.rs:535`.
- Verify: `cargo test -p dawsu-application --locked`.

<a id="r-04"></a>**R-04. Delete the crates.** `allow_test_removal: true`.
- `protected_whitelist`: `tools/verify-handoff.test.mjs`, root `Cargo.toml` (members only).
- Remove `crates/dawsu-graph`, `dawsu-graph-audio` and `dawsu-editor-nodal`, plus their edges in `dawsu-application/Cargo.toml:26-28`.
- In `dawsu-editor-composer/tests/batch.rs`, inline the `grid_shift`/`on_grid` expectations as literal data, or delete the test if it covers only graph code. The PR states which.
- Remove `EditorScope::Nodal` (`dawsu-editor/src/commands.rs:19`) and its tests.
- Clean up the architecture tests (`dawsu-application/tests/architecture.rs:22,24,47,77-81,119-122,136-140,161-163`; `apps/native/tests/architecture.rs:42,45`) and the classic fixture paths in `tools/verify-handoff.test.mjs:56,85`.
- Tests: the existing architecture tests still pass.
- Accept:
  - `cargo metadata --no-deps` lists none of the 3 crates;
  - `Cargo.lock` is updated;
  - `git grep -n -e dawsu_graph -e dawsu-graph -e editor_nodal -- . $EX` is empty.

<a id="r-05"></a>**R-05. Docs and meta.**
- `protected_whitelist`: `**/AGENTS.md`, `.github/ISSUE_TEMPLATE/**`.
- Files:
  - README:26,42; DEVELOPMENT:9; FEATURE-COVERAGE:12,56 (F027 → Removed); PRODUCT:22,28;
  - wiki pages; `docs/screenshots/node-graph.png`; issue templates;
  - crate `AGENTS.md` lines; `.gitattributes:6-7`; `rust/*.md`.
- CHANGELOG entry covering:
  - the RC reason;
  - old project files still open;
  - existing `.dawsugraph` recipe files (`graph_window.rs:221`) are no longer read but are **not deleted** from disk.
- Tests: none (docs only).
- Accept: `git grep -in -e "node graph" -e "detect drum" -- . $EX` is empty.

### Phase 1: alpha.2 trust-killers (branch `roadmap/phase-1`, cut from `main` after the Phase R PR merges)

<a id="p1-01"></a>**P1-01. FIX-09 transport centering.**
- First extract the top bar from `main.rs` into `apps/native/src/top_bar.rs`.
- Centre the transport on the window centre `x`, using its measured width instead of the 528 px constant.
- The left cluster truncates; the right cluster is right-aligned.
- Tests: `transport_centered_at_1280_and_1920` checks `|transport.center.x - window.center.x| <= 1 px`; `long_diff_name_truncates_without_overlap` uses a 60-character name.
- `manual_gui`.

<a id="p1-02"></a>**P1-02. FIX-08 bookmark pins.**
- Draw ruler pins plus faint guide lines behind hits, culled with `partition_point`, in `timeline_ux.rs`.
- Clicking a pin seeks.
- Tests: `bookmark_pin_click_seeks` (playhead equals the bookmark ms); `no_bookmarks_draws_no_pins`.

<a id="p1-03"></a>**P1-03. FIX-03 hitsound-mode first frame.** `red_on_base: true`.
- Test first: `hitsound_mode_draws_hits_on_first_frame`, which must fail on the base ref.
- Then add a dirty flag and `request_repaint` on mode switch and async load, and guard against `rect.width() <= 1`.
- Tests: the named test above plus `mode_switch_before_load_does_not_panic`.

<a id="p1-04"></a>**P1-04. FIX-04 ruler snap + Suspended follow.**
- Ruler click or drag snaps to the active divisor when snap is on and Ctrl/Cmd is not held.
- Add `FollowMode::{Off, Active(PageScroll|StationaryCursor), Suspended}` on top of #206's Follow Off.
- Tests:
  - `dawsu-application` snap-math tests, including a tempo change mid-map;
  - kittest `press_during_playback_suspends_follow_and_stop_resumes`.
- Idle repaint: write a test only if `egui_kittest` 0.37 exposes repaint requests (check first). If it doesn't, this becomes a `manual_gui` check: CPU stays idle in Task Manager with the map paused.

<a id="p1-05"></a>**P1-05. FIX-05 rest.**
- Add an Invert Horizontal Scroll preference, middle-mouse drag panning, and consume the wheel on the timeline before child widgets.
- Tests: `inverted_wheel_pans_opposite`, `middle_drag_pans`, `invert_pref_round_trips` (via `safe_write`).

<a id="p1-06a"></a>**P1-06a. Spike: VST3 editor z-order** (`needs_user: true`; done by the orchestrator, not autonomous).
- Compare two approaches:
  - (a) a cross-process owner HWND (`GWLP_HWNDPARENT`, which attaches input queues);
  - (b) z-order tracking with `SetWindowPos` on activation messages.
- Manual check: kill or suspend the sidecar with the editor open, and the main window must stay responsive.
- Confirm CMake and the VST3 SDK exist on the runner machine.
- Output: a decision recorded in the plan. P1-06b is unblocked only after that.

<a id="p1-06b"></a>**P1-06b. FIX-10 implementation (high).**
- `extra_allow: ["Bash(cmake *)"]`.
- `verify_cmds` adds the sidecar CMake build from `native/vst3-host/CMakeLists.txt`.
- Pass the owner or z-order info from `dawsu-application/src/vst3.rs` with a protocol version bump.
- Add an "Always on top" preference, default off.
- Tests:
  - `vst3_protocol_round_trips_owner`;
  - `old_protocol_sidecar_rejected_with_message`.
- `manual_gui` with a real plugin:
  1. Alt-tab to osu! → the editor goes behind osu!.
  2. Click between the main window and the plugin → neither hides.
  3. Kill the sidecar → the main window stays responsive.

<a id="p1-07"></a>**P1-07. FIX-01a sample-frame clock (high).**
- First extract the clock from `dawsu-audio/src/lib.rs` into `clock.rs`.
- Add an integer `AtomicU64` device frame counter. Song ms is derived from it, never accumulated as f64.
- Visual playhead = clock − output latency, interpolated between callbacks.
- If WASAPI exposes no stream latency getter, use 0 plus a user offset, and record that in the PR.
- Tests:
  - `clock_drift_under_one_sample_5min_44k_48k_mixed_blocks`;
  - `seek_first_frame_exact`;
  - the existing `crates/dawsu-audio/tests/rt_no_alloc.rs` still passes and covers the new clock path.
- No oracle; the oracle has no clock check.

<a id="p1-08"></a>**P1-08. FIX-01b MP3 delay parity (high).** `needs_user: true` until both of these exist:
1. A CC0 or self-generated MP3 fixture.
2. Its committed `--audio` oracle JSON (`tools/lazer-oracle/README.md:19-25`).

Target behaviour:
- lazer decodes with BASS using `BASS_CONFIG_MP3_OLDGAPS=1`, the opposite of symphonia's `gapless(true)` at `decode.rs:108`.
- dawsu! must report the same first-audible frame as lazer.

Ledger fields:
- `oracle_cmd`: `dotnet run -c Release --project tools/lazer-oracle -- --audio target/lazer-oracle-audio <fixture dir>`, plus a compare step.
- Tests: `mp3_first_audible_frame_matches_lazer` (within 1 ms).

<a id="p1-09"></a>**P1-09. FIX-02a retrigger + flush.**
- On the same (channel, pitch), Note Off precedes the next Note On by 1-2 ms. Today they share a sample offset (`drum_vst.rs:267-274`).
- Send CC64=0 alongside CC123 on stop, seek and loop wrap.
- Tests: `same_pitch_gap_44k`, `same_pitch_gap_48k`, `flush_sends_cc123_then_cc64`.

<a id="p1-10"></a>**P1-10. FIX-02b live keysound VST3 source (high).**
- Add a live source modelled on `DrumVstLiveSource` (`drum_vst.rs:278`), summed into the mixer.
- No mock sidecar that produces audio exists today (`async_jobs.rs:1274-1357` uses dummy paths), so **P1-10a** first adds a test-only in-process mock host.
- Tests:
  - `keysound_live_notes_render_at_offsets`;
  - `stop_flushes_keysound_voices`.
- `manual_gui` with a real instrument.

<a id="p1-11"></a>**P1-11. FIX-11 timeline perf.**
- First extract the hit painter from `timeline.rs`.
- Cull song objects with `partition_point`, build one reused `egui::Mesh` for diamonds, and cache `Arc<Galley>` labels keyed on text and `pixels_per_point`.
- Collapse hits that land in the same pixel column.
- Tests:
  - `diamond_mesh_matches_shapes_at_three_zooms`: vertex positions match the old per-hit shapes at zooms where nothing collapses;
  - `same_column_hits_collapse`;
  - `song_objects_culled_to_view`.
- Perf: an `#[ignore]` benchmark `perf_timeline_15_lanes_5min` records the before/after paint time in the PR. It is **not gated**.

<a id="p1-12"></a>**P1-12. Path display and Recent dedupe.**
- **Move** the existing `strip_unc_prefix` (`crates/dawsu-updater/src/install.rs:352`, tests `dawsu-updater/src/tests.rs:636-640`) to `dawsu-foundation`, with the tests moved too.
- Use it from `prompts::display_path` and `folders.rs`; replace the raw `.display()` calls at `prefs.rs:503,553,596` and `start.rs:534,665`.
- Dedupe Recent on the prefix-stripped path, case-folded only under `cfg(windows)`.
- Tests:
  - the moved `strip_unc_prefix` tests plus a `\\?\UNC\srv\share` case;
  - `recent_dedupes_unc_and_plain_forms`.

<a id="p1-13"></a>**P1-13. Wording.**
- Change "Right Zone" to "Side Panel" and "colour" to "color", and rewrite the external `[Hitsounds]` diff error in plain English.
- Tests: `user_facing_strings_have_no_jargon`. It scans menu, label and tooltip string tables for `Right Zone|colour|pill|chip|popover|modal`; internal IDs are allowed.

<a id="p1-14"></a>**P1-14. Mixer master strip clipping.**
- Extract from `mixer.rs` first, because it is over its ratchet.
- Then fix the forced height at `mixer.rs:689-692`.
- Tests: `master_strip_fits_200px_panel`.

<a id="p1-15"></a>**P1-15. Export "0 matched" explanation.**
- When the target has 0 matched objects, show the reason instead of a red bar, e.g. "Target `[Hitsounds]` diff has no hit objects".
- Tests: `zero_match_reason_empty_target` (in `dawsu-application`) and `export_shows_reason_not_red_bar` (kittest).

<a id="p1-16"></a>**P1-16. Repro-first UI bugs.** `needs_user: true` until there is a repro.
- The Keysounds Inspector state leak and the Quick Start wrong arrows/labels could not be found in code.
- You supply steps or screenshots; then each bug becomes its own slice with `red_on_base: true`.

**Phase 1 exit:**
1. Open one PR `roadmap/phase-1` → `main`.
2. Run the full gate, plus `cargo test -p dawsu-application --no-default-features --locked`.
3. Get a Neon READY comment.
4. Run the manual GUI checklist on a copied map.
5. You tag `v1.6.0-alpha.2`.

### Phase 2: alpha.3 consolidation (tasks are added to the ledger when the phase opens)
- **P2-a.** Preferences: one home each for the Songs folder and the Sample library (`prefs.rs:551,557` vs `595,600`). Label whether the song offset overrides or adds.
- **P2-b.** One name and one stored setting each for:
  - "Timing tolerance / Match within";
  - "Keep target hits at 5% / Mute un-hit slider ends".
- **P2-c..e.** Copy Slices A-C. Acceptance comes from vault `research/codex/dawsu-feature-workbench.md` L53-61. For example:
  - a clap at 1000 ms matches a target at 1005 and misses 1006;
  - cancel writes nothing;
  - an edit made after preview is never overwritten.
- **P2-f.** Fold Copy… into Export…. **Needs a UI decision popup**, with mockups first.
- **P2-g.** Canonical drum-slot bounce names. **Needs D5.**
- **P2-h.** Default workspace declutter: right panel closed, contextual Batch Volume, Zoom folded into the ruler, Media Folder/Pack column, Drum Map headers, beat units in Pattern Stamp. **Needs a picture-round decision** before slicing.
- Dropped: the co-occurrence packer and the "single matcher" item. Both already exist (`index_packing.rs`, `copy.rs:321`).

### Phase 3: beta (added when the phase opens)
- **P3-a.** A v128 → v14 cross-version test that preserves Soft green lines, with a matching `oracle_cmd`.
- **P3-b.** Spike: what lazer "Edit externally" temp folders break today. One probe, then a decision.
- **P3-c..e.** Live RC checks in a new `dawsu-hitsounding/src/rc_checks.rs`, shown in `problems.rs`:
  - (c) MP3 / 0-byte / non-44-byte `blank.wav` / under 25 ms;
  - (d) peak delay over 5 ms, stereo imbalance, active hits at or below 20% volume (5% ends exempt);
  - (e) unused files, leftover `[Hitsounds]` diff, `.osz` budget.
- **P3-f.** Audit the remaining M3 items: Sections Drawer, zoom cap, drag `.wav` to the timeline, folder watcher, sample-set headers, Backup Trash UI, F8 resolver. The audit is a report only; slices follow it.

### Phase 4: v1.7 Mapset-as-Tracks (needs its own `/plan-doc` before slicing)
Scope:
- overview layout (plain egui split unless D4 changes);
- a read-only guard;
- SR sort and colors;
- a 2048x24 texture cache with a benchmark;
- audition priority;
- cross-diff diagnostics and Import Master HS;
- volume automation (extending `volume_envelope.rs`);
- bottom mode tabs and the Playhead Behavior Cluster.

### Phase 5: v1.8 to v2.0 (needs its own `/plan-doc`)
- First audit Mixer D–K against what exists. Strips, the limiter, insert FX + PDC and the sidecar host exist; FX sends are missing.
- Keysounding: named overlap ops (Trim Same-Pitch Overlaps, Force Monophonic, Restrict Polyphony), velocity transforms, MIDI reset hygiene, take recording.

## 5. Risks and mitigations

| Risk | Impact | Mitigation | Check |
|---|---|---|---|
| Removal breaks old project files or snapshots | User data loss | serde ignores unknown keys; legacy fixture test | R-03 test |
| Removal drops a shared helper (`fixed`, Drum VST3 prefs) | Build break or lost setting | R-01 moves them (and their test) first | R-01 |
| Files over the ratchet | Gate fails | Extract first; caps may only go down | architecture tests |
| Cross-process HWND ownership freezes the UI | Editor hangs when the sidecar hangs | P1-06a spike decides before implementing | P1-06a manual kill test |
| C++ sidecar change not built by the gate | Broken sidecar ships | P1-06b `verify_cmds` runs the CMake build | P1-06b |
| Clock rewrite regresses audio | Audible drift or glitches | Extract first, frame-exact tests, `rt_no_alloc.rs`, manual listen | P1-07 |

## 6. Open assumptions
1. PR #206's fixes match the manifesto's FIX-06 / FIX-07 / Follow Off / pan wording. P0-01 confirms this against the vault Wave 1 tables.
2. `drum_lanes` is used only by drum detection, per its doc comment at `project.rs:111`. R-03 checks for other readers.
3. WASAPI may not report stream latency. P1-07 falls back to 0 plus a user offset.
4. CMake and the VST3 SDK are available on the runner machine. P1-06a confirms this.
5. Perf numbers are recorded, not gated (P1-11).
6. The FIX/FEAT acceptance criteria are this plan's own reading of the manifesto plus the Issue #205 tables, not an original spec. Skim §4 Phase 1 to confirm them.
7. The line-level call-site references in R-02/R-03 and the total LOC figures come from read-only audits. Each slice re-checks them, because lines drift as earlier slices land.
