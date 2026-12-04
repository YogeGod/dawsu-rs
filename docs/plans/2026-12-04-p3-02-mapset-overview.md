# P3-02: Mapset overview (FEAT-04 core) — plan

Status: **draft; owner decisions OD1-OD4 settled 2026-12-04; awaiting plan approval**, then `/plan-review`. No code changes yet.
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
