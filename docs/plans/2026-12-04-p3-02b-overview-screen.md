# P3-02b: Mapset Overview screen (replaces the in-editor overview panel) — plan

Status: **approved; /plan-review Changes requested, folded in as section 8 (Revision 1).** The owner approved it in advance on 2026-12-04 (Q-P3-02-SCREEN-PLAN: "Approve the screen plan once written"). SCR-1a is in review on track `R-P3-02b-SCR-1a`. SCR-1a2 and SCR-1b are queued. SCR-2 is not queued yet; it waits on P3-03 S4. Landing on `main` follows P3-02c OVX-0.
Date: 2026-12-04. Baseline: `main` @ `ccfbc8b`. Plan entry: PL-P3-02. Builds on P3-02 S1a/S1b/S2/S2b (merged) and changes the native slices of P3-04 and P3-05 (section 4.3).
**Spec:** [2026-12-04-p3-02-mapset-overview.md](2026-12-04-p3-02-mapset-overview.md) (owner, 2026-12-04: "this is the spec for it"). Its owner decisions OD1-OD4 and its Revision 1 fixes (section 8) stay binding. This plan changes only **where** the overview lives (a screen instead of a panel above the editor) and adds the owner's later items. Where this plan and P3-02 differ, P3-02 wins unless the difference comes from the screen move itself (OD2 visibility, the editor view box, Seek moving the view).
Owner input: mockup `F:/osu!/Songs/dawsu-rs__Mapset-as-Tracks_Overview_(Nunito_Sans___Automat.html` (read-only reference) and the owner's spec of 2026-12-04, with three answers:
1. The Overview is **the first screen you see after opening a mapset, before you open an individual difficulty**.
2. The in-editor overview panel is **removed**.
3. Scope is **the whole spec** (pinned master, SR colours, compact headers with `S` / Import from HS / `Vol`, read-only diamonds on ruler and waveform with kiai, a Cubase-style Vol sub-lane that shows how it maps to green lines, and a transport with play, scrub, BPM, solo switcher and zoom). It is built **with the current design system**: dawsu's egui palette, Inter, and the existing sizes. Not Nunito Sans, not shadcn.

## 1. Goal and non-goals

**Goal.** A full-window **Overview screen**, shown when a mapset opens, that lays the whole mapset out as tracks:
- **Transport header:** the existing transport (play/pause, time, position, BPM), a "Listening to" solo switcher, a horizontal zoom slider, and a small legend (read-only notice, volume colours, kiai swatch).
- **Ruler:** bar numbers and section bands (lead-in, bookmarks, kiai).
- **Song row:** the reference waveform with red lines and kiai.
- **Master row, pinned:** the `[Hitsounds]` difficulty, with an amber left border and a "Master" badge.
- **Difficulty rows:** sorted by star rating, highest first. Each header shows the SR badge, the name, the mapper, the hit count, `S` (solo), **Import from HS** and **Vol**.
- **Lanes:** hits drawn as diamonds coloured by volume in the three existing overview bands (P3-02 OD3), a playhead across every lane, and hover to inspect.
- **Vol:** expands a volume-automation sub-lane under the row, with a count of the green lines it would write.
- **Open in editor:** double-click a row (or Enter) to open that difficulty in the editor at the clicked time. An **Overview** button in the editor goes back.

The screen is **read-only for hit objects**. It never places, moves or deletes a hit (osu! RC guardrail, AGENTS.md guardrail 2). Its only file writes are the two existing reviewed flows it calls: Import (the P3-03 Copy review, with backups) and Write volume curves (the P3-05 review, with backups).

**Non-goals:**
- A new font or a new widget kit. Nunito Sans and the shadcn look are explicitly out (owner).
- Vol presets ("Chorus Swell", "Flat 100%", "Verse Dip"). They are not in the owner's spec, only in the mockup. Add them when asked.
- Named song sections ("Intro", "Verse", "Kiai Drop"). The data has no names, so sections are labelled by kind and number ("Kiai 2", "Bookmark 3").
- An "open straight into the editor" preference. Add it if the owner asks.
- Our own star-rating calculator (P3-02 OD1 stands: SR comes from osu!.db only).
- P3-04 S6 "Link Overview & Editor" and "Keep Editor Contents". Both only make sense for a panel above the editor (section 4.3, decision SD5).

## 2. Current state (verified on `ccfbc8b`)

- **No "mapset open, no difficulty open" state exists.** The Start screen is shown when `app.document().is_none() || self.start.home` (`apps/native/src/lib.rs:778`). Every open path (Start pills, Recent, `.osz`, drag-drop, `pick_and_open_map`) calls `Application::request_open(path)` (`crates/dawsu-application/src/app_save_io.rs:998`) with one concrete `.osu`. A new map is detected at `lib.rs:563` (`path != self.rows_for`).
- **The overview domain needs an open document.** It takes the folder from the document path (`crates/dawsu-application/src/mapset_overview.rs:356-377`). The song waveform and audio are decoded only by the open job.
- **Overview data exists** (`crates/dawsu-application/src/mapset_overview.rs`):
  - `DiffSummary` (:42) with `hits: Vec<(f64, u8)>`;
  - `MapsetOverview` (:69) with `rows`, `song: SongLane { red_lines, kiai }` and `stars`;
  - `order_rows` (:125): HS pinned, then SR descending, then unrated by hit count;
  - `sr_tier` (:100) and `rounded_stars` (:93);
  - `request_mapset_overview(visible, songs)` (:318);
  - the open row is rebuilt from memory with a 300 ms debounce (:415).
  - Sections: `mapset_overview/sections.rs` (`section_regions` :34, `Application::overview_sections()` :84). There is no native caller yet.
- **The native panel** (`apps/native/src/mapset_overview.rs`, 585 lines):
  - `show` :201, called inside the editor's central panel;
  - `draw` :284;
  - per-row textures keyed by (path, revision, duration bits, `TEX_W` = 2048 at :19);
  - `rasterize_row` :388 uses the three-band `timeline::overview_colour`;
  - `rasterize_song` :417;
  - `tier_colors` :367.
  - The panel's prefs are `show_mapset_overview` and `mapset_overview_height` (`crates/dawsu-application/src/preferences.rs:116,120`). The View row `mapsetOverview` is at `menus_data.rs:110`, handled at `menus.rs:70,123`. Smoke tests are in `apps/native/src/smoke_tests/mapset_overview.rs` (9 tests).
- **Design system:**
  - `apps/native/src/theme.rs`: `Palette` with accent `#5ac8fa`, `warning` and `cycle` amber `#ffd60a`, and the rest;
  - `volume_colour(v)` :130, a continuous blue to purple to red gradient;
  - Inter body, Inter SemiBold via `semibold()`, Roboto Mono;
  - text 11/13/20 and mono 12; a 56 px transport;
  - `docs/DESIGN.md`: dark slate, 1 px dividers, cyan active, no decorative cards.
- **Transport:** `transport::show(ui, app, state, selection, playback_start)` (`apps/native/src/transport.rs:117`). Playback API: `play_pause` / `seek` / `visual_position_ms` (`crates/dawsu-application/src/app_playback.rs:446,539,23`).
- **Tempo:** `TempoMap::ruler_ticks` / `bar_beat_at` (`crates/dawsu-editor/src/tempo.rs:255,286`). The native grid's `marks()` (`apps/native/src/grid.rs:121`) needs a `Document`, which the anchor provides.
- **Planned but not built:**
  - solo of one difficulty: P3-04 S3a/S3b, `PlaybackTarget`;
  - Import master hitsounds: P3-03 S4 (write path) and S7 (native);
  - the Vol lane and the green-line rasterizer: P3-05 S1a/S1b/S4/S6/S7.
  - `volume_envelope::level_at` (P3-05 S0) and `volume_group` (P3-05 S3) are built.
- **Size caps** (`crates/dawsu-application/tests/architecture.rs`): `apps/native/src/lib.rs` has about 45 lines of room and `start.rs` about 18. `timeline.rs` is frozen, so do not touch it. New files stay ≤ 800 non-test LOC.

## 3. Design

```mermaid
flowchart TD
  O["Any open path: Start pill / Recent / .osz / drop / File › Open"] -->|"request_open(picked .osu) — unchanged"| A["Application opens the anchor difficulty (audio + waveform decode, overview job)"]
  A --> N{"lib.rs: new mapset folder?"}
  N -->|yes| S["screen = Overview"]
  N -->|"no (same-folder switch)"| E["screen unchanged"]
  S --> V["overview_screen::show: header · ruler · Song row · Master row · diff rows · Vol sub-lanes"]
  V -->|"double-click row / Enter / Open in editor"| R["request_open(row path) if not the anchor; screen = Editor; centre clicked ms"]
  V -->|"S"| P["P3-04 set_overview_solo(path)"]
  V -->|"Import from HS"| I["P3-03 Import review (Copy, backups)"]
  V -->|"Vol lane gestures"| C["P3-05 curve edits (undo) → Write volume curves review"]
  Ed["Editor"] -->|"Overview button / View › Overview / shortcut"| S
```

### 3.1 Screen state and entry (decisions SD1-SD3)
- **SD1. The anchor difficulty.** The Overview needs an open document (section 2), so opening a mapset still opens one concrete `.osu`, exactly as today. That `.osu` is the **anchor**: the one the user picked, or the `[Hitsounds]` one that `resolve_dropped_path` already prefers for a dropped folder. The anchor feeds the waveform, audio, tempo and ruler, and its row is outlined. No new "no document" state is built. That would touch every `document()` caller. The anchor is free: the file is never edited by being open.
- **SD2. When the Overview shows.** A native-only `screen: Screen { Overview, Editor }` field (in `overview_screen::State`, not in `Application`).
  - It is set to `Overview` in the one place that already detects a new map (`lib.rs:563`) **when the mapset folder changes**. That covers every open path without touching `start.rs`.
  - A same-folder difficulty switch (from the Overview or the diff strip) leaves it as it is.
  - **Owner, 2026-12-04 (grilling):** a preference `open_mapset_in_overview: bool` (`#[serde(default = "true")]` in `Preferences`, a checkbox in Settings) decides it. On (default): a new mapset lands on the Overview. Off: a new mapset opens straight into the editor; the Overview stays reachable by button, View row and shortcut.
  - The Start screen still wins: `showing_start` is unchanged.
  - The frame order in `lib.rs` becomes Start, else Overview, else Editor. That is about 8 lines, and the screen code lives in `apps/native/src/overview_screen.rs` plus submodules.
- **SD3. Moving between screens.**
  - Overview to Editor: double-click a row, Enter on the selected row, or the "Open in editor" button.
    - If the row is not the anchor, this calls `request_open(path)`. The existing save prompt shows when the anchor is dirty, and the existing busy toast when busy (P3-02 M8 pattern).
    - Then `screen = Editor`, and the clicked time is centred with the P3-02 `pending_centre` logic, applied after the new-map view reset and cleared on cancel or failure.
  - Editor to Overview: an **Overview** button in the editor's top bar, and the View row `mapsetOverview` (relabelled "Overview", a command instead of a check). Plus one free shortcut, chosen in step 0 of SCR-1a against the keymap in `menus_data.rs`.
  - The Overview is hidden in Keysounds mode. Entering Keysounds mode from the Overview goes to the editor.
- **Prefs:** `show_mapset_overview` and `mapset_overview_height` stay in `Preferences` for serde compatibility with saved files. They are no longer read, and each gets a `// unused since P3-02b` comment. The panel, its call site and its View check are removed.

### 3.2 Layout (all `apps/native/src/overview_screen/`)
- **Header (56 px):**
  - `transport::show` as in the editor (play/pause, time, position, BPM);
  - the "Listening to" switcher. Before P3-04 S3a this is a plain label, "All: <anchor>". After it, a combo of the rows that calls `set_overview_solo`;
  - a zoom slider (1× to 8×);
  - a legend: "Read-only: hits can't be placed here", the three OD3 band swatches ("Soft < 45 · 45-74 · Loud 75+") and a kiai swatch.
- **Header column:** 220 px fixed. Rows are 32 px, the Song row 40 px and the ruler 24 px.
- **Ruler:**
  - Bar numbers come from `grid::marks` / `TempoMap` of the anchor. Only Bar marks are drawn, thinned to at least 48 px apart.
  - Section bands come from `overview_sections()`: kiai in `palette().cycle_tint`, bookmark sections as 1 px dividers with "Bookmark n" labels.
  - Click or drag seeks the playhead (`seek`). It never sets the cycle region (P3-04's section double-click arrives in its S5, re-targeted).
- **Song row:** the existing `rasterize_song` texture (waveform, red lines, kiai). Label: "Song".
- **Master row:** the `[Hitsounds]` row (`is_hs`), always first, with a 3 px `palette().warning` left border and a "Master" badge in `semibold()`. Its header shows "Hitsounds", the mapper, the hit count and `S`. It shows no Import button.
- **Difficulty rows:**
  - The SR badge uses the existing `tier_colors`, so osu!'s tier colours stay, and shows "–" when unrated.
  - Then the name (`semibold`), "Mapper: <creator>" in secondary text, and the hit count.
  - Buttons on the right: `S` (toggle), **Import from HS**, and **Vol** (a chevron toggle).
  - Problem rows (unsupported mode, unreadable) show the reason in muted text, with every button disabled and a reason on hover.
  - Single-click selects a row, with an accent outline. Up and Down move the selection.
- **Lanes:**
  - Each row is still **one textured quad**: the P3-02 per-row texture with the colour changed (SD4).
  - Zoom shows a UV sub-rectangle of the same texture. `TEX_W` rises from 2048 to 4096 so 8× zoom still has about 512 texture columns on screen. At 32 px rows that is 4096×32×4 = 512 KB per row, so a 12-row mapset holds about 6 MB.
  - Horizontal scroll: the wheel with Shift, or drag on the ruler with the middle button. The view follows the playhead while playing, unless the user scrolled in the last 2 s.
- **Playhead:** a 1 px `palette().playhead` line across the ruler and every lane.
- **Hover inspect:** over a lane, the nearest hit within 6 px (by `partition_point` on that row's sorted `hits`) shows a tooltip: time (`transport::clock`), volume %, and "Double-click to open at this time". On the ruler it shows bar:beat.
- **Vol sub-lane:** 64 px under the row when its `Vol` is open (section 4.3, P3-05 S6 re-targeted). It shows a badge with "N green lines". The count comes from P3-05's rasterizer dry run once S1b is merged; before that, the badge is hidden.
- **Info strip (bottom, 28 px):** for the selected row it shows the hit count, average volume, and the volume at the playhead (`level_at` when the row has a curve, else the green-line volume at the playhead from the row's summary). "HS coverage" joins when P3-03 S3 publishes it.
- **Empty and loading states:**
  - While the overview job runs and no rows exist yet, the screen shows "Reading difficulties…" with a spinner.
  - A mapset with one difficulty shows its row and the Song row.
  - Rows without SR show "–" and sort by hit count (P3-02 OD1).

### 3.3 Colour (decision SD4)
- **SD4.** Diamonds keep P3-02 **OD3**: the existing overview colours `timeline::overview_colour` (blue under 45, purple 45-74, pink 75 and up), so one volume has one colour across the app. `rasterize_row` is unchanged.
  - The header legend shows those three bands ("Soft < 45 · 45-74 · Loud 75+") plus the kiai swatch.

### 3.4 Why this shape
- The anchor approach reuses every built piece (audio, waveform, the overview job, the save prompt and busy guard) and changes no domain contract.
- One quad per row is kept, so the manifesto's "8 textured quads for 8 difficulties" and the existing quad test still hold, with zoom done by UV.
- The new code lives in a new native module tree, so `lib.rs` and `start.rs`, which are near their caps, get only a few lines.

## 4. Tasks

Every slice is one branch and one PR, built test-first. Step 0 of each: run `cargo test -p dawsu-application --test architecture` and record the room in touched files. Each runs its targeted tests during TDD, then `node tools/verify-handoff.mjs --auto` once before handoff.

### 4.1 New slices (P3-02b)

**SCR-1a: the Overview screen shell, entry and exit, and panel removal (`dawsu-native`), K, about 110 min.** Replaces R-P3-02-S3.
- Add `apps/native/src/overview_screen.rs` (`State`, `Screen`, `show`, `Ask`) and move the textures and rasterizers out of `mapset_overview.rs` into `overview_screen/rows.rs`. `mapset_overview.rs` (the panel) is deleted.
- `lib.rs`: frame order (SD2), the `screen = Overview` set on folder change, the "Overview" top-bar button, and the `Ask` handling (open with centre, seek). About 15 lines; shrink elsewhere if step 0 shows less room.
- Menus: `mapsetOverview` becomes the "Overview" command, plus the shortcut. Prefs comments as in 3.1.
- Preference `open_mapset_in_overview` (SD2, default on) in `crates/dawsu-application/src/preferences.rs` plus its Settings checkbox; tests: an old prefs file without the field loads as on, and with it off a new mapset opens in the editor.
- The layout as in 3.2 **without** zoom, ruler sections, `S`, Import, Vol and the info strip. It has the Song row, the Master row and the diff rows with the existing colours, the playhead, selection, double-click and Enter to open.
- Tests (red first; the P3-02 smoke tests move to `smoke_tests/overview_screen.rs` with the same assertions, never weakened):
  - `opening_a_mapset_shows_the_overview_screen`
  - `same_folder_diff_switch_keeps_the_editor`
  - `start_screen_wins_over_overview`
  - `double_click_row_opens_it_in_editor_and_centres_time`
  - `enter_opens_selected_row`
  - `double_click_anchor_row_opens_editor_without_reopen`
  - `dirty_anchor_shows_save_prompt_and_cancel_stays_on_overview`
  - `busy_open_shows_toast_and_stays`
  - `overview_button_returns_from_editor`
  - `overview_hidden_in_keysounds_mode`
  - `overview_never_edits` (`.osu` bytes and the undo history are unchanged after every click on the screen)
  - moved and kept: `lists_every_diff_in_order`, `textures_upload_once_per_change`, `draw_is_one_quad_per_row`, `orders_rows_by_osu_db_stars_after_the_start_screen`, `leaves_room_at_1024x640` (the screen fits 1024×640 with 4 rows visible and the rest scrolling)
  - deleted with the panel, as their behaviour no longer exists: `is_shown_by_default_and_hides_from_view_menu`, `choice_and_height_survive_a_restart`, `says_when_it_needs_more_room`. Each deletion is listed in the PR with its reason.
- Acceptance:
  1. Opening any mapset shows the Overview screen first.
  2. Double-click on a row opens that difficulty in the editor at the clicked time, and the Overview button comes back.
  3. No click on the screen changes a file.

**SCR-1b: ruler, colours, zoom, hover and info strip (`dawsu-native`), K, about 110 min.** Needs SCR-1a.
- The ruler (bars and sections), the SD4 colours, the master row styling, the header legend, zoom with UV and `TEX_W` 4096, horizontal scroll and follow, hover inspect, and the info strip without HS coverage.
- Tests:
  - `legend_bands_match_overview_colour` (legend swatches at 20/60/100 equal `timeline::overview_colour`; the row colours stay covered by the existing `rasterize_row` tests)
  - `zoom_draws_uv_subrect_still_one_quad_per_row`
  - `zoom_8x_keeps_hits_within_2px_of_their_time`
  - `ruler_bar_labels_never_overlap_at_any_zoom`
  - `ruler_click_seeks_without_editing`
  - `kiai_band_spans_kiai_section`
  - `hover_shows_nearest_hit_time_and_volume`
  - `info_strip_shows_selected_row_stats`
  - `follow_keeps_playhead_visible_unless_user_scrolled`
  - `master_row_has_amber_border_and_badge`
  - `unrated_row_shows_dash_and_sorts_by_hits`
- Acceptance:
  1. At 8× zoom a hit's diamond stays within 2 px of its time.
  2. The rows still draw as one quad each.
  3. Hover names the hit's time and volume.

**SCR-2: Import from HS button (`dawsu-native`), K, about 60 min.** Needs SCR-1a and P3-03 S4 (closed master and the Import write path). It replaces the row-entry part of P3-03 S7; S7 keeps the findings list and markers.
- Import from HS on a non-master row starts P3-03's Import review with that row ticked. Nothing is written before the user applies the review, and backups come first (P3-03 §3.4).
- The button is disabled with a reason when there is no `[Hitsounds]` row, or on a problem row.
- Tests:
  - `import_from_hs_opens_review_with_that_row_ticked`
  - `import_without_master_is_disabled_with_reason`
  - `import_cancel_writes_nothing`

### 4.2 Queue changes
- **R-P3-02-S3** (panel clicks): **cancelled**, replaced by SCR-1a. The plan note says "superseded by P3-02b SCR-1a".
- **R-P3-02-CHROME-CACHE** stays as is. It owns `smoke_tests/mapset_overview.rs`, so it runs **before** SCR-1a moves that file. SCR-1a `depends_on` it.

### 4.3 Re-targeted slices of other plans
- **P3-04 S3a / S3b** (domain): unchanged, except the "overview hidden" signal now means "the Overview screen is not showing". Leaving the Overview clears the solo (S3b `hiding_overview_clears_solo`, same test name, new trigger).
- **P3-04 S5** (`S`, "Listening to", sections): drawn on the Overview screen: `S` in row headers, the switcher in the header, section bands on the ruler. A section click scrolls the Overview, and a double-click sets the cycle to the section. It depends on SCR-1b instead of R-P3-02-S3.
- **P3-04 S6** (Link and Pin): **cancelled (SD5).** Link lined the panel up under the editor, which no longer exists. Keep Editor Contents is covered by the Overview screen, which never changes the editor's difficulty until a row is opened.
- **P3-05 S6** (Vol lane): the sub-lane is drawn under Overview rows, with the gestures and undo as in P3-05 §3.7 and the "N green lines" badge. It depends on SCR-1b instead of R-P3-02-S3.
- **P3-05 S7** (Group header and Write button): placed in the Overview header, depending on P3-05 S6.
- **P3-03 S6** (badges, markers, findings list): the badges and markers go on Overview rows, and HS coverage joins the info strip. It depends on SCR-1b instead of P3-02's native slices.

### 4.4 Order
1. R-P3-02-CHROME-CACHE
2. SCR-1a
3. SCR-1b
4. In any order as their domain slices land: P3-04 S5, P3-05 S6 → S7, P3-03 S6, SCR-2

Estimate for the new work: SCR-1a 110 + SCR-1b 110 + SCR-2 60 min, about 4.7 h plus reviews.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | The screen switch misses an open path, so a mapset opens straight into the editor | Set `screen` on the folder change at the single new-map point (`lib.rs:563`), not per open path | `opening_a_mapset_shows_the_overview_screen` for Start pill, Recent, drop and `.osz` |
| R2 | Opening another row while the anchor is dirty loses edits | Reuse `request_open`, which brings up the save prompt; stay on the Overview on cancel | `dirty_anchor_shows_save_prompt_and_cancel_stays_on_overview` |
| R3 | Removing the panel weakens tests | Move the tests with the same assertions; list each deleted test with the removed behaviour in the PR | review checklist; `draw_is_one_quad_per_row` kept |
| R4 | `TEX_W` 4096 costs memory and upload time | 512 KB per row and uploads only on change (P3-02 M2); measure in the manual F12 check | `textures_upload_once_per_change`; manual F12 |
| R5 | A 4096 texture minified to about 1000 px aliases | Linear filtering, plus diamonds at least 3 columns wide; manual high-DPI check | manual check at 1× and 8× |
| R6 | `lib.rs` goes over its cap | Step 0 measures; the `Ask` match moves into `overview_screen::apply` if needed | architecture test |
| R7 | Follow on the Overview fights the user's scrolling | The 2 s user-scroll hold-off | `follow_keeps_playhead_visible_unless_user_scrolled` |
| R8 | P3-04 and P3-05 slices were written against the panel | Their missions are edited before they start (section 4.3), and step 0 of each reads this plan | the missions' text, checked at queue time |
| R9 | The anchor's red lines and kiai differ from another difficulty's | Accepted, as in P3-02 assumption 7.4; P3-03 diagnostics report it | — |

## 6. Decisions (orchestrator, under the owner's delegation and advance approval; the owner can overturn any)

| # | Decision |
|---|---|
| SD1 | Anchor difficulty instead of a new "no document" state |
| SD2 | A native-only `screen` state, set on folder change; owner: preference `open_mapset_in_overview` (default on) can skip it |
| SD3 | Double-click, Enter or button to open; Overview button, View row and a shortcut to go back; hidden in Keysounds mode (owner confirmed) |
| SD4 | Diamonds keep P3-02 OD3 (the three `overview_colour` bands); no new gradient |
| SD5 | P3-04 S6 (Link and Pin) cancelled (owner confirmed); R-P3-02-S3 cancelled and replaced by SCR-1a |
| SD6 | No Vol presets and no section names for now (the "open straight into the editor" preference moved into SD2 by owner answer) |

## 7. Open assumptions
1. A free shortcut exists for "Overview". If not, the button and the View row are enough, and SCR-1a says so.
2. `transport::show` can be drawn outside the editor's top bar unchanged. If it assumes editor state, SCR-1a draws a slim copy (play/pause, clock, BPM) from the same `Application` calls.
3. `grid::marks` gives correct bar numbers for the anchor at whole-song zoom. If the thinning is not enough, the ruler uses `TempoMap::ruler_ticks` directly.
4. The overview job finishes in under about 1 s for a 12-difficulty mapset. If not, rows appear as they arrive (they already do), and the spinner shows until the first row.

## 8. Revision 1 (plan review 2026-12-04, Changes requested; supersedes sections 3-5 where they differ)
Owner grilling round 2 (2026-12-04) confirmed: zoom 1x-8x, ruler click seeks only, follow pauses 2 s after a manual scroll, hover shows time, volume % and the double-click hint.
Each Critical and Major finding was checked against `5ced885` code before folding.

### 8.1 Critical
- **C1 / SD7. Input isolation on the Overview.** `keys_free` (`apps/native/src/lib.rs:641`) has no screen check, and plain Up/Down are `navUp`/`navDown` ("Move selected hits to the lane above/below", `crates/dawsu-application/src/commands.rs:364-378`), so Up on the Overview would move hits in the hidden anchor. Audio drops (`lib.rs:554`) are gated only on `!start.home`.
  - `keys_free`, `pending_audio_drop`, quasimode tool keys, tap-record, the lane menu and palette/menu editing commands are all off when `screen != Editor`.
  - The Overview has its own key path, modelled on the Start-screen whitelist: Space (play), Enter (open), Up/Down (row selection, consumed before the keymap), the Overview shortcut, Save, Open and Help.
  - `menus::Rules` gets `overview: bool` that disables the Edit-menu mutators. Ctrl+Z on the Overview does nothing until P3-05 S6 routes it to curve undo.
  - Tests (SCR-1a): `overview_keys_never_edit` (Up, Down, Delete, Ctrl+V, Ctrl+Z, 1-4, A-L with a live selection; `.osu` bytes, `history.version()` and selected hits unchanged), `overview_audio_drop_is_ignored`, `overview_edit_menu_disabled`.

### 8.2 Major
- **M1. Entry trigger.** `screen = Overview` when a new document lands (path change or `document_generation` change) and either the normalised folder changed (`strip_unc_prefix`, case-folded on Windows) or the open came from Start, a drop, `.osz`, an osu! link or File > Open (a native `open_origin`). Same-folder switches from the Overview or the diff strip, and Revert, keep the screen. The SD2 preference (`open_mapset_in_overview` off) skips all of this. Tests: `reopening_same_mapset_from_start_shows_overview`, `osu_link_open_shows_overview`, `revert_keeps_editor`.
- **M2. Open sequencing.** `pending_centre` does not exist (only `follow_ui.rs:14 pending_centre_snap`). SCR-1a adds a native `PendingOpen { path, ms }`:
  - set on double-click/Enter/button, then `request_open`; if that returns busy with nothing queued (`app_save_io.rs:999-1001`), show the busy toast and clear;
  - when `document().path == path` after the new-map reset: `screen = Editor`, centre `ms`, clear;
  - clear without switching on prompt cancel (no pending open, document unchanged), on error, or when another path opens.
  - Unreadable rows never open (tooltip says why). Unsupported-mode rows open like today's diff strip does.
  - Tests: `open_failure_stays_on_overview`, `cancelled_prompt_drops_pending_open`, the existing busy test.
- **M3. Job visibility.** `lib.rs` calls `request_mapset_overview(screen == Overview && !keys_mode && !showing_start, songs)` exactly once per frame on every path, because only the deleted panel ever passed `false`. Test: `editor_screen_runs_no_overview_job`.
- **M4. P3-03 findings vs. hidden gating.** P3-03's integrity check runs only while the overview is visible, but its S7 markers live in the editor. Decision SD8 needed before P3-03 S6/S7 are queued (owner question in the grilling round).
- **M5. Frame layout and the transport.** The top bar already draws `transport::show` (`lib.rs:818-821`) whenever Start is not showing; a second copy would clash on egui ids and typing state.
  - Keep the top-bar transport and map chip. The Overview header holds only the "Listening to" switcher, zoom and legend.
  - Overview frame = top bar, then the Overview central panel **instead of** ribbon, status bar, workspace zones and the editor central panel. Panel toggles in `header::right` are hidden on the Overview.
  - Step 0 of SCR-1a: extract the editor body from `lib.rs` into `editor_screen.rs` (net shrink) and record the architecture-test headroom.
- **M6. Smoke harness.** `open_copied_map` (`smoke_tests/mod.rs`) is used by 26 smoke files that drive the editor. It ends with `screen = Editor` (today's behaviour); a new `open_copied_map_to_overview` serves the Overview tests, and `opening_a_mapset_shows_the_overview_screen` covers the real default. The PR states that no existing assertion changed.
  - SCR-1a is split: **SCR-1a** (shell, SD7 input isolation, entry/exit, PendingOpen, prefs, about 120 min) and **SCR-1a2** (panel removal, test moves, about 60 min; needs SCR-1a).
- **M7. Zoom detail.** UV zoom alone adds no detail at 8x and blurs dense streams. At zoom > 2x, keep the one textured quad and overdraw the visible hits as shapes, found with `partition_point`. The invariant becomes "one textured quad per row, plus visible-hit shapes above 2x". `TEX_W = min(4096, max_texture_side)`. The zoom test runs at a fixed 1024 px lane and compares column centres.

### 8.3 Minor
- m1: "volume at playhead" in the info strip is the last hit's volume before the playhead (`DiffSummary` has only `hits`).
- m2: `leaves_room_for_lanes_at_1024x640` and `lists_every_diff_in_order` are **replaced** (their editor-under-panel assertions no longer apply), each with its reason in the PR; nothing is weakened.
- m3: kiai uses the Song texture's kiai colour, not `cycle_tint` (which P3-04 S5's cycle region uses).
- m4: only one Master row: P3-03's resolved master, else the first `is_hs`; other HS rows draw normally.
- m5: `show_mapset_overview` / `mapset_overview_height` are removed (`Preferences` is `#[serde(default)]` without `deny_unknown_fields`); a test loads an old prefs file with both keys.
- m6: `grid::marks` takes `&Spec`, built from the anchor's `TempoMap`.
- m8: opening mapset B from Start while A is open shows the Overview loading state, not A's editor, until B lands.

### 8.4 Added risks
- R10 keyboard or drop edits on a hidden anchor: `overview_keys_never_edit`.
- R11 sticky job flag: `editor_screen_runs_no_overview_job`.
- R12 harness breakage: unchanged pass count of the 26 editor smoke files.
- Unchecked: modal dialogs (Copy, prompts) over the Overview central panel (SCR-2 step 0 checks the Copy dialog); job time for 12 difficulties; LINEAR aliasing at 1x on high-DPI (manual check).

### 8.5 Owner grilling round 3 (2026-12-04)
- **SD8 (M4):** the P3-03 integrity findings list and per-hit markers live only on the Overview rows; the editor shows none, and the check runs only while the Overview shows. P3-03 S6/S7 missions are re-targeted to the Overview before they are queued.
- Up/Down select rows on the Overview and move hits in the editor (per-screen meaning, confirmed).
- Unsupported-mode rows open in the editor like the diff strip does today; only unreadable rows refuse.
- Ctrl+Z on the Overview does nothing until P3-05 S6 routes it to curve undo.
