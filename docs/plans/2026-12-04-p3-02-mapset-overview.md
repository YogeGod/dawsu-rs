# P3-02: Mapset overview (FEAT-04 core) — plan

Status: **owner-approved 2026-12-04; /plan-review Changes requested, all 10 major and 13 minor fixes folded in as section 8 (Revision 1).**
- S1a and S1b were merged (58b3f35, 990cea7). Their wiring (`pub mod mapset_overview;`, the async job) was dropped by the a1a8bc7 snapshot; OVX-0 in `2026-12-05-p3-02c-overview-export.md` restores it.
- S2 and S2b are done on track branches. On `main`, S2's files exist but are not declared as modules, and S2b's preference/menu wiring is missing.
- S3 was cancelled and replaced by P3-02b SCR-1a.
Date: 2026-12-04. Baseline: `main` @ `cd252c7`. Ledger: `roadmap-tasks.json` P3-02 (no acceptance criteria there yet; this plan supplies them). Plan entry: PL-P3-02.
Spec source: vault `research/dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code Edition).md` §8 "FEAT-04" (L389-438).

## 1. Goal and non-goals

**Goal.** A collapsible, resizable **Mapset overview** panel above the editor. It shows the whole song for every difficulty of the open mapset at once:
- a pinned **Song row** (master row): song waveform, red lines, bookmarks, kiai;
- one **difficulty row** per `.osu` in the folder, sorted by star rating (SR), headed by an SR-colored badge, the difficulty name and the mapper;
- each row's hits as small diamonds colored by volume, baked into one cached texture per difficulty and redrawn only when that difficulty changes;
- a playhead line and a box showing what the editor currently shows.

The overview is **read-only**: it never places, moves or deletes a hit. A click on the Song row or the open difficulty's row moves the editor there. A single click on another difficulty's row highlights it, and a double-click opens it (OD4).

**Non-goals (they belong to later slices):**
- Missing/orphan markers (`▼`, `◇`), health badges, Import Master HS: **P3-03**.
- Solo `S`, exclusive single-diff audition, clickable section regions, Link Overview & Editor, Keep Editor Contents: **P3-04**.
- `Vol` automation lanes, Group Editing `G`, green-line rasterizer: **P3-05**.
- Computing star rating ourselves. See owner decision OD1.
- `TextureHandle::set_partial`. A full 2048×24 re-upload is 196 KB and happens only when a difficulty changes. Add partial updates only if a measurement shows the re-upload matters.
- Replacing the existing diff tab strip (`apps/native/src/strip.rs`) or the timeline's own overview row (`timeline.rs:819`).

## 2. Current state (verified 2026-12-04)

### Mapset model
- `Document` holds **one** parsed difficulty plus `difficulties: Vec<PathBuf>`, every `*.osu` in the folder, unsorted ([document.rs:30-36](../../crates/dawsu-application/src/document.rs#L30-L36), `read_dir` at :133-138). Only the open difficulty is decompiled (`decompile` at [document.rs:112](../../crates/dawsu-application/src/document.rs#L112)).
- Other difficulties are read from disk by each feature on its own: Copy (`output.rs:2077`), Shared Base apply-all (`base_layer.rs:795-812`), and the Diff ribbon's `PreviewDiffCache`, which is keyed by `(path, mtime, len)` ([preview_diff.rs:63-118](../../crates/dawsu-application/src/preview_diff.rs#L63-L118)). That cache parses **on the calling thread** and keeps only object times.
- Switching difficulty always goes through `Application::request_open(path)` (`app_save_io.rs:998`). A dirty map parks the path in `pending_open`, which brings up the existing save prompt.
- `[Hitsounds]` difficulty: `is_hs_version_name` / `is_osu_hs_diff` (`desktop_services.rs:17,27`). No "master" flag exists.

### Star rating
- No SR calculation exists in the workspace. `rosu` is a banned word in `crates/dawsu-editor/tests/architecture.rs:104`.
- The only SR source is osu!.db through the Songs index: `SongDiffEntry.stars` is the own-mode SR, and it is 0 for a difficulty that osu! has not rated or that was found only by a folder scan ([songs_index.rs:47-55](../../crates/dawsu-songs/src/songs_index.rs#L47-L55), filled at :294). The Songs folder is `Preferences.songs_folder` (`preferences.rs:23`).
- The in-memory index is `SongsIndexCache` ([cache.rs:23](../../crates/dawsu-songs/src/cache.rs#L23)), a Clone/Arc single-flight cache. `entries_for(songs_dir)` (:82) returns the ready index or builds it. That build can delta-scan folders, or scan the whole Songs folder when there is no osu!.db (`songs_index/build.rs:50-75`), so it must stay off the UI thread. The only owner today is the Start screen (`apps/native/src/start.rs:969`, `start.cache`); `Application` holds none.
- There is no lookup by `.osu` path. `SongMapsetEntry` has `folder` and `diffs[].path` (`songs_index.rs:172-179`), so S1 adds one.
- Consequence: SR exists only for maps that live in the osu! Songs folder **and** that osu! stable has rated in osu!.db. A lazer-only user, a new or unsubmitted map, and a mapset copied outside Songs all get no SR.

### Volumes, timing, change signals
- Per-hit volume on the decoded model: `Moment::volume()` / `hit_volume(lane)` (`dawsu-hitsounding/src/model.rs:155,159`).
- Red lines: uninherited timing points, as built at `document.rs:116-120`. Bookmarks: `Document::bookmarks()` (`bookmarks.rs:15`).
- **Kiai:** nothing exposes it. Raw access is only `TimingPoint::effects()` (`dawsu-osu-format/src/records.rs:54`). Kiai is flag value 1 (bit 0) in pinned lazer `osu.Game/Beatmaps/Legacy/LegacyEffectFlags.cs:12`; `OmitFirstBarLine` is 8.
- `view_revision` / `ViewStateToken` (`dawsu-application/src/lib.rs:408,784,788,1143`). No per-difficulty revision exists. Sibling `.osu` changes are tracked by mtime (`osu_watch.rs:70,150`), exposed as `Application::take_siblings_changed()` (`app_save_io.rs:2248`), which nothing calls yet.

### Native UI
- Frame code: `impl eframe::App for Native` in [apps/native/src/lib.rs:492](../../apps/native/src/lib.rs#L492). In the editor's `CentralPanel` (:1050), `strip::show` (:1056) is drawn first, then `timeline::show` (:1093). The new panel goes between them.
- Waveform: `timeline_paint::paint_waveform_lod(rect, time_left, width, start_ms, ms_per_px, …, mipmap, …)` ([timeline_paint.rs:100](../../apps/native/src/timeline_paint.rs#L100)) with the `wave::WaveMipmap` pyramid (`wave.rs:196`). Passing `start_ms = 0` and `ms_per_px = duration / width` gives a whole-song row.
- The existing single-diff overview row: `overview_time` (`timeline.rs:800`) and `overview_colour` (`timeline.rs:805`, three volume bands: under 45 blue, 45-74 purple, 75 and up pink).
- Textures: the Start-screen thumbnails use an LRU of 128 (`start.rs:252-335`). There is no `set_partial` anywhere.
- Bookmark drawing helpers: `bookmark_pins.rs:11,28,36`.
- Persisted panel prefs are fields on `Preferences` with serde defaults, for example `song_bar_height` (`preferences.rs:94-95`).

### Size limits (`crates/dawsu-application/tests/architecture.rs`)
- New files: 800 non-test LOC.
- `apps/native/src/lib.rs`: cap 1435 (+25 margin), about 1446 total lines today. Add at most about 10 lines.
- `apps/native/src/timeline.rs`: at its cap 1950. **Do not touch it**; call its `pub` helpers.
- `crates/dawsu-application/src/lib.rs`: cap 1199. Add one field and one accessor at most.

### Tests
- `egui_kittest` smoke harness: `apps/native/src/smoke_tests/mod.rs` (`build_harness`, `copy_fixture_map`, `copy_synthetic_multi_diff` writes 2 inline difficulties).
- No fixture mapset has 3 or more difficulties of one song. P3-02 adds a synthetic one, written by the test at run time.

## 3. Design

```mermaid
flowchart TD
  O["Map opens / sibling .osu mtime changes / own Save"] --> J["dawsu-application: overview job (worker thread)"]
  J -->|"per .osu: OsuFile::read + decompile"| S["DiffSummary: version, creator, mode, hits (time, volume), red lines, kiai, stamp"]
  J -->|"step 2: SongsIndexCache.entries_for + stars_for"| R["stars: Option<f64>"]
  S --> P["poll_async_jobs: store MapsetOverview, bump view_revision"]
  R --> P
  P --> N["apps/native/src/mapset_overview.rs"]
  N -->|"stamp changed"| T["rasterize 2048x24 ColorImage -> TextureHandle (one per diff)"]
  N --> D["draw: Song row (waveform, red lines, bookmarks, kiai) + diff rows (badge, name, texture quad) + playhead + view box"]
  D -->|"click"| A["Ask::Seek(ms) or Ask::Open(path, ms) -> request_open / view move"]
```

### 3.1 Domain: `crates/dawsu-application/src/mapset_overview.rs` (new)
- `DiffSummary { path, version, creator, mode, stars: Option<f64>, is_hs: bool, hits: Vec<(f64, u8)>, kiai: Vec<(f64, f64)>, red_lines: Vec<f64>, stamp: (SystemTime, u64), problem: Option<String> }`.
- `MapsetOverview { mapset: PathBuf, generation: u64, rows: Vec<DiffSummary> }`, stored as one `pub(crate)` field on `Application` with a `mapset_overview()` accessor.
- **Loading runs on a worker thread** through the existing async-job polling (`async_jobs.rs:658`). It never runs in `update`. Each `.osu`:
  1. `std::fs::metadata` (live mtime and length; never `DirEntry::metadata`);
  2. `OsuFile::read`, then the same `decompile` the open document uses, giving `hits` from `Moment::volume()`;
  3. a refused or unreadable file gives a row with `problem` set and no hits (the UI shows "Can't read: <reason>").
- The job reuses a row whose `(mtime, len)` stamp is unchanged, so a refresh after one save re-reads one file.
- **Triggers:** opening a map, `take_siblings_changed()` returning true, and the open difficulty's own Save. The open difficulty's row is rebuilt from the in-memory document when its `history_version` changes, with a 300 ms debounce, so edits show without a disk read.
- A cancel flag drops a stale job when another map opens (same pattern as the existing jobs). The in-flight flag uses a drop guard (AGENTS.md "Workers, cleanup & NTFS").
- **Star rating** (see OD1), in two phases so rows never wait on the index:
  1. Rows are published first with `stars: None`.
  2. The native side hands the shared `SongsIndexCache` to the request (creating it the same way as `start.rs:969` when the Start screen never made one). A second worker step calls `entries_for(songs_folder)` and fills in the stars, then the rows are re-ordered.
  - New pure lookup in `dawsu-songs`: `SongsIndex::stars_for(osu_path) -> Option<f64>`. It matches the mapset folder name, then the file name. 0 becomes `None` ("unrated").
  - When `songs_folder` is empty, or the map is outside it, step 2 is skipped.
- **Order** (`order_rows`, pure):
  1. a `[Hitsounds]` difficulty first (pinned, gold left border);
  2. rated difficulties by SR, highest first, as the manifesto's "descending SR";
  3. unrated difficulties by hit count, highest first;
  4. ties by version name.
- **SR tier** (`sr_tier(stars) -> Tier`, pure): Easy < 2.00, Normal < 2.70, Hard < 4.00, Insane < 5.30, Expert < 6.50, Expert+ ≥ 6.50, and Unrated. The colors are the manifesto's. The badge text is dark ink `#09090b` up to Expert and white on Expert+ and Unrated.
- **Kiai** (`kiai_intervals(&[TimingPoint], song_end) -> Vec<(f64, f64)>`, pure): effects bit 0 on, then off, across red and green lines, closed at song end.

### 3.2 Native: `apps/native/src/mapset_overview.rs` (new)
- `pub fn show(ui, app, view, state) -> Option<Ask>`, where `Ask` is either `Seek(ms)` or `Open(PathBuf, ms)`. It is called from `lib.rs` between `strip::show` and `timeline::show` inside `egui::Panel::top("mapset-overview").resizable(true)`. Default height is the Song row plus 4 difficulty rows (28 + 4 × 24 px); the user's height is persisted.
- **Visibility:** **shown by default** (OD2). The View › Mapset overview toggle hides it, and the choice is stored in `Preferences.show_mapset_overview` (serde default `true`). It is never drawn on the Start screen or for a map without a folder.
- **Header column** uses the timeline's header width (`timeline::header_width`), so overview x and editor x line up. Each row shows the SR badge (`4.52★`, or `–` when unrated), the version, and the creator in secondary text. The open difficulty's row is outlined in the accent color.
- **Texture cache:** `HashMap<PathBuf, (stamp, TextureHandle)>`, cleared when the mapset changes and capped at the number of rows.
  - `rasterize(hits, duration_ms) -> ColorImage` (pure, 2048×24) draws a 5 px diamond per column in the volume color (OD3). Overlapping hits keep the loudest.
  - Upload only when the row's stamp differs from the cached stamp, with linear filtering.
  - Drawing a difficulty row is one textured rectangle.
- **Song row:** `paint_waveform_lod` over the whole song, red lines as 1 px ticks, bookmark ticks (`bookmark_pins` colors), kiai as a translucent band. The data is the open difficulty's.
- **Overlays:** the playhead (`app.visual_position_ms()`) as a full-height line, and the editor's visible range (`view.start_ms` .. `view.ms_of(width)`) as an outlined box.
- **Read-only guard:** the panel allocates its own rect with `Sense::click()` only. It never builds `Action::Pointer` and never calls `tools::pointer`.
  - Click on the Song row or on the open difficulty's row: `Seek(ms)`. `lib.rs` moves the view to centre `ms`, the same as a timeline overview click, and does not move the playhead.
  - Single click on another difficulty's row: highlights that row (outline, panel-local state). Nothing else changes.
  - Double-click on another difficulty's row: `Open(path, ms)`. `lib.rs` calls `request_open(path)` (the save prompt appears if dirty) and centres `ms` after the open finishes.
  - Drag and right-click do nothing. Hover shows a tooltip with the version, creator, SR and "Double-click to open".
  - Note for P3-04: double-click on a difficulty row is now taken. P3-04's "double-click sets the Cycle Region to a section" applies to section regions on the **Song row** only.

### 3.3 Why this shape
- One summary per difficulty, built off-thread, keeps `update` under 16 ms.
- One texture per row turns N rows of diamonds into N quads, which meets the manifesto's "8 textured quads for 8 difficulties".
- Reusing `decompile` means the overview's volumes match what the editor shows for the same file.
- `timeline.rs` stays untouched (it is at its cap). `lib.rs` gets a call site, a View-menu check and the `Ask` handling only.

## 4. Tasks

Each slice is one branch, one commit series, one PR (or one Ravenseat track), with targeted tests during TDD and `node tools/verify-handoff.mjs --auto` once before handoff.

**S1 — domain summaries (`dawsu-application`, plus `dawsu-songs` for the lookup)**, effort medium.
- Add `mapset_overview.rs`: `DiffSummary`, `order_rows`, `sr_tier`, `kiai_intervals`, the worker job (rows first, then stars), stamp reuse, cancel, the drop guard, and the `Application` field and accessor.
- Add `SongsIndex::stars_for` in `crates/dawsu-songs/src/songs_index.rs`, with unit test `stars_for_matches_folder_then_file_and_maps_zero_to_none`.
- Tests (unit, in the new file):
  - `kiai_intervals_open_and_close_across_green_lines`: kiai on at 1000, off at 3000 on a green line, on at 5000 to song end 8000 gives `[(1000,3000),(5000,8000)]`.
  - `order_rows_pins_hitsounds_then_sr_desc_then_unrated_by_hits`.
  - `sr_tier_boundaries`: 1.99 Easy, 2.00 Normal, 2.69 Normal, 2.70 Hard, 3.99 Hard, 4.00 Insane, 5.29 Insane, 5.30 Expert, 6.49 Expert, 6.50 Expert+, `None` Unrated.
  - `job_reuses_unchanged_rows`: after touching one of 3 files (mtime sleep of at least 30 ms), only that row's hits are rebuilt (a read counter).
  - `unreadable_diff_gives_problem_row`: a truncated `.osu` gives a row with `problem` set; the other rows still load.
  - `stale_job_is_dropped_when_another_map_opens`.
- Accept: the tests pass; `mapset_overview()` returns rows for a 4-difficulty synthetic mapset after `poll_async_jobs`; no call in the job runs on the UI thread (the job is built only in the worker closure).
- Verify: `cargo nextest run -p dawsu-application mapset_overview`.

**S2 — panel drawing (`dawsu-native`)**, effort high.
- Add `apps/native/src/mapset_overview.rs`, the `Preferences` fields (`show_mapset_overview`, `mapset_overview_height`), the View menu toggle, and the call in `lib.rs`.
- Add a synthetic 4-difficulty mapset writer in `smoke_tests/mod.rs`, modelled on `copy_synthetic_multi_diff`: `[Hitsounds]` with no SR, plus Easy, Hard and Insane with different hit counts and volumes. SR comes from a stub index entry (S1 exposes a test hook to inject stars).
- Tests:
  - unit `rasterize_puts_one_diamond_per_hit_in_its_volume_color`: hits at 0 %, 50 % and 100 % of the song give colored pixels in columns 0, 1023-1024 and 2047, with no other non-transparent columns;
  - unit `rasterize_keeps_the_loudest_when_hits_share_a_column`;
  - smoke `mapset_overview_lists_every_diff_in_order`: 5 rows (Song, Hitsounds, Insane, Hard, Easy). The rows are painter-drawn, so each row's response sets `widget_info` with its label; the test reads those labels from the accessibility tree;
  - smoke `mapset_overview_textures_upload_once_per_change`: 3 frames give 4 uploads total; editing the open difficulty then gives 1 more upload (counter on the cache);
  - smoke `mapset_overview_is_shown_by_default_and_hides_from_view_menu` (the hidden choice survives a prefs round-trip);
  - smoke `mapset_overview_draw_is_one_quad_per_diff_row`: in the tessellated output for the panel's clip rect, exactly 4 meshes use a **user** texture id (`TextureId::User`, i.e. the row textures; text meshes use the font atlas and are not counted). This is the proxy for the 0.2 ms target; see risk R3.
- Accept: the tests pass; `lib.rs` stays within its cap; the panel's height persists across a restart (prefs round-trip test).
- Verify: `cargo nextest run -p dawsu-native mapset_overview`; `cargo clippy -p dawsu-native --all-targets -- -D warnings`.

**S3 — interaction, read-only guard, refresh (`dawsu-native` + `dawsu-application`)**, effort medium.
- Click handling (`Seek` / `Open`), centring after open, hover tooltip, the open difficulty's outline, refresh on `take_siblings_changed()` and Save, and the debounced in-memory row for the open difficulty.
- Tests (smoke):
  - `overview_click_on_song_row_moves_view_not_playhead`;
  - `overview_single_click_on_other_diff_only_highlights_it` (the open document's path is unchanged);
  - `overview_double_click_on_other_diff_opens_it_and_centres_time` (the open document's path changes; `view.start_ms` centres the click within 1 px);
  - `overview_double_click_on_dirty_map_shows_save_prompt` (`pending_open` set, nothing lost);
  - `overview_never_edits`: press, drag 200 px, release and right-click across every row; `history_version` and the hit count are unchanged and no `Action::Pointer` is emitted;
  - `external_edit_of_sibling_refreshes_only_its_row` (rewrite a sibling file, poll; that row's hit count changes and the others' stamps don't);
  - `editing_open_diff_updates_its_row_after_debounce`.
- Accept: the tests pass, plus a two-part manual GUI check in the built `dawsu-native`:
  1. **SR order (view only):** open a ranked mapset with 5 or more difficulties straight from the osu! Songs folder (osu! stable must have rated it). Do not edit or save. Rows are sorted by SR with the correct tier colors. A copy outside Songs is not in osu!.db, so it would show all Unrated.
  2. **Behaviour (on a copied mapset):** rows show as Unrated, ordered by hit count; a click opens the difficulty; the editor never changes from overview input; no visible stutter during playback with the panel open.
  - Record the F12 frame time with the panel open vs closed in the PR.
- Verify: `cargo nextest run -p dawsu-native -p dawsu-application`; full gate `node tools/verify-handoff.mjs --auto`.

After S3: P3-02 is `passes: true` in `roadmap-tasks.json` (orchestrator), and `acceptance` and `tests` are filled in there from this plan.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | Decompiling every difficulty is slow on big mapsets (8+ difficulties, 3000+ objects) | Worker thread; stamp reuse; one file re-read per save | `job_reuses_unchanged_rows`; F12 manual note |
| R2 | SR is missing for new or unsubmitted maps (index 0) | `Unrated` tier, ordered by hit count, badge `–`; tooltip says "No star rating in osu!.db yet" | `order_rows…`, `sr_tier_boundaries` |
| R3 | The 0.2 ms CPU target can't be timed reliably in CI | Gate on structure (one textured quad per row, uploads only on change); record real timings manually | the two S2 smoke tests; PR note |
| R4 | A texture leak when maps switch often | The cache is cleared on mapset change and capped at the row count | `…upload_once_per_change` |
| R5 | `lib.rs` goes over its cap | Panel, prefs UI and `Ask` handling live in the new module; `lib.rs` gets about 10 lines | architecture test |
| R6 | A stale job writes rows for the previous map | Generation and cancel flag checked before store | `stale_job_is_dropped…` |
| R7 | A refused difficulty (unsupported mode, corrupt) breaks the panel | `problem` row; other rows unaffected | `unreadable_diff_gives_problem_row` |
| R8 | Overview clicks change the map | Separate `Sense::click` rect; no `Action::Pointer` path | `overview_never_edits` |
| R9 | The flaky smoke tests (findings 12 and 13) make S2/S3 gates fail at random | Run the S2/S3 smoke tests by name during TDD; the full gate once; re-run a known flake once and note it | gate log |

## 6. Owner decisions (settled 2026-12-04)

| # | Decision | Owner's answer |
|---|---|---|
| OD1 | Star rating source | **osu!.db only.** Otherwise Unrated, ordered by hit count. No calculator now. |
| OD2 | Default visibility | **Shown by default** (not the recommendation). View › Mapset overview hides it; the choice is remembered. |
| OD3 | Volume colors | **Reuse the existing overview colors** (blue / purple / pink at 45 and 75). |
| OD4 | Row click | **Double-click opens** another difficulty (not the recommendation). A single click only highlights it. Double-click on a difficulty row is therefore not available to P3-04. |

The options as they were put to the owner:

- **OD1. Star rating source.** Recommended: read SR from osu!.db through the existing Songs index only, and show `Unrated` otherwise.
  - Cost of that choice: lazer-only users, new or unsubmitted maps, and mapsets outside the Songs folder get all-Unrated gray rows, ordered by hit count, so half of the "SR color tiers" headline is missing for them.
  - The alternative is our own SR calculator ported from lazer and checked against the oracle. That is a large separate plan, about 2-4 slices for osu!standard alone.
- **OD2. Default visibility.** Recommended: hidden by default, turned on from View › Mapset overview (the P2-02 declutter direction), with the choice remembered.
- **OD3. Volume colors.** Recommended: reuse the existing overview colors (`overview_colour`: under 45 blue, 45-74 purple, 75 and up pink), so one volume has one color across the app. The alternative is the manifesto's cyan/amber/red bands (20-40 / 50-70 / 80-100), which would then also be applied to the existing overview row so the two never disagree.
- **OD4. Row click.** Recommended: a click on another difficulty opens it and centres the clicked time, and a click on the Song row or the open difficulty's row only moves the view. The alternative is that a click only selects, and a double-click opens. P3-04 later uses double-click for "set Cycle Region to section".

## 7. Open assumptions

1. `decompile` accepts every difficulty a user would hitsound; difficulties it refuses (for example some non-standard modes) show as problem rows. S1 lists which modes refuse.
2. `SongsIndexCache::entries_for` is usually already warm, because the Start screen built it. When it is cold, the overview's second worker step pays for the build (possibly a full folder scan without osu!.db). The rows are visible meanwhile and only the SR order arrives late.
3. The `[Hitsounds]` difficulty is pinned first even when osu!.db rates it higher or lower. P3-03/P3-04 decide whether it becomes the "master" for audition and diagnostics.
4. Red lines, bookmarks and kiai on the Song row come from the open difficulty. In ranked mapsets these match across difficulties; per-difficulty differences show up in P3-03 diagnostics, not here.
5. A 2048-column texture stretched over a 1000-2500 px wide row is sharp enough; if not, S2 raises the width to 4096 (one constant).
6. The existing timeline overview row stays. Whether it is removed once the mapset overview exists is a later declutter question, not P3-02.

## 8. Revision 1 after /plan-review (2026-12-04)

The independent review returned **Changes requested**: no critical findings, 10 major, 13 minor. The orchestrator checked M1, M5, M6, M8 and M9 against the code before folding them in. **This section supersedes sections 3 and 4 where they differ.** Owner decisions OD1-OD4 are unchanged.

### 8.1 Major fixes

| # | Problem | Fix | Verified by |
|---|---|---|---|
| M1 | `crates/dawsu-application/src/lib.rs` is at its cap (1199 + 25, `tests/architecture.rs:42`). About 1 line is left; the plan needed 5-7. `app_save_io.rs`, `async_jobs.rs` and `view.rs` have about 26, 16 and 11 lines left. | The overview state lives in `AsyncJobsState` (`async_jobs.rs:88`). `lib.rs` gets only `mod mapset_overview;`. The accessor and all logic sit in an `impl Application` block inside `mapset_overview.rs`. Each trigger hook in `app_save_io.rs` is one line. S0 measures the headroom first. | `cargo test -p dawsu-application --test architecture` in every slice |
| M2 | Textures keyed by `(mtime, len)` never change for in-memory edits. Rows are baked against `duration_ms`, which falls back to last hit + 2000 ms until the song decodes (`app_playback.rs:36-45`, `document.rs:238-245`). | Every row carries a `revision: u64` that rises on every rebuild. The texture key is `(path, revision, duration_ms.to_bits(), TEX_W)`. The existing handle is reused with `.set()`. | unit `duration_change_rerasterizes`; smoke "edit + debounce = exactly 1 upload" |
| M3 | Disk worker and memory rebuild both write the open row. After Discard-and-open (`app_save_io.rs:1104-1111`), stamp reuse would keep never-saved hits in the old difficulty's row. | The open row comes **only** from memory, and the worker skips the open path. Each row records `source: Disk \| Memory`, and only Disk rows are reused. When the open path changes, the previous open path is re-read from disk. | `worker_never_overwrites_open_row`, `discarded_edits_never_show_in_sibling_row` |
| M4 | A trigger during an in-flight job is lost: `take_siblings_changed` is take-once (`osu_watch.rs:70-72`). Save bumps `document_generation` (`app_save_io.rs:1847`), so it cannot be the stale-job key. No repaint is scheduled. | The in-flight state is `Option<Receiver>` with `Disconnected` handling (as `song_job`, `app_save_io.rs:1387-1403`). A `rerun_requested` bit restarts the job when it finishes. `overview_generation` bumps only when the mapset **folder** changes. Native calls `request_repaint_after(100 ms)` while a job is in flight and at the debounce deadline. | `trigger_during_inflight_job_reruns`, `save_does_not_drop_inflight_refresh`; manual: an external edit appears without moving the mouse |
| M5 | `OsuWatch` never flags the first sibling added to a single-difficulty set (`osu_watch.rs:95-99`). `reset_for` on open and Save re-snapshots and hides writes. `Document.difficulties` is a list taken once at open. Sibling changes have no debounce. | The job does its own `read_dir` of the folder: `entry.file_type()`, live `fs::metadata`, stamp compared with `!=`, files over `MAX_SIBLING_OSU_BYTES` (`preview_diff.rs:17`) skipped. Every Save and Output completion triggers a full re-stat. `OsuWatch` gets an explicit `initialised` flag. On a read or parse failure where a good row exists, the old row stays with `stale = true` and is retried on the next trigger. | `osu_watch_flags_first_sibling_added_to_single_diff_set`, `transient_read_failure_keeps_previous_row` |
| M6 | `Document::read_matching` canonicalises the path (`document.rs:84`, giving `\\?\` on Windows) while `songs_folder` is not canonical. Without osu!.db, `entries_for` scans the whole Songs folder and finds no SR. A second `SongsIndexCache` would race on the `.sidx` write. Republishing `stars: None` on each refresh makes rows jump. | Both paths are canonicalised, `\\?\` stripped, and compared ASCII case-insensitively. Step 2 runs only if `discover_osu_db(songs_dir)` finds a file. Native always uses the one `start.cache` slot (`start.rs:969`), creating it there if missing. A per-mapset `stars: HashMap<PathBuf, Option<f64>>` survives refreshes, and only unseen paths are looked up. | `stars_for_matches_unc_and_case_variants`, `no_osu_db_skips_index_build`, `refresh_keeps_star_order` |
| M7 | `wave_mipmap` is private in `timeline.rs:86`, which P3-02 must not touch. `paint_waveform_lod` rebuilds a mesh every frame. | The Song row's waveform, red lines and kiai are baked into **one texture** keyed on (waveform fingerprint, document generation, duration bits, `TEX_W`), built from the overview's own `wave::WaveMipmap` (`wave.rs:196`). The Song row is one quad too. | the quad-count test includes the Song row |
| M8 | The panel draws before `follow.sync_and_scroll` and the `prev_start_ms` capture (`apps/native/src/lib.rs:1072-1082`), so Follow undoes a `Seek` during playback. `request_open` returns silently when busy (`app_save_io.rs:999`). A save prompt can be cancelled and an open can fail or redirect. A new map resets the view. | `Seek` calls `follow.suspend_if_playing`. Busy: a toast says "Busy — try again in a moment". `pending_centre: Option<(PathBuf, f64)>` is applied only on the frame after the new-map view reset, when the document path equals its path. It is cleared on cancel (`clear_pending_open`), failure, another path opening, or after one apply. | `overview_seek_during_playback_suspends_follow`, `cancelled_save_prompt_drops_pending_centre` |
| M9 | `ctx.load_texture` gives `TextureId::Managed`, not `User`, so the quad test would count 0. `#[cfg(test)]` hooks in `dawsu-application` are invisible to `dawsu-native` tests. A 5 px diamond covers 5 columns. | The quad test counts `Shape::Mesh` entries in `harness.output().shapes` whose texture id is one of the cache's own handle ids. Native tests get `#[doc(hidden)] pub fn set_mapset_overview_stars(..)`. Sibling-refresh and debounce tests move to `dawsu-application`, where `OsuWatch::set_timings` is reachable. The rasterize test checks centre columns 0, 1023-1024 and 2047 with a ±2-column extent. | the S1/S2 tests as rewritten below |
| M10 | Shown by default (OD2) moves the timeline about 124 px down in every existing smoke test. | S2 runs the **whole** `dawsu-native` suite. A failure is fixed by enlarging that harness, never by weakening a test or hiding the panel. | `cargo nextest run -p dawsu-native` in full |

### 8.2 Minor fixes
1. Use `egui::Panel::top("mapset-overview").resizable(true).show_inside(ui, ..)`. Write the height preference on resize release only (pattern at `apps/native/src/lib.rs:1138`). Clamp the height; rows scroll when they exceed it. Hide the panel in `keys_mode`, like the strip.
2. Assumption 7.1 is answered: `rules.rs:140` refuses every mode except osu!standard (0). Row status reuses the `PreviewDiffStatus` shape (`preview_diff.rs:30-34`) and says, for example, "osu!taiko difficulty: not shown". Problem rows sort last.
3. Publish at most **2** `view_revision` bumps per refresh (rows, then stars). Each bump rebuilds the scene (`apps/native/src/lib.rs:517-539`).
4. A double-click opens only when the double-clicked path equals the highlighted path, so a re-sort between the two clicks cannot open the wrong difficulty.
5. The SR tier is computed from the same 2-decimal value the badge shows.
6. No jobs and no SR lookup run while the panel is hidden (native passes `visible`).
7. The manifesto's BPM/meter labels are a **non-goal** for P3-02 (deferred to P3-03 with the other Song-row markers). Red-line ticks are drawn.
8. `kiai_intervals` stable-sorts by time. At equal times it follows pinned lazer (`LegacyBeatmapDecoder.cs` `addControlPoint`/`flushPendingPoints`): among adjacent same-time lines the last green line wins, else the first red line (checked in R-P3-02-S1a; the test keeps its fixed name `kiai_same_time_red_green_uses_file_order`).
9. Kiai and red lines are computed for the open document only (`SongLane`), not per difficulty.
10. S1 verify adds `cargo nextest run -p dawsu-songs`.
11. Manual SR check: use a scratch `Songs/` folder holding the copied mapset folder (same folder name) plus a copied `osu!.db` next to it. Never open the real osu! install (AGENTS.md: test only on copies).
12. R9's flaky tests are PL-FINDING-12 (drum_map_setup smoke tests under load) and PL-FINDING-13 (wave1_item6 global palette).
13. The overview duplicates part of `PreviewDiffCache` (`preview_diff.rs:63`). Accepted for now; a later merge is noted, and no shared abstraction is built in P3-02.

### 8.3 Revised tasks (supersede section 4)

**S0, prep (`dawsu-application`, about 30 min).** Run `cargo test -p dawsu-application --test architecture` and record the headroom of `lib.rs`, `async_jobs.rs`, `app_save_io.rs` and `view.rs`. If `async_jobs.rs` has fewer than 12 lines left, extract one cohesive block into a submodule first, with no behaviour change. Verify: the architecture test plus `cargo nextest run -p dawsu-application`.

**S1, domain (`dawsu-application` + `dawsu-songs`), effort high.**
- Types:
  - `DiffSummary { path, version, creator, mode, status: Ready | UnsupportedMode{mode} | Unreadable{msg}, is_hs, hits: Vec<(f64, u8)>, stamp, revision, source: Disk | Memory, stale }`.
  - `MapsetOverview { folder, overview_generation, revision, rows, song: SongLane { red_lines, kiai } }`, stored in `AsyncJobsState`.
- Job and triggers as in M3-M6 and minor fixes 3 and 6. A same-folder difficulty switch keeps the rows and only rebuilds the open row and the previous open path.
- `OsuWatch` `initialised` flag (M5). `SongsIndex::stars_for` with path normalisation (M6).
- Tests:
  - from section 4 S1: `kiai_intervals_open_and_close_across_green_lines`, `order_rows_pins_hitsounds_then_sr_desc_then_unrated_by_hits` (problem rows last), `sr_tier_boundaries`, `job_reuses_unchanged_rows`, `unreadable_diff_gives_problem_row`, `stale_job_is_dropped_when_another_map_opens`;
  - new: `trigger_during_inflight_job_reruns`, `save_does_not_drop_inflight_refresh`, `worker_never_overwrites_open_row`, `discarded_edits_never_show_in_sibling_row`, `transient_read_failure_keeps_previous_row`, `osu_watch_flags_first_sibling_added_to_single_diff_set`, `external_edit_of_sibling_refreshes_only_its_row`, `editing_open_diff_updates_its_row_after_debounce`, `refresh_keeps_star_order`, `no_osu_db_skips_index_build`, `kiai_same_time_red_green_uses_file_order`;
  - in `dawsu-songs`: `stars_for_matches_folder_then_file_and_maps_zero_to_none`, `stars_for_matches_unc_and_case_variants`.
- Verify: `cargo nextest run -p dawsu-application -p dawsu-songs`; `cargo test -p dawsu-application --test architecture`.

**S2, drawing (`dawsu-native`), effort high.**
- Panel per minor fix 1. Textures per M2, with entries dropped when their rows disappear and the whole cache cleared on folder change. The Song row is one baked texture (M7). Repaints per M4. The prefs fields and View menu toggle are as in section 4.
- Tests:
  - `rasterize_puts_one_diamond_per_hit_in_its_volume_color` (±2-column extent) and `rasterize_keeps_the_loudest_when_hits_share_a_column`;
  - `duration_change_rerasterizes`;
  - `mapset_overview_lists_every_diff_in_order` (rows set `widget_info`);
  - `mapset_overview_textures_upload_once_per_change`: 5 uploads at open (Song row + 4), +1 after an edit and the debounce, +5 after the duration changes;
  - `mapset_overview_draw_is_one_quad_per_row` (managed ids from the cache, Song row included);
  - `mapset_overview_is_shown_by_default_and_hides_from_view_menu`;
  - `mapset_overview_hidden_in_keysounds_mode`;
  - the full `cargo nextest run -p dawsu-native` (M10).
- Verify: the above; `cargo clippy -p dawsu-native --all-targets -- -D warnings`; the architecture test.

**S3, interaction (`dawsu-native`), effort medium.**
- Clicks per section 3.2 as changed by OD4, M8 and minor fix 4. The tooltip says "No star rating in osu!.db yet" for Unrated rows.
- Tests:
  - `overview_click_on_song_row_moves_view_not_playhead`;
  - `overview_single_click_on_other_diff_only_highlights_it`;
  - `overview_double_click_on_other_diff_opens_it_and_centres_time`;
  - `overview_double_click_on_dirty_map_shows_save_prompt`;
  - `overview_never_edits`;
  - `overview_seek_during_playback_suspends_follow`;
  - `cancelled_save_prompt_drops_pending_centre`;
  - `double_click_after_resort_does_not_open_other_diff`;
  - `busy_double_click_shows_toast`.
- Manual check in the built `dawsu-native`:
  1. SR order on a scratch `Songs/` with a copied `osu!.db` (minor fix 11).
  2. Behaviour on a copied mapset that is not in osu!.db (all Unrated, ordered by hit count).
  3. F12 frame time with the panel open and closed, and an external edit appearing without moving the mouse.
- Verify: `node tools/verify-handoff.mjs --auto`.

### 8.4 Added risks

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R10 | A refresh trigger is lost while a job runs | `rerun_requested` bit | `trigger_during_inflight_job_reruns` |
| R11 | Unsaved or discarded edits show in a sibling row | Open row from memory only; Disk rows reused only | `discarded_edits_never_show_in_sibling_row` |
| R12 | SR path never matches, or a cold Songs scan wastes minutes | Normalised paths; skip without osu!.db; one shared cache | `stars_for_matches_unc…`, `no_osu_db_skips_index_build` |
| R13 | Follow undoes an overview click during playback | `suspend_if_playing` on `Seek` | `overview_seek_during_playback_suspends_follow` |
| R14 | The shown-by-default panel breaks existing smoke-test geometry | Full native suite in S2; enlarge harnesses only | `cargo nextest run -p dawsu-native` |

### 8.5 Remaining risks and unverified assumptions (from the review)
- The LOC headroom numbers are the reviewer's approximation; S0 measures them with the real test.
- The lazer order for a red and a green line at the same time (kiai) is not yet checked (minor fix 8).
- `decompile` time on large mapsets and the real cost of the quads are not measured; S3's manual F12 check records them.
- A 2048-wide texture shrunk without mipmaps may alias at high DPI (assumption 7.5); check it in the manual run.
- An NTFS stamp collision (same mtime tick and same length) can miss one change; it recovers on the next write.
- osu!.db SR can be out of date after edits that change objects; accepted.
- The shape-level texture count is not prototyped yet.
- Rows re-sorting while the user edits (hit counts of unrated difficulties change) is accepted and not tested.
