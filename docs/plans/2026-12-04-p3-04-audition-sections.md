# P3-04: Exclusive single-difficulty playback, clickable section regions, Link and Pin (plan)

Status: **decided 2026-12-04; /plan-review Changes requested, fixes folded in as section 8 (Revision 1). The owner settled OD1-OD8 as recommended (logged in vault `DECISIONS.md`).** S1, S2 and S4 are done. The a1a8bc7 snapshot dropped two pieces of wiring:
- S2's `mod cue_schedule;`: the builder is inline in `app_playback.rs` again.
- S4's `sections.rs`, which is reached through the unwired `mapset_overview` module.

S3a, S3b and S5 are queued. S6 was cancelled (P3-02b SD5). Plan entry PL-P3-04. **Section 8 supersedes sections 2-5 and 7 where they differ.**
Date: 2026-12-04. Baseline: drafted on `main` @ `9af1593`; Revision 1 checked on `main` @ `4254bb0`. Ledger: `roadmap-tasks.json` P3-04 (crates `dawsu-audio`, `dawsu-application`, `dawsu-native`; verify `cargo nextest run -p dawsu-audio -p dawsu-application -p dawsu-native`; no acceptance criteria there yet, so this plan supplies them).
Spec source: vault `research/dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code Edition).md` §8 FEAT-04:
- read-only guard and section regions (L397);
- Link Overview & Editor and Keep Editor Contents (L400);
- Exclusive Single-Diff Audition Policy (L408-412);
- reference types (L413-438).

Builds on P3-02 (`docs/plans/2026-12-04-p3-02-mapset-overview.md`; §6 OD1-OD4 and §8 Revision 1 supersede its earlier sections) and sits beside P3-03 (`docs/plans/2026-12-04-p3-03-cross-diff-integrity.md` §8).

## 1. Goal and non-goals

**Goal.** Four small additions to the P3-02 Mapset overview:

1. **One difficulty is heard at a time.** Each difficulty row gets an `S` (solo) button. Playback plays exactly one difficulty's hitsounds: the soloed one, or otherwise the default target (OD1). It never mixes two difficulties. When the heard difficulty is not the one open in the editor, the panel says so ("Listening to: Insane").
2. **Clickable section regions on the Song row.** Bookmarks and kiai boundaries cut the song into sections. A click on a section scrolls the editor to it (OD3). A double-click sets the Cycle region (L/R locators, cycle on) to that section.
3. **Link Overview & Editor** (toggle in the panel header). When on, the overview shows the editor's time range at the editor's zoom instead of the whole song, so each difficulty row lines up under the editor's lanes (OD4, OD5).
4. **Keep Editor Contents** (pin toggle in the panel header). When on, no overview gesture replaces the difficulty in the editor (OD6).

**Product guardrails (AGENTS.md guardrails 2 and 3).**
- Every feature here is listening, viewing or navigation. Nothing places, moves, deletes or changes a hit.
- Reading a difficulty to listen to it is read-only (section 2.3).
- Setting the Cycle region changes only the session state that the existing ruler gestures change. It never touches a `.osu` (section 2.4).

**Non-goals:**
- An audio-thread "audition state machine" in `dawsu-audio`. The engine already holds exactly one cue schedule, so exclusivity holds by construction (section 2.1). The `dawsu-audio` work shrinks to regression tests that pin this.
- Mixing or crossfading two difficulties, A/B auto-switching, and per-difficulty volume faders.
- `Vol` automation lanes, Group editing `G` and green-line rasterising: **P3-05**.
- Badges, markers, the master picker and Import Master HS: **P3-03**.
- Section boundaries from red lines, BPM labels or time signatures (OD8 keeps bookmarks and kiai only).
- Changing P3-02's click rules on difficulty rows: a single click highlights, a double-click opens (P3-02 OD4).

## 2. Current state (verified 2026-12-04 on `9af1593`)

### 2.1 The audio engine plays one cue list
- `AudioEngine::load` / `load_at_speed(song, cues, speed)` build one `Schedule` and send it as `Command::Load` (`crates/dawsu-audio/src/lib.rs:2058-2076`).
- The audio thread swaps the new schedule in whole: song, cues, active cue list, index and speed (`Schedule::swap_into`, `lib.rs:1524-1541`, called at `:2421-2427`). It sets `indexed = false`.
- The next rendered block rebuilds `active_cues` only from the **new** cue list at the current position (`lib.rs:1175-1193`). Voices of cues from the old list stop at the swap.
- **Consequence:** two difficulties can only be heard together if the application puts both into one cue list. Exclusivity is an application rule.
- Test hooks already exist:
  - `RtBenchHarness` with `prepare_load`, `push_prepared_load` and `fill` (`lib.rs:2614-2707`);
  - a no-allocation reload test (`crates/dawsu-audio/tests/rt_no_alloc.rs:110-124`);
  - offline `Mixer` tests (`crates/dawsu-audio/tests/mixer.rs`).
- `dawsu-audio/src/lib.rs` is a legacy file with a ratchet ceiling of 2758 + 25 (`crates/dawsu-application/tests/architecture.rs:51`). P3-04 adds no lines to it.

### 2.2 The application builds cues from the open document only
- `sync_audio` calls `scheduled_audio_and_midi(d)` for the open `Document` and loads the result (`crates/dawsu-application/src/app_playback.rs:831-851`).
- It runs when the open document's history or listen version changes (`app_save_io.rs:1952-1959`).
- `scheduled_audio_and_midi` (`app_playback.rs:761-830`) applies, in order:
  - the transport rules: song solo, hitsound solo and keysounds (`transport_cue_visibility`, `keysound_ops.rs:28-34`);
  - per-hit listen mutes (`composer.listen_muted`, `app_playback.rs:771-783`);
  - lane mute and solo by `SampleIdentity` (`:784-786`);
  - drum VST routing to MIDI cues (`:787-809`);
  - then `cue_list_filtered` (`crates/dawsu-hitsounding/src/cues.rs:16-40`), with clips from `self.samples` and per-lane gain and mixer strip.
- **There is one other place that loads cues:** the Export target preview. `listen_export_target` builds cues from the export preview and calls `load_at_speed` itself (`crates/dawsu-application/src/export.rs:376-437`). `stop_export_listen` restores the open difficulty's cues through `sync_audio` (`:440-445`). No flag records that an export preview is playing. Every other caller goes through `sync_audio` (checked with `grep -rn "load_at_speed\|scheduled_audio_and_midi" crates/dawsu-application/src`). Tests call `scheduled_audio_and_midi` directly in `src/tests/drum_vst_routing.rs:68,88,97,259`.
- `self.samples` (`lib.rs:374`) holds decoded clips for the **open** document's lanes only:
  - they are decoded at open, in parallel, from `sample_path` (`app_save_io.rs:2998-3080`; `sample_path` at `lib.rs:1233-1258`);
  - the whole map is replaced when another difficulty opens (`app_save_io.rs:1588`).
- `app_playback.rs` is 852 lines with a legacy ceiling of 835 + 25 (`architecture.rs:32`), so it has about 10 lines left. It must not grow.
- **Naming clash:** "audition" already means the one-shot lane preview (`Application::audition`, `app_playback.rs:584-601`; `preferences.audition`, `app_save_io.rs:1965`). "Listen" already means the engine's Listen clip (`lib.rs:2121`) and `listen_muted`. The manifesto's `AuditionTarget` is therefore named **`PlaybackTarget`** in code, and the UI says "Listening to".

### 2.3 Reading a difficulty that is not open
- `Document::read_matching(path, None)` is read-only (`crates/dawsu-application/src/document.rs:80-171`). It runs canonicalize, `fs::read`, `list_folder` and `decompile`, and gives `composer.hitsounds()` and `bookmarks`. It writes nothing and creates no `Presence`.
- It does **not** restore what `app_save_io::load` adds from the project: pending samples, editable gains, loose hits and left-out moments. P3-03 §8.1 M3 lists these. A closed difficulty read this way can sound slightly different from the same difficulty when opened (OD2).
- Worker pattern with cancel, generation and `mpsc`: `spawn_song_decode` (`app_playback.rs:151-203`).

### 2.4 Cycle region
- State: `Application.locator_left`, `locator_right` and `cycle` (`lib.rs:453-455`).
- `set_locators(left, right, cycle)` (`lib.rs:1061-1066`) calls `cycle_changed`, which sends the range to the engine and bumps `view_revision` (`app_playback.rs:567-576`).
- Ruler gestures go through `RulerGesture::apply` (`crates/dawsu-application/src/presentation.rs:376-421`). It returns early when busy or when no document is open (`:393`), and refuses spans under `MIN_CYCLE_MS` = 10 ms (`:370`, `:418`). Right-to-left gives a skip range.
- Locators are saved in the **project session settings** (`session_settings`, `app_save_io.rs:342-360`; written by `write_session`, `:422-433`), never in the `.osu`.

### 2.5 Section inputs
- Bookmarks: `Document::bookmarks()` (`crates/dawsu-application/src/bookmarks.rs:15`), imported from `[Editor] Bookmarks` (`:6-12`).
- Kiai: `kiai_intervals(points, song_end_ms)` (`crates/dawsu-application/src/mapset_overview.rs:156`, merged in P3-02 S1a). `SongLane { red_lines, kiai }` (`mapset_overview.rs:50-54`) is filled by P3-02's job (S1b, not merged).
- Song length: `duration_ms()` falls back to the document length (last hit + 2000 ms) until the song decodes (`app_playback.rs:36-46`), so section ends can move once after open.

### 2.6 What P3-02 and P3-03 provide (from their plans; only S1a is in code)
- **P3-02 S1a (merged):** `DiffSummary { path, version, status, is_hs, hits, stamp, revision, source, stale, .. }`, `RowStatus`, `order_rows`, `kiai_intervals` (`mapset_overview.rs:13-156`). `crates/dawsu-application/src/lib.rs:61` declares `pub mod mapset_overview;`.
- **P3-02 S1b (in flight):** the worker job and the overview state, stored in `AsyncJobsState` (P3-02 §8.1 M1). It provides:
  - `overview_generation`, which bumps only when the folder changes;
  - `rerun_requested`, the open row built from memory, hidden-panel gating and the `mapset_overview()` accessor.
- **P3-02 S2:** native `apps/native/src/mapset_overview.rs` with `show(ui, app, view, state) -> Option<Ask>`. It also provides:
  - the header column on `timeline::header_width`;
  - one texture per row (2048 × 24, whole song) and the baked Song-row texture (§8.1 M7);
  - `Preferences.show_mapset_overview` and `mapset_overview_height`;
  - the quad-count test.
- **P3-02 S3:** `Ask::Seek(ms)` (view only), `Ask::Open(path, ms)` with `pending_centre`, `follow.suspend_if_playing` on Seek, the busy toast and highlight-then-double-click, plus the `overview_never_edits` and `overview_click_on_song_row_moves_view_not_playhead` tests.
- **P3-03:** `pick_master` (S3) and the native `mapset_integrity` submodule (S6), which adds a badge, an Import button and a master picker to the same row header. P3-03 S7 adds `PendingImport`.

### 2.7 Native frame order and size limits
- Editor frame (`apps/native/src/lib.rs:1050-1097`):
  1. `strip::show` (`:1056`);
  2. P3-02's panel is inserted here;
  3. Follow's `sync_and_scroll` (`:1077-1081`);
  4. `prev_start_ms` capture (`:1082`);
  5. `set_keysounds_playback(self.keys_mode)` (`:1090`);
  6. `timeline::show` (`:1095`);
  7. Follow is suspended when the view moved (`:1096-1097`).
- Time mapping: `timeline::View { start_ms, ms_per_px }` with `x_of` and `ms_of` (`apps/native/src/timeline.rs:13-15`, `:104-109`). Follow's jump keeps 10 % lead (`follow_ui.rs:66-67`); `suspend_if_playing` is at `follow_ui.rs:75`.
- Caps (`architecture.rs:16-17` and list):
  - `apps/native/src/lib.rs` 1435 + 25: P3-04 adds **0** lines;
  - `apps/native/src/timeline.rs` 1950: **untouched**;
  - `crates/dawsu-application/src/lib.rs` 1199 + 25, at its ceiling per P3-03 §8.1: **0** lines;
  - `app_playback.rs` 835 + 25: shrinks in S2;
  - `async_jobs.rs` 862 + 25: **0** lines.
- Colours (vault `design/ui-spec.md:9,13`): Cycle amber `#ffd60a`, bookmark cyan.

## 3. Design

```mermaid
flowchart TD
  subgraph native["dawsu-native: P3-02 mapset_overview.rs + new submodules"]
    S["S button on a row"] -->|"set_overview_solo(path)"| A
    SEC["Song row: section click / double-click"] -->|"click: view align (OD3)"| V["timeline::View start_ms"]
    SEC -->|"double-click: set_cycle_to_section"| A
    LINK["Link toggle"] -->|"x-mapping = editor View"| DRAW["row drawing: texture (whole song) or visible diamonds (linked)"]
    PIN["Pin toggle"] -->|"gate Ask::Open"| OPEN["request_open / pending_centre (P3-02)"]
    LBL["'Listening to: X' label"]
  end
  subgraph app["dawsu-application"]
    A["Application API (mapset_overview/playback_target.rs)"] --> R["resolve_target(rows, open, solo, keys_mode) -> PlaybackTarget"]
    A -->|"target is a closed diff"| J["listen job (worker): read_matching + decode missing clips"]
    J -->|"poll: ready"| C["ClosedDiffCues cache (one diff)"]
    R --> B["app_playback/cue_schedule.rs: build_cues(hits, listen_mutes, clip lookup)"]
    C --> B
    B --> SY["sync_audio: load_at_speed(song, cues)"]
    A2["mapset_overview/sections.rs: section_regions(bookmarks, kiai, duration)"]
  end
  subgraph audio["dawsu-audio (unchanged code)"]
    SY --> L["Command::Load: swap one Schedule; old voices stop"]
  end
  A --> LBL
  A2 --> SEC
```

### 3.1 Playback target (`crates/dawsu-application/src/mapset_overview/playback_target.rs`, new, about 300 LOC)
- Declared as `mod playback_target;` in `mapset_overview.rs`, using the same non-`mod.rs` layout P3-03 uses for `mapset_overview/integrity.rs`.
- **Type:** `pub enum PlaybackTarget { Open, Soloed(PathBuf) }`. Under OD1-B it also has `Master(PathBuf)` and `HighestRated(PathBuf)`. Rows are keyed by path, as in P3-02; the manifesto's `DifficultyId(String)` is not added.
- **Resolver** (pure): `resolve_target(rows: &[DiffSummary], open: &Path, solo: Option<&Path>, keys_mode: bool, overview_visible: bool) -> PlaybackTarget`.
  - `keys_mode` gives `Open`. The overview is hidden in Keysounds mode (P3-02 §8.2 item 1), and keysound cues come from the open document (`keysound_ops.rs:28-34`).
  - A hidden overview gives `Open`, and `set_overview_visible(false)` (the `visible` flag native already passes, P3-02 §8.2 item 6) **clears** the solo. The "Listening to" label lives in the panel, so a solo must never stay active while the panel is hidden. This follows P3-03's rule that clears `PendingImport` on hide.
  - A solo path that is a `Ready` row gives `Soloed(path)`.
  - A solo path that is missing from the rows or not `Ready` gives `Open`. The solo is cleared and the status says "Insane can't be played: <reason>".
  - Otherwise the result is `Open` (OD1-A). Under OD1-B: `Master` from P3-03's `pick_master` if its result is `Auto` or picked, else `HighestRated` (the first `Ready`, non-`is_hs` row in `order_rows` order: rated by star rating, then unrated by hit count, not object count), else `Open`.
  - Paths are compared through the normaliser P3-02 uses for `pending_centre`: `\\?\` stripped, case-insensitive on Windows.
- **State** (one field inside P3-02's overview state struct in `AsyncJobsState`, never in `lib.rs`):
  `PlaybackState { solo: Option<PathBuf>, closed: Option<ClosedDiffCues>, job: Option<Receiver<..>>, job_generation: u64, cancel: Arc<AtomicBool> }`.
  - `ClosedDiffCues { path, stamp, hitsounds: Hitsounds, clips: HashMap<SampleIdentity, Arc<AudioClip>>, warnings }` holds **one** difficulty at most.
- **Application API** (an `impl Application` block in this file):
  - `overview_solo() -> Option<&Path>`;
  - `set_overview_solo(Option<PathBuf>)`: toggles, bumps `view_revision`, starts the listen job if needed, then calls `sync_audio`;
  - `playback_target() -> PlaybackTarget`;
  - `listening_to() -> Option<ListeningTo { path, version, loading }>`, which is `None` when the heard difficulty is the open one.
- **Listen job** (worker thread, `spawn_song_decode` pattern):
  1. Take a stamp with live `fs::metadata` (never `DirEntry::metadata`).
  2. Run `Document::read_matching(path, None)` (OD2-A), or P3-03 S4's read-only loader under OD2-B.
  3. Build a **self-contained** clip map holding every `plays_as()` identity this difficulty plays:
     - an identity found in a snapshot of the open clips (an `Arc` clone of the map taken when the job starts) is reused as an `Arc` clone;
     - every other identity is resolved with `sample_path` against the open document's `pending` and the defaults folder, then decoded with `decode_with_cancel`.

     The map must not depend on `self.samples` later, because `self.samples` is replaced on every open (`app_save_io.rs:1588`) and the cue builder skips a cue with no clip.
  4. Return `ClosedDiffCues`.
  - It never writes `self.samples` and never sets `busy`.
  - Cancel flag, generation check and a drop guard on the in-flight state (AGENTS.md "Workers, cleanup & NTFS").
  - A new solo cancels the old job.
- **While loading:** the previous target keeps playing, unchanged, until the new cues are ready. The swap then happens in one `load_at_speed`, so two difficulties never overlap. The label says "Loading Insane…".
- **Freshness:** on each overview publish (P3-02 S1b), if the soloed row's `stamp` differs from `closed.stamp`, the job re-runs; the old cues play until then. If the row disappears or stops being `Ready`, the solo clears to `Open`. A folder change (`overview_generation` bump) clears the solo and drops `closed`.
- **Soloed path == open path:** cues come from the open document in memory, so unsaved edits are heard. `closed` is not used.
- **Opening another difficulty of the same folder while one is soloed** keeps the solo. The closed cues stay complete because their clip map is self-contained (step 3). If the newly opened difficulty is the soloed one, cues switch to memory.
- **Export target preview** (`export.rs:376-437`) loads its own cues outside `sync_audio`. A solo change or a finished listen job during that preview must not replace it. `playback_cues` is applied through `sync_audio` only. S3a step 0 decides how to detect the preview without growing `export.rs` (legacy 1089 + 25):
  - preferred: a `pub(crate)` flag in `PlaybackState`, set and cleared by two one-line calls in `listen_export_target` and `stop_export_listen`;
  - otherwise: native refuses `S` while the Export preview is playing.

  The finished job is kept and applied by `stop_export_listen`'s own `sync_audio` (`:440-445`).

### 3.2 Cue builder extraction (`crates/dawsu-application/src/app_playback/cue_schedule.rs`, new, about 110 LOC)
- Move the body of `scheduled_audio_and_midi` (`app_playback.rs:761-830`) into `build_cues(app, hits: &Hitsounds, listen_muted: &[ListenKey], clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>)`. This is a behaviour-neutral move. It keeps every rule in section 2.2: transport visibility, lane mute and solo by identity, per-lane gain, mixer strip and drum VST routing.
- `scheduled_audio_and_midi(d)` becomes a 3-line call with the open document's `listen_muted` and `self.samples`.
- `sync_audio` calls `self.playback_cues(d)` from `playback_target.rs` instead (net 0 lines). That function picks the open document with `self.samples`, or `closed` with `listen_muted = &[]` and `clip_for` = the closed difficulty's own self-contained clip map.
- The direct test callers in `src/tests/drum_vst_routing.rs` keep calling `scheduled_audio_and_midi`, which stays as a thin wrapper, so they are unchanged.
- **Rules that carry over to a closed difficulty:** lane mute, lane solo and lane gain apply by `SampleIdentity`, the same identities as the open lanes. A lane the open difficulty does not have cannot be muted from the editor and plays normally. Per-hit listen mutes belong to the open document only. Drum VST routing applies by lane, as for the open document.
- `app_playback.rs` declares `mod cue_schedule;` and shrinks by about 60 lines, which gives headroom back to the ratchet.

### 3.3 Sections (`crates/dawsu-application/src/mapset_overview/sections.rs`, new, about 120 LOC)
- Pure function: `section_regions(bookmarks_ms: &[f64], kiai: &[(f64, f64)], duration_ms: f64) -> Vec<Section { start, end, kind: Lead | Bookmark | Kiai }>`.
  - Boundaries are 0, every bookmark, every kiai start and end, and `duration_ms`. They are sorted and clamped to `[0, duration]`. Boundaries closer than `MIN_CYCLE_MS` merge into the earlier one, so no section is shorter than a valid cycle.
  - With no bookmarks and no kiai the result is **empty**: the Song row then keeps P3-02's click exactly.
  - `kind` is `Kiai` when the section lies inside a kiai interval, `Bookmark` when it starts on a bookmark, and `Lead` for the part before the first marker.
- `Application::overview_sections() -> Vec<Section>` uses the open document's bookmarks, the overview's `SongLane.kiai` and `duration_ms()`. Native caches it by `ViewStateToken`.
- Guarded command: `Application::set_cycle_to_section(start, end) -> Result<(), String>`.
  - It refuses when busy, with no document, with a non-finite value, or when `end - start < MIN_CYCLE_MS` after clamping to the duration.
  - Otherwise it calls `set_locators(start, end, true)`, with no snap, because boundaries are exact marker times.
  - This is the same state a ruler Draw sets, so it is saved only in the project session (section 2.4).

### 3.4 Native (new submodules of P3-02's `apps/native/src/mapset_overview.rs`)
- **`mapset_overview/listen.rs` (about 150 LOC):**
  - **`S` button** at the left of each row header. It is 16 px, before the SR badge. P3-03's badge and Import button stay on the right of the header. It is lit when that row is soloed. It is drawn in a dim "heard" style on the open row when the target is `Open`. It is disabled on rows that are not `Ready` (tooltip: the row status). A click calls `set_overview_solo`. Tooltip: "Listen to this difficulty only (playback plays one difficulty at a time)".
  - **Label** in the Song row header when `listening_to()` is `Some`: amber "Listening to: Insane" (or "Loading Insane…"). A click on it clears the solo.
  - Every control sets `widget_info` for the smoke tests.
- **`mapset_overview/sections_ui.rs` (about 200 LOC):**
  - The section under the pointer is a translucent band across the Song row and, more faintly, across all difficulty rows. A section equal to the current cycle range has an amber outline.
  - Hit-testing is by time (`ms_of(x)`, then the section containing it), so sub-pixel sections stay reachable. Bands narrower than 2 px are not filled.
  - On the Song row only, when there are sections:
    - single click: the action chosen in OD3. Recommended: put the section start 10 % in from the left edge, keep the zoom, call `follow.suspend_if_playing`, and leave the playhead.
    - double-click: `set_cycle_to_section`. An error shows as a toast.
  - egui reports `clicked` on the first click of a double-click too. So a double-click also performs the single-click action first. With OD3-A, that scroll shows the section being cycled, which is harmless. A test pins it.
  - With no sections, the Song row behaves exactly as in P3-02.
- **`mapset_overview/link.rs` (about 250 LOC):**
  - **Link toggle** (chain icon) and **Pin toggle** (pin icon) sit in the panel header. Both are persisted under OD7-A as `Preferences.mapset_overview_link` and `mapset_overview_keep_editor` (serde default `false`, pattern at `preferences.rs:94-95`).
  - **Linked x-mapping:** `start_ms` and `ms_per_px` are taken from the editor's `timeline::View`. The P3-02 view box is hidden, because it would fill the whole width.
  - Rows are drawn per OD4-A:
    - when the visible span is at most the texture's resolution, i.e. `ms_per_px >= duration / TEX_W`: the row texture's UV sub-rect;
    - otherwise: the visible hits as vector diamonds (binary search on time-sorted hits; at most 4096 per row, above that the UV sub-rect again).
  - The Song row's waveform is the texture's UV sub-rect, which blurs at deep zoom. The editor's sharp Song bar sits directly below. Red lines, bookmarks, kiai and sections are drawn as vectors.
  - **Width:** the overview's time area must have the same width as the timeline's (`ui.available_width() - header_width`, `lib.rs:1076`). The row scrollbar overlays the header column, not the time area.
  - **Frame lag:** the overview draws before Follow scrolls and before `timeline::show` applies wheel zoom (section 2.7), so in linked mode it trails the editor by one frame while Follow scrolls or the user zooms. This is accepted: overview input never moves the view continuously, so nothing fights Follow. Checked manually.
  - Unlinked mode is P3-02's drawing, unchanged, so the quad-count test stays valid.
- **Pin gate:** at the single place where the panel's `Ask::Open` is handled (P3-02 S3). The P3-03 plan describes its finding click as "opens and centres" (P3-03 §8.3 S6). That it reuses the same `Ask::Open` is an **assumption**: S6 step 0 checks it. If P3-03 opens through its own path, the gate is added there too.
  - With Pin on, an overview `Open` becomes per OD6-A: highlight plus `set_overview_solo(path)`. The editor keeps its difficulty. A hover hint says "Keep Editor Contents is on".
  - Explicit commands are not gated: strip tabs, menus and P3-03's Import (which opens the master on purpose).
- **`apps/native/src/lib.rs`: 0 lines.** New `Ask` variants (`Solo`, `SectionScroll`, `SectionCycle`) are handled inside the overview module's own apply function. If P3-02 S3 handled `Ask` inline in `lib.rs`, S5 step 0 first moves that match into `mapset_overview::apply`, with no behaviour change.

### 3.5 Why this shape
- One schedule in the engine already guarantees "never sum". Adding an audio-side state machine would grow a capped legacy file for no gain.
- The default stays "hear what you edit" (OD1-A), and the solo is explicit and always labelled. This avoids the trap where editing a child plays the `[Hitsounds]` difficulty instead.
- One closed difficulty is cached, not all of them. Memory stays at one extra sample set, and nothing is decoded until a solo asks for it.
- The pure parts (`resolve_target`, `section_regions`, `build_cues`) are tested without UI or audio devices.

## 4. Tasks (queue-ready slices)

Every slice is one branch and one PR, built test-first. Each runs targeted tests during the work, then `cargo test -p dawsu-application --test architecture`, then `node tools/verify-handoff.mjs --auto` once before handoff, then `/ready-review` with a READY comment on the PR.

**Step 0 of every slice (about 10-15 min):** measure the files it touches with the architecture test. Check the P3-02 or P3-03 interfaces it relies on against `main`. Record any drift in the PR. If an interface differs, follow the merged code and note it; never re-create a P3-02 type.

### S1: exclusivity regression tests (`dawsu-audio`), D, about 40 min. No dependencies and no owner decision; can start now.
- Owned files: `crates/dawsu-audio/tests/exclusive_schedule.rs` (new). No production code.
- Red-first tests (using `RtBenchHarness`):
  - `second_load_replaces_first_never_sums`: schedule A has one long cue at 0 ms. Play and fill 10 ms, then load schedule B with a different cue clip. Every following output sample equals B's clip alone; A's level is 0.
  - `reload_mid_cue_rebuilds_only_new_overlapping_cues`: B has a cue that started before the current position. It is rebuilt from B (as `seeking_into_overlapping_and_looped_samples_reconstructs_active_audio` does for seek), and A's ringing cue is gone.
  - `empty_reload_is_silent_hitsounds`: B with no cues and no song gives zeros.
- These tests should pass at once. They pin behaviour (section 2.1) that P3-04 relies on. If one fails, stop: that is a finding for the owner, not a reason to change the engine inside this slice.
- Accept: the 3 tests pass; `rt_no_alloc` stays green.
- Verify: `cargo nextest run -p dawsu-audio`; `cargo clippy -p dawsu-audio --all-targets -- -D warnings`.

### S2: cue builder extraction (`dawsu-application`), D, about 45 min. No dependencies and no owner decision; can start now.
- Owned files:
  - `crates/dawsu-application/src/app_playback/cue_schedule.rs` (new);
  - `app_playback.rs` (shrinks; adds `mod cue_schedule;`).
- Work: move the body of `scheduled_audio_and_midi` into `build_cues` (section 3.2). Nothing changes in behaviour. `scheduled_audio_and_midi` stays as a thin wrapper, so `src/tests/drum_vst_routing.rs` is unchanged.
- Red-first tests:
  - `build_cues_matches_previous_scheduled_sounds`: on the fixture map, the cue times, gains and strip ids equal those from the pre-move code. Capture them in a test before moving.
  - `build_cues_applies_lane_mute_and_solo_by_identity`;
  - `build_cues_skips_listen_mutes_only_when_given`;
  - `build_cues_uses_only_the_given_clip_lookup` (a lookup that returns no clip gives no cue; `self.samples` is never read inside).
- Accept: the tests pass; every existing playback and drum VST test stays green; `app_playback.rs` non-test LOC goes down.
- Verify: `cargo nextest run -p dawsu-application`; the architecture test.

### S3a: target, solo and listen job (`dawsu-application`), K, about 110 min. Needs S2 and **P3-02 S1b** merged. OD1 and OD2 must be answered.
- Owned files:
  - `crates/dawsu-application/src/mapset_overview/playback_target.rs` (new: `PlaybackTarget`, `resolve_target`, state, API, job, `playback_cues`);
  - at most 3 lines in `mapset_overview.rs`: `mod playback_target;`, the state field in P3-02's state struct, and the poll call;
  - `app_playback.rs` (`sync_audio` calls `playback_cues`; net 0 lines);
  - `crates/dawsu-application/src/tests/overview_playback.rs` (new), plus one line in `src/tests/mod.rs`.
- Step 0 also checks three things:
  - P3-02's state struct lives in `AsyncJobsState` and exposes `overview_generation`, the `visible` flag and a publish hook;
  - the export-preview detection choice (section 3.1);
  - under OD1-B, that P3-03 S3's `pick_master` is merged.
- Red-first tests:
  - resolver (pure): `no_solo_plays_open_difficulty`, `solo_on_ready_row_wins`, `solo_on_unreadable_or_missing_row_falls_back_to_open`, `keys_mode_ignores_solo`, `hidden_overview_plays_open_and_clears_solo`, `solo_path_with_unc_prefix_or_other_case_matches_row`; under OD1-B also `no_solo_plays_master_then_highest_rated`;
  - `soloing_closed_diff_loads_only_its_cues`: the cue times equal that file's `cue_list`, and none of the open difficulty's unique times are present;
  - `previous_target_plays_until_soloed_diff_is_ready` (job hold flag);
  - `unsolo_returns_to_open_difficulty_with_unsaved_edits`;
  - `soloing_open_diff_uses_memory_not_disk`;
  - `listen_job_never_writes_samples_or_sets_busy`;
  - `stale_listen_job_is_dropped_after_new_solo`;
  - `listening_to_is_none_for_open_target_and_names_soloed_diff`;
  - `read_only_listen_leaves_osu_bytes_unchanged`: the file bytes and mtime are equal before and after.
- Accept: the tests pass; the architecture test passes; `lib.rs` and `async_jobs.rs` are unchanged.
- Verify: `cargo nextest run -p dawsu-application mapset_overview overview_playback`; the architecture test.

### S3b: solo robustness (`dawsu-application`), D, about 45 min. Needs S3a.
- Owned files:
  - `mapset_overview/playback_target.rs`;
  - `tests/overview_playback.rs`;
  - at most 2 one-line calls in `export.rs` if step 0 of S3a chose the flag.
- Red-first tests:
  - `soloed_file_rewritten_on_disk_reloads_its_cues` (stamp change; at least 30 ms between mtimes on NTFS);
  - `soloed_file_deleted_clears_solo_and_says_why`;
  - `folder_change_clears_solo_and_drops_cache`;
  - `opening_another_diff_while_soloed_keeps_closed_cues_complete`: after a same-folder open replaces `self.samples`, the closed cue count is unchanged;
  - `listen_job_finishing_during_export_preview_does_not_replace_it`: the export cues stay loaded, and `stop_export_listen` then loads the solo target.
- Accept: the tests pass; `export.rs` grows by at most 2 lines and stays under its ceiling.
- Verify: `cargo nextest run -p dawsu-application mapset_overview overview_playback export`; the architecture test.

### S4: sections and guarded cycle (`dawsu-application`), D, about 50 min. Needs P3-02 S1a only (merged); can start now.
- OD8 is needed only before merge. `section_regions` takes its marker lists as arguments, and OD8 changes only which lists `overview_sections()` passes, which is one call line.
- Owned files: `crates/dawsu-application/src/mapset_overview/sections.rs` (new), plus one `mod sections;` line in `mapset_overview.rs`.
- Red-first tests:
  - `no_markers_gives_no_sections`;
  - `bookmarks_split_song_into_sections_from_zero_to_duration`;
  - `kiai_start_and_end_are_boundaries_and_mark_kiai_sections`;
  - `boundaries_closer_than_min_cycle_merge`;
  - `markers_past_duration_are_clamped_and_dropped`;
  - `sections_follow_duration_change_after_song_decode`;
  - `set_cycle_to_section_sets_locators_and_cycle_on`;
  - `set_cycle_to_section_refuses_when_busy_or_too_short`;
  - `set_cycle_to_section_never_changes_osu_bytes` (Save is not called; the `.osu` bytes are equal);
  - `set_cycle_to_section_bumps_view_revision`.
- Accept: the tests pass; the architecture test passes.
- Verify: `cargo nextest run -p dawsu-application sections`; the architecture test.

### S5: `S` buttons, "Listening to" label, section bands and clicks (`dawsu-native`), K, about 115 min. Needs P3-04 S3b and S4, and **P3-02 S2 and S3** merged. OD3 must be answered.
- Step 0:
  - measure the non-test LOC of P3-02's native `mapset_overview.rs`, and split it first if needed (as P3-03 S6 step 0 does);
  - if P3-02 handled `Ask` inline in `apps/native/src/lib.rs`, move that match into `mapset_overview::apply`, with no behaviour change and `lib.rs` shrinking;
  - check where P3-03 S6, if merged, placed the header controls.
- Owned files:
  - `apps/native/src/mapset_overview/listen.rs` and `mapset_overview/sections_ui.rs` (new);
  - `mod` lines and calls in `apps/native/src/mapset_overview.rs`;
  - `apps/native/src/smoke_tests/overview_listen_sections.rs` (new), plus one line in `smoke_tests/mod.rs`.
  - Not `mapset_integrity.rs` (P3-03).
- Red-first tests:
  - unit `section_hit_test_finds_section_by_time_even_when_sub_pixel`;
  - smoke `solo_button_marks_row_and_shows_listening_label`;
  - smoke `solo_button_disabled_on_unsupported_mode_row`;
  - smoke `clicking_listening_label_clears_solo`;
  - smoke `song_row_section_click_aligns_editor_and_keeps_playhead` (OD3-A);
  - smoke `song_row_section_double_click_sets_cycle_to_section`;
  - smoke `double_click_first_click_scroll_is_harmless` (after a double-click the view is at the section and the cycle equals the section);
  - smoke `song_row_without_markers_keeps_p3_02_click`;
  - smoke `section_click_during_playback_suspends_follow`.
- P3-02 tests stay green and unchanged: `overview_never_edits`, which S5 extends to `S`, the label and sections and never weakens; `overview_click_on_song_row_moves_view_not_playhead`; and `mapset_overview_draw_is_one_quad_per_row`.
- Accept: the tests pass; the full `cargo nextest run -p dawsu-native`; `apps/native/src/lib.rs` has no added lines.
- Verify: `cargo nextest run -p dawsu-native`; `cargo clippy -p dawsu-native --all-targets -- -D warnings`.

### S6: Link and Pin (`dawsu-native` + `Preferences`), K, about 110 min. Needs S5. OD4, OD5, OD6 and OD7 must be answered.
- Owned files:
  - `apps/native/src/mapset_overview/link.rs` (new);
  - `crates/dawsu-application/src/preferences.rs` (2 fields with serde defaults; 381 non-test LOC today);
  - the toggle row in the panel header (`mapset_overview.rs`);
  - `apps/native/src/smoke_tests/overview_link_pin.rs` (new).
- Red-first tests:
  - unit `visible_hits_are_culled_by_binary_search`;
  - unit `linked_rows_use_texture_until_zoom_exceeds_its_resolution`;
  - smoke `link_off_by_default_and_overview_shows_whole_song`;
  - smoke `linked_overview_x_matches_editor_x` (the playhead x in the overview and the timeline is within 1 px, with the row scrollbar visible);
  - smoke `linked_overview_follows_editor_zoom` (one frame later);
  - smoke `linked_draw_shape_count_is_bounded_by_visible_hits`;
  - smoke `link_and_pin_survive_prefs_round_trip`;
  - smoke `pin_turns_double_click_open_into_solo` (the open path is unchanged, the solo is set);
  - smoke `pin_does_not_block_strip_tab_open`;
  - smoke `pin_off_double_click_opens_as_in_p3_02`.
  - Under OD5-B or C, add the matching auto-off test.
- Manual GUI check in the built `dawsu-native` on a **copied** mapset (`[Hitsounds]` + 3 difficulties, with bookmarks and a kiai section). Paste the results and the commit SHA in the PR.
  1. Play, then solo Insane: only Insane's hitsounds are heard, with no doubled hits. Before the test, give Insane a distinctive sample on one object by editing a **copy**.
  2. Unsolo: you hear the open difficulty again, including an unsaved edit.
  3. Switch the solo during playback: no overlap. Note any click at the switch (risk R4).
  4. Click a section: the editor jumps to it. Double-click it: the amber cycle equals the section and playback loops it.
  5. Link on: the overview columns line up with the editor while zooming and during Follow. Note how visible the one-frame lag is.
  6. Pin on: a double-click on another row solos it and the editor keeps its difficulty.
  7. Record the F12 frame time with Link on at deep zoom, 6+ difficulties.
- Verify: `node tools/verify-handoff.mjs --auto`.

After S6 merges and the owner's GUI check passes, the orchestrator sets P3-04 `passes: true` in `roadmap-tasks.json` and fills in `acceptance` and `tests` from this section.

**Estimate:** S1 0.7 h, S2 0.75 h, S3a 1.8 h, S3b 0.75 h, S4 0.85 h, S5 1.9 h, S6 1.8 h; **about 8.6 h** plus reviews.
- S1, S2 and S4 need no owner answer to start (S4 needs OD8 before merge). They can run now, in parallel with P3-02 S1b.
- OD1-B adds about 30 min to S3a and a dependency on P3-03 S3. OD2-B adds a dependency on P3-03 S4.

**Dependency order:**
1. S1, S2 and S4, in parallel.
2. S3a, after S2 and P3-02 S1b.
3. S3b.
4. S5, after S3b, S4 and P3-02 S2+S3.
5. S6.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | The mapper edits one difficulty while hearing another and is confused | The default target is the open difficulty (OD1-A); the solo is explicit; the amber "Listening to: X" label is always shown when the target differs, and a click on it clears the solo | `listening_to_is_none_for_open_target…`, `solo_button_marks_row_and_shows_listening_label` |
| R2 | Reading or decoding a closed difficulty stalls the UI | A worker job; nothing read in `update`; one cache only | `listen_job_reads_nothing_on_ui_thread` |
| R3 | A soloed file changes, disappears or becomes unreadable | Stamp check on every overview publish; fallback to `Open` with a reason | `soloed_file_rewritten…`, `soloed_file_deleted…` |
| R4 | Switching difficulty mid-playback cuts ringing voices, so a click may be heard | The same swap already happens on every edit during playback (section 2.1); manual ear check; a short fade is a later change in `dawsu-audio` only if the owner hears it | S6 manual step 3 |
| R5 | `app_playback.rs` or either `lib.rs` goes over its cap | Extraction in S2 frees about 60 lines; all new logic sits in new submodules; step 0 measures | architecture test in every slice |
| R6 | A closed difficulty sounds different from the same difficulty when opened (project-only hits, gains, pending samples) | OD2; the tooltip on `S` says "Plays the saved file" under OD2-A | S3a tests; manual step 1 |
| R7 | P3-02 S1b, S2 or S3 lands with different names or state placement | Step 0 drift check; follow the merged code; never re-create P3-02 types | PR notes |
| R8 | The linked overview misaligns with the editor (scrollbar, header width) or lags | Same `header_width` and same time-area width; the scrollbar overlays the header; a one-frame lag accepted and checked by hand | `linked_overview_x_matches_editor_x`; manual step 5 |
| R9 | A double-click's first click also runs the single-click action | Under OD3-A it scrolls to the section that is then cycled, which is harmless; pinned by a test | `double_click_first_click_scroll_is_harmless` |
| R10 | Two clip sets in memory (the open difficulty and one closed difficulty) | The closed map shares `Arc`s with the open set where identities match, but is self-contained so a later open cannot empty it; one closed difficulty at a time; dropped on unsolo and folder change | `folder_change_clears_solo_and_drops_cache`, `opening_another_diff_while_soloed_keeps_closed_cues_complete` |
| R13 | The Export target preview is replaced by a solo change or a finished listen job | Target cues go through `sync_audio` only; the preview is detected (flag or native refusal), and the finished job is applied when the preview stops | `listen_job_finishing_during_export_preview_does_not_replace_it` |
| R14 | A solo stays active while the panel, and with it the "Listening to" label, is hidden | Hiding clears the solo; hidden resolves to `Open` | `hidden_overview_plays_open_and_clears_solo` |
| R11 | Header crowding with P3-03's badge, Import button and picker | `S` on the left (16 px); P3-03 controls on the right; S5 step 0 checks P3-03 S6's layout | smoke label tests |
| R12 | The flaky smoke tests PL-FINDING-12 and -13 fail the gate at random | Run the S5 and S6 smoke tests by name during TDD; rerun a known flake once and note it | gate log |

## 6. Owner decisions (settled 2026-12-04 by the owner: OD1-OD8 all A, the recommended option)

The text below keeps the options as they were offered. Every decision is now the first (recommended) option.

**OD1. What plays when no difficulty is soloed?**
- **A (recommended): the open difficulty**, which is today's behaviour. `S` on any row overrides it. The manifesto's rules 3 and 4 (master, then highest star rating) are not used.
  - Pros: you always hear what you edit, unsaved edits included. No dependency on P3-03. Nothing changes for users who ignore the overview.
  - Cons: the overview does not play the `[Hitsounds]` difficulty by itself; you solo it once.
- B: the manifesto's chain: solo, else the master (`[Hitsounds]` through P3-03's `pick_master`), else the highest-rated difficulty (falling back to hit count while unrated), else the open difficulty.
  - Pros: literal to the spec.
  - Cons: while editing a child in a mapset with a `[Hitsounds]` difficulty, playback plays the master, so your own edits are **not heard** until you solo the child. It depends on P3-03 S3.
- C: the chain from B only while Keep Editor Contents (the pin) is on, and A otherwise.
  - Pros: an explicit "overview listening mode".
  - Cons: two meanings for the pin, which makes the label more important. It also depends on P3-03 S3.

**OD2. Where do a closed difficulty's sounds come from?**
- **A (recommended): its saved `.osu` only**, read with the read-only `Document::read_matching` (section 2.3). The `S` tooltip says "Plays the saved file".
  - Pros: simple, available now, never touches a file.
  - Cons: hits or gains kept only in that difficulty's project, and pending samples, are not heard until you open it.
- B: P3-03 S4's read-only loader, which restores those project-only hits.
  - Pros: sounds exactly like opening it.
  - Cons: S3 waits for P3-03 S4.

**OD3. A single click on a Song-row section (when bookmarks or kiai exist):**
- **A (recommended): scroll the editor so the section starts 10 % in from the left**, keep the zoom, don't move the playhead.
  - Pros: matches the manifesto's "scrolls … to that section". The playhead stays put, as in P3-02. The first click of a double-click shows the section being cycled.
  - Cons: different from P3-02's centre-on-click whenever markers exist.
- B: fit the whole section in the editor, which changes the zoom.
  - Pros: shows the section exactly.
  - Cons: overrides the zoom you set; long sections zoom far out.
- C: keep P3-02's centre-on-click. Sections only add the hover band and the double-click cycle.
  - Pros: no change to P3-02's behaviour.
  - Cons: the section click does nothing that section-specific.

**OD4. How does a linked overview draw at the editor's zoom?** (P3-02 rows are whole-song textures 2048 px wide.)
- **A (recommended): textures while their resolution is enough, then vector diamonds for the visible hits** (at most 4096 per row). The Song-row waveform uses the texture and blurs at deep zoom.
  - Pros: sharp hits at any zoom; cost bounded by the visible hits.
  - Cons: about 80 more LOC; the drawing cost is not one quad per row in linked mode.
- B: the texture's sub-rectangle only.
  - Pros: smallest; one quad per row.
  - Cons: blurry as soon as you zoom in (for a 3-minute song, past about 88 ms per pixel).
- C: drop Link for now. P3-02's view box already shows where the editor is.
  - Pros: no work.
  - Cons: a manifesto feature is missing.

**OD5. "Link auto-disables on an independent Lower Zone loop."** dawsu! has one Cycle region shared by the whole app (`lib.rs:453-455`) and no per-editor loop, so the rule has nothing to react to.
- **A (recommended): drop the rule** and note it in the plan. Link only turns off when you click it.
- B: Link turns off when you draw a cycle in the editor's ruler.
  - Pros: closest to "independent loop".
  - Cons: surprising; a ruler Draw is common.
- C: Link turns off while the cycle is on.
  - Cons: Link and Cycle could never be used together.

**OD6. What does Keep Editor Contents (the pin) do?** Under P3-02 OD4, a single click never opens a difficulty anyway, so the pin only affects gestures that open: a double-click on a row, and P3-03's finding click.
- **A (recommended): with the pin on, those gestures solo the difficulty instead of opening it.** The editor keeps its difficulty. Strip tabs, menus and Import still open as usual.
  - Pros: matches "solo/inspect other difficulties without replacing the editor".
  - Cons: a double-click means two things depending on the pin (the pin is visible in the header).
- B: with the pin on, those gestures do nothing except a hint.
  - Pros: one meaning per gesture.
  - Cons: the pin then only blocks things.
- C: drop the pin.
  - Pros: less UI.
  - Cons: a manifesto feature is missing.

**OD7. Are Link and Pin remembered?**
- **A (recommended): both are saved in Preferences (off by default). The solo is never saved and clears on mapset change.**
  - Pros: like `show_mapset_overview`.
  - Cons: a forgotten pin can surprise you after a restart (it is visible in the header).
- B: all three are for this session only.

**OD8. What cuts the song into sections?**
- **A (recommended): bookmarks and kiai starts and ends**, as in the manifesto.
  - Pros: the mapper controls the sections through bookmarks.
  - Cons: maps without bookmarks or kiai have no sections, and the Song row then behaves as in P3-02.
- B: also every red line (timing change).
  - Pros: more sections on maps without bookmarks.
  - Cons: BPM-heavy maps get dozens of tiny sections.

## 7. Open assumptions and remaining risks

1. Exclusivity holds because there is one `Schedule` (section 2.1). S1 pins it. If a future change adds a second cue source to the engine, those tests must be extended.
2. Closed-difficulty lanes resolve against the open document's `pending` and the defaults folder. Saved difficulties of one mapset normally reference files on disk, so `pending` rarely matters. It is not tested beyond S3a.
3. P3-02 S1b places the overview state in `AsyncJobsState` (P3-02 §8.1 M1) and publishes after each job. If it does not, S3a step 0 adapts and records it.
4. Lane mute, solo and gain carry over by `SampleIdentity`. A lane the closed difficulty has and the open one lacks cannot be muted from the editor while soloed. This is accepted and mentioned in the `S` tooltip.
5. Decoding a closed difficulty's extra samples takes a few hundred ms on large custom sets. Playback keeps the previous target meanwhile. This is not measured; S3a logs the job time.
6. The one-frame lag of the linked overview is judged by hand (S6 step 5). Fixing it would mean reordering the Follow block before the panel in `apps/native/src/lib.rs`, with 0 net lines. This is skipped unless the owner sees it.
7. The LOC headroom figures are from `wc -l` and P3-03's measurement. Each slice's step 0 measures them with the real test.
8. The manifesto lists `dawsu-osu-format` and `dawsu-hitsounding` for FEAT-04. P3-04 needs neither: it uses `cue_list_filtered` as it is.

## 8. Revision 1 after /plan-review (2026-12-04)

**This section supersedes sections 2-5 and 7 where they differ.** Owner decisions OD1-OD8 (section 6) are settled: option A of each.

The independent review returned **Changes requested**: no critical, 5 major and 13 minor findings. The orchestrator re-checked the majors against `main` @ `4254bb0`. P3-02 S1b is not merged; its names and line numbers below come from branch `queue/R-P3-02-S1b` @ `580fd84` (read with `git show`; the branch tip is now `21484e1`, a test-only commit on top). Native P3-02 S2 and S3 do not exist in code yet, so every native claim stays unverified until that slice's step 0.

- MJ1, MJ2, MJ3 and MJ4 are confirmed in code.
- MJ5 is confirmed. The review cited the right file (`crates/dawsu-editor/src/transport.rs:213-215`, the `StationaryCursor` arm of `FollowMode::scroll_ms`). The note that it pointed at the status bar mixed it up with `apps/native/src/transport.rs`.
- Nothing was refuted. Two review fixes are changed below: the export-flag clear in `stop()` (MJ1) and the 1024 diamond cap (m10).

### 8.1 Major fixes

| # | Problem (checked in code) | Fix | Verified by |
|---|---|---|---|
| MJ1 | **Confirmed.** When an Export preview ends by itself, native clears `listening_target` without calling `stop_export_listen` (`apps/native/src/export.rs:470-476`, the clear at `:474`). `close_cleanup` calls it only while `listening_target` is still `Some` (`:400-403`). A flag cleared only in `stop_export_listen` would stay `true` forever, and today the next Play still plays the preview's cues. | (1) Native calls `app.stop_export_listen()` in the natural-stop branch before clearing `listening_target` (+1 line; native `export.rs` sits at its 1349 baseline, so this line uses the +25 hotfix margin, measured in step 0). That branch also runs when the user presses Stop, so no `stop()` hook is needed (the review's `stop()` clear is dropped). (2) `PlaybackState.export_preview` is set in `listen_export_target` and cleared in `stop_export_listen` and on overview reset (folder change or close). (3) The flag gates only the reloads P3-04 starts: `set_overview_solo`, a job delivery, a freshness re-run and the hide, reset and Keysounds clears. It never gates `sync_audio`, so edits during a preview still replace its cues, as today (known gap, not fixed here). | S3b: `stop_export_listen_restores_target_cues_and_clears_flag`, `solo_applies_after_export_preview_ends_by_itself`, `listen_job_finishing_during_export_preview_does_not_replace_it`; native `natural_preview_end_calls_stop_export_listen` |
| MJ2 | **Confirmed.** (a) The draft's "pure" `resolve_target` also cleared the solo, and it runs on every `sync_audio`. (b) S1b drops the previous open row as soon as the open path changes (`mapset_overview.rs:372` @ `580fd84`) and brings it back only when the re-run publishes, so "row missing, clear the solo" fires falsely after opening and then leaving the soloed difficulty. (c) `closed.stamp` and `row.stamp` are taken by two jobs at two times; every edit-driven publish (`rebuild_open_row`, `:414`) would start another decode. | `resolve_target` is pure: a missing or non-`Ready` solo row resolves to `Open` and changes nothing. Invalidation lives in one place, the publish hook in `apply_overview_rows` (`:486-517` @ `580fd84`), current generation only: clear with a reason when the soloed path is absent from a **completed** job's rows and is neither the open path nor `job_skipped`; clear when its row is not `Ready`. Freshness uses `row.revision` (S1b raises it only on a real re-read; reused rows keep it). The job records the revision it was started for; a newer revision for the soloed row starts one re-run, and `applied` keeps playing until delivery. No stamps are compared across jobs. `closed` is kept while the soloed difficulty is open in memory. | S3a `resolver_has_no_side_effects`; S3b `solo_survives_opening_then_leaving_the_soloed_diff`, `freshness_reruns_once_per_row_revision_not_per_publish` (5 edit-driven publishes start exactly 1 job), `soloed_row_new_revision_reloads_its_cues` |
| MJ3 | **Confirmed.** `sync_audio` runs on edits (`app_save_io.rs:1952-1958`), opens, song decode and speed changes, also while a listen job runs. The draft did not say what plays then, nor what happens on a switch B to C during loading. | `PlaybackState` gains `requested: Option<PathBuf>` and `applied: PlaybackTarget`. `playback_cues` builds from `applied` only. `applied` changes only when (1) the job for the requested solo delivers (it becomes `Soloed(path)`), (2) the requested target is `Open` or the open path (at once), or (3) the applied closed difficulty becomes invalid (it falls back to `Open`). Invariant (`debug_assert`): `applied == Soloed(p)` with `p` closed implies `closed.path == p`. `listening_to()` reports the applied difficulty plus `loading = requested != applied`. | S3a `solo_switch_b_to_c_during_load_keeps_b_until_c_ready`, `edit_of_open_diff_while_closed_loading_keeps_previous_target`, `edit_of_open_diff_while_closed_soloed_keeps_closed_cues`, `label_reports_applied_target_and_loading_flag` |
| MJ4 | **Confirmed.** `sync_audio` also sends the drum VST MIDI schedule, `vst.set_schedule(midi_cues)` (`crates/dawsu-application/src/app_playback.rs:836-838`, `drum_vst.rs:132`), outside the audio `Schedule` swap (`crates/dawsu-audio/src/lib.rs:1524-1541`). `Command::Load` does not reset the mixer FX graph. `listen_export_target` never resets the VST schedule (`crates/dawsu-application/src/export.rs:376-437`, today's bug). | `build_cues` returns audio **and** MIDI cues for the hits it is given (S2). `playback_cues` builds both from `applied`; one `sync_audio` replaces both schedules. Section 2.1's "exclusivity by construction" holds for the audio `Schedule` only: FX tails and VST notes already ringing decay across a switch. This is accepted under R4 and checked by ear (S6 manual step 3, with a reverb strip on). The Export preview's VST gap is a known issue this plan does not fix. | S2 `build_cues_returns_midi_for_given_hits_only`; S3a `soloing_closed_diff_routes_vst_midi_from_closed_only` |
| MJ5 | **Confirmed.** With Follow centre on, `FollowMode::Active(StationaryCursor)` returns a new scroll **every frame** while playing (`crates/dawsu-editor/src/transport.rs:213-215`, via `FollowState::sync_and_scroll`, `apps/native/src/follow_ui.rs:36-70`). Native runs Follow at `apps/native/src/lib.rs:1074-1081` (`sync_and_scroll` at `:1077`). If P3-02 S2 inserts the panel above that block, a linked overview lags the editor by one frame's playback for the whole time it plays (about 33 px at 0.5 ms/px), not for one frame. | S6 step 0 checks where P3-02 S2 inserted the panel. If it is above `:1074`, S6 moves the Follow block (`playhead`, `prev_follow`, `width_px` and the `sync_and_scroll` call) above the panel call, net 0 lines. `prev_start_ms` (`:1082`) stays after the panel, so the timeline's own pan check still works. Overview `Seek` already calls `follow.suspend_if_playing` (P3-02 M8), so the new order is safe. Only the wheel-zoom lag of one frame stays (transient). If the panel already sits below Follow, nothing moves and step 0 records it. | S6 smoke `linked_overview_x_matches_editor_x_while_playing_centred` (Follow centre, playing, 3 frames, playhead x within 1 px) |

### 8.2 Minor fixes

1. (m1) **Folded.** S1b names (@ `580fd84`): the state struct is `OverviewJobs` (`:231`), the visible hook is `request_mapset_overview(visible, songs)` (`:317`), and `set_overview_visible` does not exist. P3-04 needs about 10 hook lines in P3-02's `mapset_overview.rs`, split across S3a (mod line, field and its `Default`, poll call, in-flight report) and S3b (publish check, hide clear, reset clears). `OverviewJobs::reset` cannot call `sync_audio`, so the reset clear and resync go at its `Application` call sites in `overview_follow_open_document` (`:355-371`). S1b's file is about 685 non-test LOC; step 0 measures it.
2. (m2) **Folded.** `mapset_overview_in_flight()` (S1b `:311`) also reports the listen job, so native repaints while "Loading…" shows during pause. `is_busy` (`crates/dawsu-application/src/lib.rs:883-886`) does not include it. Test `listen_job_reports_in_flight_but_not_busy` (S3a).
3. (m3) **Folded.** Lane solo was described wrongly in section 3.2 and assumption 4: `cue_list_filtered(hits, &self.muted, &self.solo, …)` silences every lane outside a non-empty editor solo set, including lanes only the closed difficulty has. The `S` tooltip says so. Test `editor_lane_solo_silences_closed_only_lanes` (S3a).
4. (m4) **Folded as the review's corrected design.** `sample_path` takes the open document's `pending` first (`crates/dawsu-application/src/lib.rs:1241-1243`). An identity the open document's `Pending` overrides is **not** reused from the open clips; it is resolved against the folder with an empty `Pending`. So "Plays the saved file" stays true. No new owner decision. Test `pending_override_is_not_reused_for_closed_diff` (S3a).
5. (m5) **Folded.** `set_overview_solo` refuses a path that does not match a `Ready` row (normalised) before any read. Overview reset (folder change or close) cancels the listen job, bumps `job_generation` and drops `closed`. Tests `solo_on_path_outside_rows_is_refused_without_io` (S3a), `folder_change_cancels_inflight_listen_job` (S3b).
6. (m6) **Folded.** Added tests: `listen_job_reads_nothing_on_ui_thread` (S3a, cited by R2), `job_delivery_bumps_view_revision` (S3a), `solo_on_unsupported_mode_row_is_refused` (S3a), `pin_double_click_on_unready_row_neither_opens_nor_solos` (S6).
7. (m7) **Folded.** `set_cycle_to_section` wraps `RulerGesture::Draw.apply(self, start, end, true)` (`crates/dawsu-application/src/presentation.rs:392-421`), which already refuses busy, no document, non-finite values and spans under `MIN_CYCLE_MS`, and clamps to the duration without snapping (`playhead_snap.rs:118-126`). It returns `Err` when the locators did not change to the clamped span. No second guard.
8. (m8) **Folded.** S2 owns `crates/dawsu-application/tests/architecture.rs` and lowers the `app_playback.rs` baseline (835, `:32`) to the measured value.
9. (m9) **Folded.** S1 compares against a fresh harness that has only B loaded, at the same position, filled for the same frames, without an FX graph, tolerance 1e-6.
10. (m10) **Folded, changed.** Linked rows draw one `egui::Mesh` per row (diamonds as triangles). The cap stays at 4096 visible hits per row as settled in OD4-A; above it the row falls back to the UV sub-rect. Test `linked_draw_is_one_mesh_per_row` replaces `linked_draw_shape_count_is_bounded_by_visible_hits`.
11. (m11) **Folded.** Native skips the strip and panel in Keysounds mode (`apps/native/src/lib.rs:1053`), so `visible` may stay `true`. Entering Keysounds mode clears the solo: one call in `set_keysounds_playback` (`crates/dawsu-application/src/keysound_ops.rs:109-122`) when `enabled` becomes `true`. Test `keys_mode_entry_clears_solo` (S3b, application crate).
12. (m12) **Folded.** With Pin on, a double-click on a `Ready` row solos it and scrolls the view to the `Ask::Open` time with `follow.suspend_if_playing`. On a non-`Ready` row it shows only a hint.
13. (m13) **Folded.** Header baseline updated to `4254bb0`. Every slice's step 0 re-measures.
14. **Withdrawn or renamed tests.**
    - `hidden_overview_plays_open_and_clears_solo` is split: `hidden_overview_resolves_to_open` (S3a, pure) and `hiding_overview_clears_solo` (S3b).
    - `keys_mode_ignores_solo` stays pure (resolves to `Open`, state unchanged, S3a); the clear is `keys_mode_entry_clears_solo` (S3b).
    - `solo_on_unreadable_or_missing_row_falls_back_to_open` stays pure; it no longer expects the solo to clear.
    - `soloed_file_rewritten_on_disk_reloads_its_cues` becomes `soloed_row_new_revision_reloads_its_cues` plus `freshness_reruns_once_per_row_revision_not_per_publish`.
    - `listen_job_finishing_during_export_preview_does_not_replace_it` moves to S3b with the flag.
    - `linked_draw_shape_count_is_bounded_by_visible_hits` becomes `linked_draw_is_one_mesh_per_row`.
    - `keys_mode_entry_clears_solo` moves from S5 (review) to S3b, because the rule lives in the application crate.
15. **S4 dependency corrected.** `main` has no overview state or accessor (only S1a's types and pure helpers). S4 edits `mapset_overview.rs`, which S1b rewrites, so S4 now waits for **R-P3-02-S1b**. `overview_sections()` computes kiai from the open document's timing points with `kiai_intervals` (the same source S1b uses for `SongLane.kiai`, `:407-409` @ `580fd84`), so sections do not wait for a job publish.
16. **Slice rebalance.** With the review's additions, S3a would be about 130 min and S3b about 60 min plus a native file. The solo lifecycle (publish-hook invalidation, hide, reset and Keysounds clears, the export flag and the native one-liner) moves into S3b, which becomes a K slice.
17. **Lifecycle details found while folding (S3b).**
    - Every clear is a no-op when nothing is requested, applied or cached. `request_mapset_overview(false, ..)` runs every frame while the panel is hidden, so a clear that always bumped `job_generation` and called `sync_audio` would reload the schedule every frame. Test `hidden_panel_clear_is_noop_after_first_frame` (one `sync_audio` across 5 hidden frames).
    - Solo the open difficulty, then open another one: the soloed path is now closed and `closed` may be empty or stale. On the open change, `applied` falls back to `Open`, the job starts for the soloed path, and the label shows "Loading <difficulty>…". If `closed` already holds that path at the current row revision, `applied` stays `Soloed(path)` and plays at once. This keeps the MJ3 invariant. `solo_survives_opening_then_leaving_the_soloed_diff` covers both orders (solo then open, and open then solo).
    - `export_preview` is set only on the success path of `listen_export_target`, next to `load_at_speed` (`crates/dawsu-application/src/export.rs:431`), never before its early `Err` returns. Test `failed_export_preview_does_not_set_flag`.

### 8.3 Revised slices (supersede section 4)

Every slice is one branch and one PR, built test-first. Step 0 of each (about 10-15 min): measure touched files with `cargo test -p dawsu-application --test architecture`, check the P3-02 and P3-03 interfaces against `main`, record drift in the PR, follow merged code. Each runs targeted tests during TDD, then `node tools/verify-handoff.mjs --auto` once before handoff, then `/ready-review` with a READY comment on the PR.

| Slice | Class | Min | Depends on | Owned files | Red-first tests | Acceptance |
|---|---|---|---|---|---|---|
| S1 exclusivity tests (`dawsu-audio`) | D | 40 | none | `crates/dawsu-audio/tests/exclusive_schedule.rs` (new) | `second_load_replaces_first_never_sums`, `reload_mid_cue_rebuilds_only_new_overlapping_cues`, `empty_reload_is_silent_hitsounds` (differential oracle, m9) | 3 tests pass with no production change; `rt_no_alloc` green. A failure is an owner finding, not an engine change. |
| S2 cue builder extraction | D | 50 | none | `crates/dawsu-application/src/app_playback.rs`, `crates/dawsu-application/src/app_playback/cue_schedule.rs` (new, tests inline), `crates/dawsu-application/tests/architecture.rs` | `build_cues_matches_previous_scheduled_sounds`, `build_cues_applies_lane_mute_and_solo_by_identity`, `build_cues_skips_listen_mutes_only_when_given`, `build_cues_uses_only_the_given_clip_lookup`, `build_cues_returns_midi_for_given_hits_only` | Behaviour-neutral; `src/tests/drum_vst_routing.rs` unchanged and green; `app_playback.rs` baseline lowered to the measured value. |
| S4 sections and guarded cycle | D | 50 | R-P3-02-S1b | `crates/dawsu-application/src/mapset_overview/sections.rs` (new, tests inline), `crates/dawsu-application/src/mapset_overview.rs` (1 `mod` line) | section 4 S4 list; `set_cycle_to_section_*` tests go through `RulerGesture::Draw` (m7) | Sections from bookmarks and kiai only (OD8-A); cycle set only through the ruler path; `.osu` bytes unchanged. |
| S3a target, solo, listen job | K | 115 | S2, S4, R-P3-02-S1b | `crates/dawsu-application/src/mapset_overview/playback_target.rs` (new), `crates/dawsu-application/src/mapset_overview.rs` (about 5 hook lines), `crates/dawsu-application/src/app_playback.rs` (`sync_audio` calls `playback_cues`, net 0), `crates/dawsu-application/src/tests/overview_playback.rs` (new), `crates/dawsu-application/src/tests/mod.rs` (1 line) | pure resolver set (incl. `resolver_has_no_side_effects`, `hidden_overview_resolves_to_open`, `keys_mode_ignores_solo`); `solo_on_path_outside_rows_is_refused_without_io`, `solo_on_unsupported_mode_row_is_refused`, `soloing_closed_diff_loads_only_its_cues`, `soloing_closed_diff_routes_vst_midi_from_closed_only`, `previous_target_plays_until_soloed_diff_is_ready`, `solo_switch_b_to_c_during_load_keeps_b_until_c_ready`, `edit_of_open_diff_while_closed_loading_keeps_previous_target`, `edit_of_open_diff_while_closed_soloed_keeps_closed_cues`, `unsolo_returns_to_open_difficulty_with_unsaved_edits`, `soloing_open_diff_uses_memory_not_disk`, `listen_job_never_writes_samples_or_sets_busy`, `listen_job_reads_nothing_on_ui_thread`, `listen_job_reports_in_flight_but_not_busy`, `stale_listen_job_is_dropped_after_new_solo`, `job_delivery_bumps_view_revision`, `label_reports_applied_target_and_loading_flag`, `listening_to_is_none_for_open_target_and_names_soloed_diff`, `editor_lane_solo_silences_closed_only_lanes`, `pending_override_is_not_reused_for_closed_diff`, `read_only_listen_leaves_osu_bytes_unchanged` | Exactly one difficulty's cues (audio and MIDI) are loaded; `crates/dawsu-application/src/lib.rs` and `async_jobs.rs` unchanged. |
| S3b solo lifecycle and export guard | K | 100 | S3a | `crates/dawsu-application/src/mapset_overview/playback_target.rs`, `crates/dawsu-application/src/mapset_overview.rs` (about 5 hook lines), `crates/dawsu-application/src/keysound_ops.rs` (1 call), `crates/dawsu-application/src/export.rs` (2 lines), `apps/native/src/export.rs` (+1 line, test inline), `crates/dawsu-application/src/tests/overview_playback.rs` | `solo_survives_opening_then_leaving_the_soloed_diff`, `freshness_reruns_once_per_row_revision_not_per_publish`, `soloed_row_new_revision_reloads_its_cues`, `soloed_file_deleted_clears_solo_and_says_why`, `soloed_row_not_ready_clears_solo`, `hiding_overview_clears_solo`, `keys_mode_entry_clears_solo`, `folder_change_clears_solo_and_drops_cache`, `folder_change_cancels_inflight_listen_job`, `opening_another_diff_while_soloed_keeps_closed_cues_complete`, `listen_job_finishing_during_export_preview_does_not_replace_it`, `stop_export_listen_restores_target_cues_and_clears_flag`, `solo_applies_after_export_preview_ends_by_itself`, `failed_export_preview_does_not_set_flag`, `hidden_panel_clear_is_noop_after_first_frame` (8.2 item 17); native `natural_preview_end_calls_stop_export_listen` | A solo never clears falsely and never outlives the panel, the folder or Keysounds mode; after an Export preview ends, Play plays the editor's (or soloed) difficulty again. |
| S5 `S`, label, sections UI | K | 115 | S3b, S4, R-P3-02-S2, R-P3-02-S3 | `apps/native/src/mapset_overview/listen.rs` (new), `apps/native/src/mapset_overview/sections_ui.rs` (new), `apps/native/src/mapset_overview.rs`, `apps/native/src/lib.rs` (only if step 0 must move the `Ask` match out; shrink only), `apps/native/src/smoke_tests/overview_listen_sections.rs` (new), `apps/native/src/smoke_tests/mod.rs` (1 line) | section 4 S5 list (`section_hit_test_…`, 8 smoke tests) | (1) `S` on a difficulty row makes playback play only that difficulty and shows an amber "Listening to: <difficulty>" label; a click on the label goes back to the open difficulty. (2) A click on a Song-row section scrolls the editor to it without moving the playhead; a double-click sets the amber cycle to exactly that section. (3) No click on `S`, the label or a section changes a file (P3-02 `overview_never_edits` extended, never weakened). |
| S6 Link and Pin | K | 120 | S5 | `apps/native/src/mapset_overview/link.rs` (new), `apps/native/src/mapset_overview.rs`, `crates/dawsu-application/src/preferences.rs` (2 fields), `apps/native/src/lib.rs` (Follow reorder, net 0, MJ5), `apps/native/src/smoke_tests/overview_link_pin.rs` (new), `apps/native/src/smoke_tests/mod.rs` (1 line) | section 4 S6 list with `linked_draw_is_one_mesh_per_row` (m10), plus `linked_overview_x_matches_editor_x_while_playing_centred`, `pin_double_click_on_unready_row_neither_opens_nor_solos`, `pin_double_click_scrolls_to_clicked_time` (m12) | (1) With Link on, the overview rows line up under the editor's lanes while zooming and while playing with Follow centred. (2) With Keep Editor Contents on, a double-click on another difficulty solos it and the editor keeps its difficulty. (3) Link and Keep Editor Contents are off by default and are remembered after a restart. Manual GUI check on a copied mapset (section 4 S6 steps 1-7; step 3 with a reverb strip on). |

**Estimate:** S1 40, S2 50, S4 50, S3a 115, S3b 100, S5 115, S6 120 min: **about 9.8 h** plus reviews.

**Order:**
1. S1 and S2 now, in parallel with P3-02 S1b.
2. S4 after P3-02 S1b.
3. S3a after S2 and S4 (S4 first because both edit `mapset_overview.rs`).
4. S3b.
5. S5 after S3b, S4 and P3-02 S2 and S3.
6. S6.

### 8.4 Remaining risks (add to section 5 and section 7)

- R4 now also covers FX tails and ringing drum VST notes across a switch (MJ4). Manual step 3 with a reverb strip on.
- R15: P3-02 S1b may change `OverviewJobs`, `apply_overview_rows` or `revision` before merge. S3a and S3b step 0 re-read the merged code and follow it.
- R16: the Export preview is still replaced by edits during the preview and still sends no VST schedule (today's bugs, MJ1 and MJ4). Out of scope; recorded so nobody assumes the preview is protected.
- Native `export.rs` sits at its 1349 baseline; S3b's +1 line uses the hotfix margin. Step 0 measures it. If the test refuses, S3b reports it instead of raising the cap.
- P3-03's finding click reusing `Ask::Open` is still an assumption (section 3.4); S6 step 0 checks it.
- A changed defaults-folder preference while a difficulty is soloed is not handled; the next re-run fixes it.

### 8.5 S1 result (2026-12-04, R-P3-04-S1)

- `crates/dawsu-audio/tests/exclusive_schedule.rs`: 3 tests compare a reloaded harness against a fresh B-only harness (tolerance 1e-6). All passed at once: no engine change was needed. A temporary A+B-summed oracle failed, so the tests catch summing.
- The optional `#[ignore]` FX-tail-across-reload test (R4) was left out: it needs a custom `AudioEffectProcessor`. R4 stays checked only by ear in S6 manual step 3 (reverb strip on).
- Not pinned: `Command::Load` does not reset the master limiter envelope (`crates/dawsu-audio/src/lib.rs:1524-1541`), so after a loud A, B can be gain-reduced for about 50 ms. Test levels stay below the 0.89 ceiling. Listen for it in S6 step 3.
