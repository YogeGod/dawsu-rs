# P3-05: Continuous volume automation, Group editing and the minimal green-line rasterizer (plan)

Status: **decided 2026-12-04; /plan-review Changes requested, fixes folded in as section 8 (Revision 1). The owner settled OD1-OD10 as recommended (option A). The owner answered OD11 (Export and Copy volumes, section 8.5) on 2026-12-04: A, Copy keeps a curve target's own volumes.** S0, S1a and S3 are done on track branches. On `main`, `volume_raster.rs` and `volume_group.rs` exist but are not declared in `lib.rs`. S0's `level_at` and the probe test are missing on `main`; `green_line_text.rs` exists but is not declared in `lib.rs`. S1b, S2 and S4-S7 are queued. Plan entry PL-P3-05. **Section 8 supersedes sections 2-5 and 7 where they differ.**
Date: 2026-12-04. Baseline: `main` @ `4254bb0`. Ledger: `roadmap-tasks.json` P3-05 (crates `dawsu-native`, `dawsu-osu-format`, `dawsu-application`; verify `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace`, `cargo check --workspace --no-default-features --message-format=short`; `passes: false`, no acceptance criteria yet, so this plan supplies them).
Spec source: vault `research/dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code Edition).md`:
- §8 FEAT-04, "Continuous Volume Automation & Group Editing (`G`)" (L401-404);
- the overview acceptance line (L438);
- WF-01 spec item 4, "Automatic Minimal Green-Line Compilation" (L282), and its acceptance (L283).

Builds on P3-02 (`docs/plans/2026-12-04-p3-02-mapset-overview.md`, §8 Revision 1 wins) and sits beside P3-03 and P3-04, whose plans hand the `Vol` lanes, Group editing and the rasterizer to P3-05 (P3-02 L20, P3-04 L30).

## 1. Goal and non-goals

**Goal.** In the Mapset overview, each difficulty row can unfold a **volume curve** (`Vol`). The mapper draws the curve by hand, point by point. dawsu! writes it into that difficulty as **the fewest green-line volume changes** that make every covered sound play at the curve's volume. Concretely:
1. **Curve lane.** Click to add a point, drag to move it, right-click to delete, double-click to switch between Ramp and Step. 0-100 % display; saved volumes are 5-100 %. One undo step per gesture.
2. **Group editing.** With Group on, an edit on one row also applies to the other difficulties' curves:
   - **Absolute** mode gives the same curve on every row;
   - **Relative** mode applies the same change in dB to each row, which keeps an Easy row quieter than an Expert row.
3. **Rasterizer.** A pure function in `dawsu-hitsounding` turns one difficulty's curve and its compiled file into a patched file. It edits the volume field of existing green lines, adds a green line only where the volume must change between two sounds, never adds two green lines on the same millisecond, never touches a red line and never changes a 5 % slider-end mute. Its output is checked against osu!lazer with the oracle.
4. **Writing.** Curves reach the `.osu` files only through a reviewed write with backups ("Write volume curves…"), and through Export for targets that have a curve (OD3).

**Product guardrail (osu! RC, AGENTS.md guardrail 2).** The curve is mapper input: every point is placed by hand. The rasterizer is an encoder, like compile. It turns hand-drawn values into file fields at the times of **existing hit objects**. It never reads audio, never detects onsets, and never creates, moves or deletes a hit object. It never changes which sample plays (set, index, additions, file name). Section 3.6 lists the checks that enforce this.

**Non-goals.**
- Bezier tension and other curve shapes (OD6). This slice keeps Ramp (linear) and Step, the two kinds that exist today (`volume_envelope.rs:18-24`).
- Removing mapper green lines. "Minimal" means the rasterizer adds the fewest lines it needs. Existing redundant lines go only through the existing clean-up (`cleanup.rs:20`, preference `clean_redundant_greenlines`, default off at `preferences.rs:207`). This matches the dictionary: green lines are never removed as part of a save.
- A curve in the editor timeline's Volume drawer. `apps/native/src/timeline.rs` is at its 1950 ratchet (`tests/architecture.rs:29`). This is proposed for a later slice.
- Keysound (mania) velocity automation, taiko, catch and mania difficulties. Decompile refuses those modes (`rules.rs` `Answer::UnsupportedMode`, `rules.rs:129-136`), so their rows show no `Vol` lane.
- Changing the existing Shared Base "Volume" tab and Export's "Apply volume envelope" option (the Scale meaning, section 2.2). OD9 decides whether it is fixed or retired later.
- Slider tick volumes as a target. Ticks play whatever volume is in force (section 3.3).

> Revision 1: a Write is one-way and clearing a curve restores nothing (section 8.1 M4); curve values have a 6 % floor (M1).

## 2. Current state (verified 2026-12-04 on `4254bb0`)

### 2.1 A volume curve already exists, and it scales green lines
- `crates/dawsu-hitsounding/src/volume_envelope.rs` (326 lines, about 250 non-test):
  - `VolumeEnvelope { points: Vec<VolumePoint { time_ms, volume: u32, curve: CurveKind } > }` with `CurveKind::{Linear, Step}`, serde camelCase (`:16-43`).
  - `new` clamps to 5..=100 and keeps the last point on equal times (`:48-60`); `upsert`, `remove_at`, `toggle_curve_at` (`:68-100`).
  - `at(t)` holds the first point's value before the curve and the last point's value after it (`:103-123`). Empty means 100 % everywhere.
  - `scale(base, t) = round(base * at(t) / 100)`, clamped to 5..=100 (`:129-135`).
- `apply_envelope_to_osu(file, envelope)` (`:148-226`) is the only place a curve reaches a file.
- Re-exported for the app and UI at `crates/dawsu-application/src/lib.rs:89`.

### 2.2 Defects in `apply_envelope_to_osu` that decide this design
1. **It is not idempotent (suspected, S0 proves it).** Step 1 rescales every existing timing line in place (`:157-165`). Export runs it on the planned target file (`crates/dawsu-application/src/export.rs:781-800`). That file is Copy's patch of the **on-disk** target (`output.rs` `export_report` -> `copy_after`; Copy rewrites existing target moments only, P3-03 §2.2). A green line scaled by the last Export is on disk, so the next Export scales it again (100 -> 50 -> 25).
2. **It is inert on hits that carry their own volume.** Compile writes a circle's and a spinner's volume on the object line (`compile.rs:6-9`, `:445-446`). osu! then ignores the green line's volume for that object. `verify_envelope_preserved` (`verify.rs:163-168`, `:227`) accepts any 5-100 % volume, so nothing reports this.
3. **It edits red lines.** Step 1 loops over all timing points, red ones included (`:159-165`). The dictionary says "dawsu! writes green lines; it never writes red lines", and `remove_green_line` refuses red lines (`osu-format/src/file.rs:744-753`).
4. **It rewrites 1-4 % lines.** `scale` clamps every result to 5 (`:131`, `:134`). A mapper's 3 % line under a 100 % curve becomes 5 %.
5. **It misses sounds.** New lines are placed only at object start times (`:181-187`). Slider repeats, tails and spinner ends are not candidates. It also adds a line at every curve point, even with no sound near it (`:179`).
6. **It hard-codes the meter to 4** in added lines (`:216`). Compile copies the meter in force (`compile.rs:692-694`).

### 2.3 Where curves live and who calls them
- Stored in the Shared Base file `projects/base-<hash>.json` (`base_layer.rs:269-272`): `volume_envelope` (shared) and `volume_envelopes_by_diff` (keyed by lower-case file name), `#[serde(default)]` (`base_layer.rs:113-122`). The struct has no `deny_unknown_fields`.
- `Application::shared_base_volume_envelope(diff)` reads the file from disk **on every call** (`base_layer.rs:1144-1165`). `shared_base_set_volume_envelope` writes it, with **no undo** (`:1169-1194`).
- Callers:
  - Export (`export.rs:722-738`, applied at `:781-840`, with pre- and post-verification);
  - Shared Base "apply to all diffs" (`base_layer.rs:930-935`);
  - the Shared Base dialog's Volume tab, a 110 px canvas over the song with click-to-add, a Step/Ramp switch and a point list (`apps/native/src/shared_base.rs:275-371`).
- Smoke coverage: `apps/native/src/smoke_tests/shared_base_sound_sets.rs:102-113`.

### 2.4 What the rasterizer can build on
- **The rules object** is `rules::answer(file, folder_files) -> Answer::Objects(Vec<ObjectAnswer>)` (`rules.rs:138`). Each object gives its lookup time and in-force sample point (`:114-127`). Sliders give `node_lookup_times`, parts (head, ticks, repeats, tail) and body samples (`:82-104`). Every `Sample` carries lazer's volume (`:57-62`). It is checked against lazer by `crates/dawsu-hitsounding/tests/oracle.rs` (`:53` compares each sample's volume).
- **Control points.** `ControlPoints::from_file`, `sample_point_at`, `difficulty_point_at`, `offset_for` (`lazer/control_points.rs:69-207`), and `CONTROL_POINT_LENIENCY = 5.0` (`:15`).
- **Green-line text.** Compile builds a full green line from the values in force, meter and effects included (`compile.rs:692-697`). The helpers are `points_at_or_before` (`:705`), `beat_length_text` (`:722`), `meter_and_effects` (`:732`) and `time_text` (`:747`). These are private helpers in a 749-line file with no test module (cap 800).
- **File patching.**
  - `OsuFile::set_field(line, index, text)` patches one field and leaves the rest of the line byte-identical (`file.rs:562`).
  - `insert_green_line(text)` inserts after the last timing line at or before its time (`file.rs:730-734`).
  - `ChangeSummary` (`file.rs:166-190`) feeds the existing change review.
- **Verification.** `verify_compiled_osu` and `verify_envelope_preserved` (`verify.rs:163`). The second allows only volume differences between pre- and post-hits.
- **Write path.** `output::WritePlan` (`output.rs:1210`), `PlannedFile::replace_file` (`:846`), `WritePlan::apply` with backups and roll-back (`:1646`; P3-03 §2.3).
- **Volume floor.** `SAVED_VOLUME_FLOOR = 5` and `saved_volume` (`rules.rs:25`, `:42-44`). The R15 rule: never push a sound already under 5 % lower, and keep 0 % as it is (archived plan `docs/plans/archive/2026-12-02-cubase-volume-smart-controls.md` §3).
- **Crate direction.** `dawsu-hitsounding` depends on `dawsu-osu-format` (`crates/dawsu-hitsounding/Cargo.toml:11`), not the other way round. The rules object and control points cannot be used from `dawsu-osu-format`. `osu-format/src/file.rs` is at its 978 ratchet (`tests/architecture.rs:60`).

### 2.5 Mapset overview (P3-02), as merged and as planned
- Merged: `crates/dawsu-application/src/mapset_overview.rs` (340 lines) holds the domain types `DiffSummary`, `MapsetOverview`, `order_rows`, `kiai_intervals`. Its module doc says the worker job and the accessor come in a later slice (`:1-4`). The module is `pub` (`lib.rs:61`).
- Not merged: the worker job (P3-02 §8.3 S1), the native panel `apps/native/src/mapset_overview.rs` with one texture per row (S2), and the click handling and read-only guard (S3, test `overview_never_edits`). **Every UI slice here depends on them.** P3-04 adds the `S` solo button to the same row header.

### 2.6 Keys
- `G` is Zoom out: `crates/dawsu-editor/src/editing_commands.rs:93-97`, pinned by `apps/native/src/smoke_tests/zoom_sliders.rs:140-155`. It is also a home-row tap slot (`apps/native/src/input.rs:56`) and the Grab tool's label (`timeline_ux.rs:389`). A bare `G` for Group editing would collide (OD4).

### 2.7 Size limits (`crates/dawsu-application/tests/architecture.rs:16-60`)
These are the legacy ceilings: the listed value + 25. New files have an 800 non-test LOC cap.
- At or near the ceiling, so **no growth**:
  - `crates/dawsu-application/src/lib.rs` (1199; P3-02 spends the last line, P3-03 §2.7);
  - `apps/native/src/lib.rs` (1435);
  - `crates/dawsu-application/src/export.rs` (1089);
  - `base_layer.rs` (1488);
  - `output.rs` (2378);
  - `timeline.rs` (1950);
  - `osu-format/src/file.rs` (978).
- `crates/dawsu-hitsounding/src/compile.rs`: 749 lines, all non-test, so about 50 lines of room. S0 moves the green-line text helper out.
- Room: `volume_envelope.rs` (about 250 non-test), `mapset_overview.rs` (340), `apps/native/src/shared_base.rs` (about 490 non-test), `crates/dawsu-hitsounding/src/lib.rs` (32).

### 2.8 Oracle
- Hand-made cases are in `tests/fixtures/oracle-cases/` (5 maps plus a README). Their results are in `tests/fixtures/lazer-oracle/oracle-cases/*.json`.
- `the_hand_made_slider_velocity_cases_match_lazer` asserts `oracle_case_files().len() == 5` (`crates/dawsu-hitsounding/tests/oracle.rs:161`). Adding cases means updating that number and committing the regenerated JSON in the same change (`tools/lazer-oracle/README.md`).
- The oracle covers lazer only. Stable uses the same 5 ms leniency (dictionary, "Control-point leniency"). The 5 % floor is where stable differs, and saved curve volumes never go under 5.

## 3. Design

```mermaid
flowchart TD
  subgraph HS["crates/dawsu-hitsounding (pure, no I/O)"]
    VE["volume_envelope.rs\nVolumeEnvelope + level_at(t) span-only"]
    VG["volume_group.rs (new)\nCurveEdit, apply_group(Absolute | Relative)"]
    GT["green_line_text.rs (new, moved from compile.rs)"]
    VR["volume_raster.rs (new)\nrasterize(file, curve, folder) -> Raster"]
    RU["rules::answer (lazer-checked)"]
    VF["verify_envelope_preserved"]
    VE --> VR
    GT --> VR
    RU --> VR
    VR --> VF
  end
  subgraph APP["crates/dawsu-application"]
    ST["mapset_overview/volume_curves.rs (new)\nVolumeCurvesState: curves by diff, group, history, revision\nvolume-curves-HASH.json via safe_write"]
    WR["mapset_overview/volume_write.rs (new)\nplan_volume_write -> WritePlan review -> apply with backups"]
    EX["export/volume_curves.rs (new)\nExport hook: rasterize targets that have a curve"]
    ST --> WR
    ST --> EX
  end
  subgraph NAT["apps/native"]
    LN["mapset_volume_lane.rs (new)\nVol fold, draw, point gestures"]
    HD["overview header: Group on/off, Absolute | Relative, Write volume curves…"]
  end
  VG --> ST
  VR --> WR
  VR --> EX
  LN -->|"volume_curve_edit(diff, CurveEdit) on release"| ST
  HD -->|"write_volume_curves(diffs)"| WR
  WR -->|"output::WritePlan::apply"| DISK[(".osu files, backups in %LOCALAPPDATA%")]
  ORACLE["tools/lazer-oracle\ntests/fixtures/oracle-cases/raster-*.osu"] -.->|"checks"| VR
```

### 3.1 What a curve means (OD1 = A, recommended)
A P3-05 curve is a **level**: inside its span, a covered sound plays at `round(level_at(t))` %, clamped to 5..=100.
- **Span.** The span runs from the first point to the last point (OD10 = A). Outside the span, nothing changes.
- **Function.** `level_at(t) -> Option<f64>` is new and returns `None` outside the span. It reuses the `at` interpolation (`volume_envelope.rs:103-123`).
- **Why a level.**
  - Writing it twice gives the same bytes, which fixes defect 1 by construction.
  - Relative group mode ("dB deltas between diffs", spec L403) only makes sense between absolute levels.
  - It matches the spec's "0 %-100 % envelope".
- **Data.** A curve is stored as the existing `VolumeEnvelope` type in a new file (OD8 = A), so the old Shared Base envelopes, which mean Scale, are never read as levels.

### 3.2 Which sounds a curve covers
The rasterizer lists every sound with `rules::answer` on the compiled file:
- circles and spinner ends: one sound at the object's lookup time;
- a slider's head and body: one unit, because the body reads at start + 6 ms and the head at start + 5 ms (dictionary, "Slider body");
- slider repeats and tails: their `node_lookup_times`;
- ticks: these are "don't care". They play whatever is in force (section 1).

Each sound is placed in one class:

| Class | Rule | Rasterizer action |
|---|---|---|
| **Frozen** | in-force line volume <= 5 (the 5 % slider-end mute), or the sound is silent | never changed. Its line is never edited, and nothing is inserted between that line and the next one |
| **Own volume** | a circle or spinner whose hit-sample volume part is > 0, read the way compile reads it (`compile.rs:417`, `:445`) and cross-checked against `rules::answer`, whose played volume must equal it. A slider is never in this class: lazer ignores a slider's own hit-sample volume (dictionary, "Hit sample"), so its head and body read the line | OD2 = A: inside the span, rewrite the whole `normal:addition:index:volume:file` field with only the volume part changed. Compile rewrites this field the same way (`compile.rs:461-470`: field 5 on a circle, field 6 on a spinner). No green line is added. Outside the span, leave it |
| **Node entry volume** | a slider node entry that holds its own volume (3-5 part entry) | frozen and reported. Compile refuses to change such an entry (`compile.rs:567-576`, ADR 0042 writes node volumes only on green lines), and a green line cannot override it |
| **Line-reading, in span** | reads the green line's volume | target = curve level at the **moment's** time |
| **Line-reading, outside span** | reads the green line's volume | target = its current volume, so it is restored after the span |

> Superseded in part by section 8.1 (M1 6 % floor, M2 sounds before the first timing line) and 8.2 (m4 own volume <= 5 and Hold objects are Frozen; m5 "silent" means "no samples" and is don't-care).

### 3.3 Minimal placement (pure, per difficulty)
1. Collect the timing lines in lazer order (red before green at equal times, `cleanup.rs:24-28`). **Every** timing line, red or green, starts a **segment** that runs until the next timing line. A sound belongs to the segment of the last line at or before its lookup time (`ObjectAnswer.lookup_time`, `SliderAnswer.node_lookup_times`; these include the 5 ms leniency and the format offset, `offset_for`, so a written line's raw time is `x - offset`). A segment whose line is frozen (<= 5 %) is skipped whole.
2. Inside each segment, take the line-reading sounds in time order and group them into **runs** of equal target.
3. For the first run of a segment whose target differs from the segment line's volume:
   - if the line is green: set its volume field (edit, nothing added);
   - if the line is red: insert one green line at `x = max(first sound's object time, red line's time)`. A green line before the red line would lose to it. This follows ADR 0069, which puts compile's line just after a mapper's line that sits between the object time and the lookup. A green line on the red line's own millisecond is allowed and wins (oracle case `at-red-and-green-pair.osu`).
4. Between two runs inside a segment, insert **one** green line in the window `(previous sound's lookup, next run's first lookup]`. Use the next run's object time if it falls in the window, otherwise the latest whole millisecond in the window. Sounds 1-5 ms apart therefore still get a line, just after the earlier sound's lookup. If the window holds no whole millisecond (lookups under 1 ms apart), the later sound keeps its current volume and is reported as `TooClose`. It is never forced.
5. An inserted line copies the sample set, index, slider velocity (beat length), meter and effects in force. It uses the text helper moved out of compile in S0, which fixes defect 6.
6. There are never two green lines on one millisecond:
   - before inserting at time `x`, if a green line already sits at `x`, that line starts its own segment, and step 3 edits it instead;
   - a green line on a red line's millisecond is allowed. This is the standard osu! pattern, pinned by oracle case `at-red-and-green-pair.osu`.
7. Red lines are never written, which fixes defect 3. Lines of 1-4 % are never rewritten because they are frozen, which fixes defect 4.

> Superseded in part by section 8.1 M2 (new step 0), M4 (fixed-point rules F1-F4) and 8.2 m1-m3 (step 4 placement, whole-ms times, head/body split).

**Optimality claim (scoped).** With existing lines kept, every change of target between two consecutive line-reading sounds in a segment needs at least one line. Step 4 adds exactly one per change, and step 3 adds none where an existing green line can carry the run. So the rasterizer adds the fewest lines possible **without removing mapper lines**. Plateaus collapse because equal rounded targets form one run.

**Output.** `Raster { file, added, edited_lines, edited_objects, too_close: Vec<f64>, frozen: usize, own_volume: usize }`.

**Self-check before returning.** Run `rules::answer` on the output:
- every in-span line-reading sound and every own-volume sound plays its target, except reported `TooClose` sounds;
- every frozen, node-entry and out-of-span sound plays what it played before;
- slider ticks are exempt. They are don't-care (section 3.2, R10) and may change when a run boundary falls inside a slider.

Then run `verify_envelope_preserved(pre, post)`. A failure returns `Err` and writes nothing.

### 3.4 Group editing (pure, `volume_group.rs`)
- `CurveEdit` is one of:
  - `Add { time_ms, volume, curve }`
  - `Move { from_ms, to_ms, volume }`
  - `Remove { time_ms }`
  - `Toggle { time_ms }`
  - `Clear`
- `apply_group(edit, source: &str, curves: &mut BTreeMap<String, VolumeEnvelope>, group: Option<GroupMode>)`:
  - Group off: apply the edit to `source` only.
  - **Absolute**: apply the edit to `source`, then copy `source`'s whole curve to every grouped difficulty (spec L403: an identical curve).
  - **Relative** (OD5 = A): take `r = new / old` at the edited time on `source`, where `old` is `source.level_at(t)` (or 100 before any curve). Each other difficulty gets a point at that time with `clamp(round(its_level_at(t) * r), 5, 100)`. Its own other points stay. `Remove` and `Toggle` act only on rows that have a point at that time; `Clear` clears all rows.
- The grouped rows are every row of the open mapset with a supported mode. Group state (on/off and mode) lasts for the session only.

> Relative mode is redefined in section 8.1 M7; every clamp is 6..=100 (M1).

### 3.5 Application state and writing
- **State.** `crates/dawsu-application/src/mapset_overview/volume_curves.rs` (new, about 350 LOC), declared from `mapset_overview.rs`. It adds no line to `lib.rs`. The struct that owns it must survive row refreshes, so it sits beside `MapsetOverview`, not inside a row. S4 step 0 picks the owner, the P3-02 overview state or another `pub(crate)` holder, and checks `async_jobs.rs` (ceiling 887) for room. If there is no room, extract first. It holds:
  - `VolumeCurvesState { folder, curves: BTreeMap<String, VolumeEnvelope>, group: Option<GroupMode>, history: Vec<BTreeMap<..>> (cap 100), redo, revision, loaded }`;
  - `volume_curves()`, `volume_curve_edit(diff, CurveEdit)` (one history entry, then persist, then `bump_view_revision()`), `volume_curve_undo/redo`, `set_group_editing(Option<GroupMode>)`.
- **Storage (OD8 = A).** `projects/volume-curves-<hash>.json`, with the hash from `project::path_digest` (`project.rs:539`), written through `dawsu_foundation::safe_write`. It is read **once per folder change**, inside the P3-02 overview job (off the UI thread). Until then the lane shows "Loading". No per-frame disk read: this fixes the `base_layer.rs:1144` pattern for the new data.
- **Write (OD3 = A).** `crates/dawsu-application/src/mapset_overview/volume_write.rs` (new, about 300 LOC) provides `plan_volume_write(diffs)`:
  - **reads** each difficulty from disk and runs `rasterize`;
  - **builds a `WritePlan`** shown in the existing change review (`apps/native/src/prompts.rs:157`), listing green lines added and edited and object lines changed per difficulty;
  - **applies** with backups through `WritePlan::apply`;
  - **refuses a dirty open difficulty** with "Save or discard changes first".
- **Export hook.** `crates/dawsu-application/src/export/volume_curves.rs` (new) is called from `export.rs` in place of the envelope block (`:781-840`). It moves that block out unchanged (Scale, OD9) and adds:
  - **Reading.** The Export worker reads `volume-curves-HASH.json` itself, on the Export thread. It never uses the overview state, because P3-02 runs no jobs while the panel is hidden.
  - **Precedence.** A target with a Level curve is rasterized after compile, and its legacy Scale envelope is skipped. The Export review says so for that target. A target without a Level curve takes the legacy path, unchanged.
  - **Checkbox.** The existing "Apply volume envelope" checkbox (`apps/native/src/export.rs:1071`) gates both. Its label stays.

  `export.rs` has a net line change of 0 or less.
- **Overview read-only guard.** P3-02's `overview_never_edits` stays and is extended: curve edits write only `volume-curves-<hash>.json`, never an `.osu`.

> Superseded in part by section 8.1 M3 (Export and Copy volumes, OD11), M5 (worker planning, coalesced background persist), M6 (file format and corrupt files), M8 (volume-only `WritePlan` in `output/volume_plan.rs`) and 8.2 m7.

### 3.6 RC guard, by construction
1. Curve points come only from pointer gestures and typed values. No code path derives a point from audio, stems, waveform or onsets. A test scans `volume_raster.rs` and `volume_group.rs` and asserts they depend only on `rules`, `volume_envelope`, `lazer::control_points` and `dawsu_osu_format`.
2. The rasterizer is evaluated only at times of existing objects (section 3.2). "Onset" in the spec means a hit-object time, never an audio onset.
3. Post-conditions:
   - the hit-object count and every object's time are unchanged;
   - `verify_envelope_preserved` holds, so only volumes differ;
   - sample sets, indexes, additions and file names are unchanged.

   A failure aborts the write.
4. Group editing changes only the mapper's own curves for the open mapset, only while Group is on, and nothing reaches a file before the reviewed write.

### 3.7 Native
- **Lane.** `apps/native/src/mapset_volume_lane.rs` (new, about 450 LOC). Each row header gets a `Vol` toggle; P3-02 owns the header and P3-04 adds `S`, so a 1-3 line hook goes into P3-02's `mapset_overview.rs`. The folded-out lane is 48 px tall, uses the row's time axis, and draws:
  - grid lines at 0/50/100;
  - the polyline: Step as a hold then a vertical jump, Ramp as a straight segment;
  - points as 4 px circles;
  - a faint band for the span.
- **Gestures.** The preview stays in native state and is sent on release as one `CurveEdit`:
  - click on empty lane: add a point (time snaps with the existing `apps/native/src/snap.rs` when snapping is on; volume from y, clamped 5..=100);
  - drag a point: move it (`Shift` locks the time);
  - right-click: remove;
  - double-click: Ramp/Step;
  - `Escape` during a drag: cancel.
- **Undo.** The lane header has Undo and Redo buttons for curve history. The global `Ctrl+Z` stays with the document, because P3-05 does not change the keymap.
- **Header.** The overview header gets:
  - a `Group` toggle (OD4 = A). It is a button, plus a bindable command `toggleGroupEditing` with no default key **only if** S7 step 0 finds room in the command files; otherwise the button alone;
  - an `Absolute | Relative` switch, shown when Group is on;
  - a "Write volume curves…" button, enabled when any curve is non-empty. If nothing would change, the plan step says "Nothing to write";
  - an AccessKit label on every control.

> Native file paths, the 6..=100 lane range and the click rule changed in section 8.2 (m10) and 8.3 (S6, S7).

## 4. Tasks (queue-ready slices)

> **Superseded by section 8.3.** Kept for the record.

Every slice is one branch and one PR, done test-first. During the work, run the targeted tests. Before handoff, run `node tools/verify-handoff.mjs --auto` once, then `/ready-review` with a READY comment on the PR.

Every slice also runs:
- `cargo test -p dawsu-application --test architecture`;
- the ledger's `cargo check --workspace --no-default-features --message-format=short`.

A slice touches only the files under its **Owns** line, plus `tests/architecture.rs` when a split ratchets a ceiling down.

**S0: probe and helper extraction (`dawsu-hitsounding`, `dawsu-application`), D about 45 min, effort medium. No dependencies; can start now.**
- Owns:
  - `crates/dawsu-hitsounding/src/green_line_text.rs` (new);
  - `crates/dawsu-hitsounding/src/compile.rs` (lines move out only);
  - `crates/dawsu-hitsounding/src/lib.rs` (one `mod` line);
  - `crates/dawsu-application/src/tests/volume_curve_probe.rs` (new) and its `mod` line in `crates/dawsu-application/src/tests/mod.rs`.
- Step 0: measure the non-test LOC of `compile.rs`, `export.rs`, `mapset_overview.rs` and `crates/dawsu-application/src/lib.rs` with the architecture test. Record the headroom in the PR.
- Add the `#[ignore]` probe `legacy_envelope_export_twice_compounds` in `crates/dawsu-application/src/tests/volume_curve_probe.rs`. It exports twice with a 50 % Step envelope and prints the green-line volumes after each run. Record the result in the PR for OD9.
- Move compile's green-line text helpers (`compile.rs:705-760`: `points_at_or_before`, `beat_length_text`, `meter_and_effects`, `time_text`) into `crates/dawsu-hitsounding/src/green_line_text.rs` as `pub(crate)` free functions that take the format offset (three of them are `Context` methods today), with no behaviour change.
- Tests: the existing compile tests and `crates/dawsu-hitsounding/tests/copy_snapshot.rs` stay green and unchanged. New unit test `green_line_text_copies_meter_effects_and_velocity_in_force`.
- Acceptance: compile output is byte-identical on the save pack, and the probe result is in the PR.
- Verify: `cargo nextest run -p dawsu-hitsounding`; `cargo test -p dawsu-application --lib legacy_envelope_export_twice_compounds -- --ignored --nocapture`.

**S1: the rasterizer (`dawsu-hitsounding`), K about 120 min, effort high. Needs S0 and owner answers OD1, OD2, OD10.**
- Owns:
  - `crates/dawsu-hitsounding/src/volume_raster.rs` (new);
  - `crates/dawsu-hitsounding/src/volume_envelope.rs` (`level_at` only);
  - `crates/dawsu-hitsounding/src/lib.rs` (one `pub mod` line);
  - `crates/dawsu-hitsounding/tests/volume_raster.rs` (new, save-pack test).
- Add `level_at` (span-only) to `volume_envelope.rs`. Add `volume_raster.rs` with `rasterize(file, curve, folder_files) -> Result<Raster, RasterError>` as in sections 3.2-3.3, including the self-check. Add one `pub mod` line in `lib.rs`.
- Red-first tests (unit, in `volume_raster.rs`):
  - `level_at_is_none_outside_the_span`
  - `flat_curve_over_one_green_line_edits_that_line_and_adds_none`
  - `rasterize_twice_gives_identical_bytes`
  - `ramp_over_eight_circles_adds_one_line_per_volume_change_only`
  - `plateau_adds_no_line`
  - `red_line_is_never_written_and_a_green_line_is_added_at_the_first_sound`
  - `red_line_between_object_time_and_lookup_gets_green_line_on_or_after_it` (ADR 0069 case)
  - `sounds_three_ms_apart_still_get_their_own_targets`
  - `never_two_green_lines_on_one_millisecond`
  - `five_percent_slider_tail_mute_is_unchanged`
  - `three_percent_mapper_line_is_unchanged`
  - `slider_head_and_body_get_one_line`
  - `slider_repeat_and_tail_get_their_own_target`
  - `spinner_end_is_covered`
  - `sound_after_the_span_gets_its_old_volume_back`
  - `own_volume_circle_gets_its_field_set_and_no_line`
  - `own_volume_spinner_gets_field_6_set`
  - `slider_own_hit_sample_volume_is_ignored_and_head_reads_the_line`
  - `node_entry_with_own_volume_is_frozen_and_reported`
  - `tick_volume_changes_do_not_fail_the_self_check`
  - `inserted_line_copies_sample_set_index_velocity_meter_and_kiai`
  - `sounds_under_one_ms_apart_report_too_close_and_keep_volume`
  - `untouched_lines_stay_byte_identical`
  - `object_count_times_and_samples_are_unchanged`
  - `taiko_file_is_refused`
  - `empty_curve_changes_nothing`
  - `volume_raster_reads_no_audio` (section 3.6 item 1: the source's `use` lines name only `rules`, `volume_envelope`, `green_line_text`, `lazer::control_points`, `verify` and `dawsu_osu_format`)
- Acceptance: all tests green. The self-check passes on every save-pack map under a test curve (`every_save_pack_map_rasterizes_and_self_checks`).
- Verify: `cargo nextest run -p dawsu-hitsounding`; `cargo clippy -p dawsu-hitsounding --all-targets -- -D warnings`.

**S2: oracle cases for the rasterizer, K about 100 min, effort high. Needs S1.**
- Owns:
  - `tests/fixtures/oracle-cases/raster-*.osu` (new, 4 files) and the README there;
  - `tests/fixtures/lazer-oracle/oracle-cases/raster-*.osu.json` (generated);
  - `crates/dawsu-hitsounding/tests/oracle.rs` (count and one new test);
  - `crates/dawsu-hitsounding/tests/volume_raster.rs` (golden test).
- Add 4 hand-made inputs and rasterize each with a fixed curve: circles under a ramp, a slider with a 5 % tail mute, a red line inside the span, own-volume circles. Commit the outputs as `tests/fixtures/oracle-cases/raster-*.osu` and update the README. Run `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases` and commit the JSON in the same commit.
- Tests:
  - update `oracle_case_files().len()` from 5 to 9 (`oracle.rs:161`) so `the_hand_made_slider_velocity_cases_match_lazer` covers the new files;
  - new `rasterized_cases_play_curve_volumes_in_lazer`: every covered sound's lazer volume equals the curve target, and every frozen sound's volume is unchanged;
  - new `rasterizer_output_matches_committed_oracle_inputs`: re-rasterizing gives the committed bytes.
- Acceptance: lazer agrees on every sample of the 4 cases.
- Verify: the oracle command above; `cargo nextest run -p dawsu-hitsounding --test oracle`.

**S3: group editing (`dawsu-hitsounding`), D about 50 min, effort medium. No dependencies; can start now. OD5 must be answered before it merges.**
- Owns: `crates/dawsu-hitsounding/src/volume_group.rs` (new); `crates/dawsu-hitsounding/src/lib.rs` (one `pub mod` line).
- Add `volume_group.rs` with `CurveEdit` and `apply_group` as in section 3.4.
- Tests:
  - `group_off_edits_only_the_source`
  - `absolute_gives_identical_curves`
  - `relative_keeps_the_db_offset_between_rows`
  - `relative_clamps_to_five_and_hundred`
  - `relative_before_any_curve_uses_100`
  - `remove_and_toggle_skip_rows_without_that_point`
  - `clear_clears_every_grouped_row`
  - `volume_group_reads_no_audio`
- Acceptance: one edit on one row gives the expected curves on every row for both modes, and no row leaves 5..=100.
- Verify: `cargo nextest run -p dawsu-hitsounding volume_group`; `cargo clippy -p dawsu-hitsounding --all-targets -- -D warnings`.

**S4: curve state, storage and undo (`dawsu-application`), K about 110 min, effort high. Needs S3, the P3-02 worker job merged (P3-02 §8.3 S1 job part, which the P3-04 log calls S1b), and OD8.**
- Owns:
  - `crates/dawsu-application/src/mapset_overview/volume_curves.rs` (new);
  - `crates/dawsu-application/src/mapset_overview.rs` (one `mod` line and the state field);
  - the overview job's load hook in whichever file P3-02 put it (step 0 names it).
- Step 0: check that P3-02's merged job reads per folder change off the UI thread. Pick the owner of `VolumeCurvesState` (section 3.5) and measure that file's headroom. Record any drift in the PR.
- Add `mapset_overview/volume_curves.rs` as in section 3.5. Load the curves in the overview job and persist with `safe_write`.
- Tests:
  - `curves_load_once_per_folder_change_not_per_frame`
  - `edit_persists_and_bumps_view_revision`
  - `one_gesture_is_one_undo_step`
  - `undo_redo_restore_all_grouped_rows`
  - `history_is_capped_at_100`
  - `folder_change_drops_state_and_history`
  - `missing_or_corrupt_file_gives_empty_curves_and_a_status`
  - `curve_edit_never_writes_an_osu_file`
  - `shared_base_envelopes_are_not_read_as_levels`
  - `state_survives_row_refresh`
- Acceptance: edits, undo and redo work without the UI and survive a row refresh. The curves file is the only file written. No disk read happens on the UI thread.
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; `cargo clippy -p dawsu-application --all-targets -- -D warnings`; the architecture test.

**S5: write path and Export hook (`dawsu-application`), K about 120 min, effort high. Needs S1, S2, S4 and OD3, OD9.**
- Owns:
  - `crates/dawsu-application/src/mapset_overview/volume_write.rs` (new);
  - `crates/dawsu-application/src/export/volume_curves.rs` (new);
  - `crates/dawsu-application/src/export.rs` (the block moves out; net lines <= 0);
  - `crates/dawsu-application/src/mapset_overview.rs` (one `mod` line).
- Step 0 (about 15 min):
  - find the `WritePlan` constructor that Copy uses (`output.rs:1210` onward);
  - check what happens to the open document when its file is rewritten (OsuWatch reload). If no clean reload exists, exclude the open difficulty and say so in the review.
- Add `mapset_overview/volume_write.rs` and `export/volume_curves.rs`. Move the envelope block out of `export.rs` unchanged.
- Tests:
  - `write_volume_curves_shows_review_and_writes_nothing_before_apply`
  - `write_makes_backups_first`
  - `second_write_changes_nothing`
  - `dirty_open_diff_is_refused`
  - `failed_self_check_writes_nothing`
  - `export_with_level_curve_is_idempotent`
  - `export_without_level_curve_is_byte_identical_to_before`
  - `write_never_adds_moves_or_removes_objects`
  - `export_reads_curves_file_itself_while_overview_hidden`
  - `level_curve_wins_over_scale_envelope_for_that_target`
  - `apply_volume_envelope_off_skips_level_curves_too`
  - `write_with_no_changes_says_nothing_to_write`

  Run each with `clean_redundant_greenlines` on and off.
- Acceptance:
  - nothing is written before the review is applied;
  - backups exist before the first write;
  - a second write and a second Export change no byte;
  - Export without a Level curve gives the same bytes as before S5.
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; `cargo nextest run -p dawsu-application export`; `cargo clippy -p dawsu-application --all-targets -- -D warnings`; the architecture test.

**S6: `Vol` lane (`dawsu-native`), K about 120 min, effort medium. Needs S4 and P3-02 S2 and S3 merged.**
- Owns:
  - `apps/native/src/mapset_volume_lane.rs` (new);
  - P3-02's `apps/native/src/mapset_overview.rs` (a 1-3 line hook in the row header and row layout);
  - `apps/native/src/smoke_tests/mapset_volume_lane.rs` (new) and its `mod` line in `smoke_tests/mod.rs`.
- Step 0: measure P3-02's native `mapset_overview.rs`. If the hook would take it past 600 LOC, split first in a separate commit with no behaviour change.
- Add `mapset_volume_lane.rs` as in section 3.7, without the header controls.
- Tests:
  - unit `lane_maps_time_and_volume_both_ways`, `step_draws_hold_then_jump`;
  - smoke `vol_toggle_unfolds_lane_for_that_row_only`, `click_adds_point_drag_moves_it_one_undo_step`, `right_click_removes_point`, `double_click_toggles_ramp_step`, `escape_cancels_drag`, `lane_hidden_for_taiko_row`, `lane_shows_loading_until_curves_load`;
  - P3-02's `mapset_overview_draw_is_one_quad_per_row` and `overview_never_edits` stay green and unweakened.
- Acceptance: a mapper can draw, move, delete and switch points on any supported row with one undo step per gesture. No `.osu` changes. Folded rows draw exactly as before.
- Verify: `cargo nextest run -p dawsu-native`; `cargo clippy -p dawsu-native --all-targets -- -D warnings`.

**S7: Group header and Write volume curves (`dawsu-native`), D about 50 min, effort medium. Needs S5, S6 and OD4.**
- Owns:
  - `apps/native/src/mapset_volume_lane.rs` (header controls);
  - the overview header hook in `apps/native/src/mapset_overview.rs` (1-2 lines);
  - `apps/native/src/smoke_tests/mapset_volume_lane.rs`.
- Step 0 (about 10 min): adding a bindable command touches `crates/dawsu-editor/src/editing_commands.rs` and its dispatch in `crates/dawsu-application/src/commands.rs` (ceiling 893) or native `lib.rs` (ceiling 1460). Measure both. If either has no room, ship the button only. The command then becomes a follow-up, and S7 stays a D slice. If the command fits, add it, and the slice grows to about 75 min.
- Add the header controls of section 3.7.
- Tests:
  - smoke `group_absolute_edit_shows_on_every_row`, `group_relative_edit_keeps_row_offsets`, `write_volume_curves_opens_change_review`, `g_still_zooms_out`;
  - the existing `zoom_keys_and_menu_zoom_the_timeline` stays unchanged.
- Manual GUI check in the built `dawsu-native` on a **copied** mapset with 3 difficulties:
  1. draw a ramp on Easy, write it, and open the difficulty in osu! (stable or lazer): the circles in the ramp get quieter step by step;
  2. Group Relative: an edit on Expert moves Easy by the same dB;
  3. write a second time: the review shows no changes;
  4. a 5 % slider-end mute inside the curve stays 5 % in osu!.

  Paste the results and the commit SHA in the PR.
- Acceptance: the smoke tests pass, `G` still zooms out, and the 4 manual steps pass in stable or lazer.
- Verify: `node tools/verify-handoff.mjs --auto`; `cargo check --workspace --no-default-features --message-format=short`.

After S7 merges and the owner's GUI check passes, the orchestrator sets P3-05 `passes: true` and fills in `acceptance` and `tests` from this section. It also corrects the ledger's crate list (OD7).

**Estimate:**

| Slice | Time |
|---|---|
| S0 | about 0.75 h |
| S1 | about 2 h |
| S2 | about 1.7 h |
| S3 | about 0.8 h |
| S4 | about 1.8 h |
| S5 | about 2 h |
| S6 | about 2 h |
| S7 | about 0.8 h |
| **Total** | **about 11.9 h**, plus reviews |

**Order:**
- S0 -> S1 -> S2;
- S3 can run in parallel with S0-S2;
- S4 after S3 and P3-02 S1;
- S5 after S1, S2 and S4;
- S6 after S4 and P3-02 S2 and S3;
- S7 after S5 and S6.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | A rasterized map plays differently in lazer than dawsu! predicts | The self-check uses `rules::answer`, which is oracle-checked, and S2 adds rasterized oracle cases | `rasterized_cases_play_curve_volumes_in_lazer` |
| R2 | Repeated writes drift (defect 1) | Level meaning; idempotence tests on both write paths | `rasterize_twice_gives_identical_bytes`, `second_write_changes_nothing`, `export_with_level_curve_is_idempotent` |
| R3 | A curve flattens a mapper's own per-hit accents (OD2 = A) | The review lists edited object lines; the curve acts only inside its span; OD2 option B exists | `own_volume_circle_gets_its_field_set_and_no_line`, review test |
| R4 | A long ramp still adds many lines (one per changed rounded volume) | The adds are already minimal for exact %. A coarser volume step (for example 5 %) is left as a follow-up if owners see "barcodes" | `ramp_over_eight_circles_adds_one_line_per_volume_change_only` |
| R5 | `mapset_overview.rs` conflicts with P3-03 S3 (`integrity.rs`) and P3-04 submodules | Each slice adds its own submodule file and only a `mod` line; merges are serialised by the queue | the architecture test |
| R6 | Curve file and `.osu` drift apart (map edited elsewhere) | Curves are keyed by file name, and rasterizing reads the current disk file every time; a curve for a missing difficulty is shown greyed, not deleted | `missing_or_corrupt_file_gives_empty_curves_and_a_status` |
| R7 | UI-thread I/O | Load in the overview job; persist only on gesture release (small JSON through `safe_write`) | `curves_load_once_per_folder_change_not_per_frame` |
| R8 | Stable differs from lazer | Saved volumes stay at or above 5 %, the only volume rule where they differ; the manual check opens the map in stable | S7 manual step 1 |
| R9 | The open difficulty is rewritten under the editor | S5 step 0 decides: reload, or exclude with a message | `dirty_open_diff_is_refused` |
| R10 | Ticks change volume inside a slider when a run boundary falls in it | Accepted (non-goal). The boundary sits after the previous sound's lookup, as osu! mappers place lines. Ticks are exempt from the self-check | `tick_volume_changes_do_not_fail_the_self_check` |
| R11 (see also section 8.4) | P3-03 interaction: after a curve is written into a child, every covered child moment differs from the master in volume. P3-03's check reports VolumeOnly (does not block Clean, P3-03 OD3) but `import_would_change()` is true, and Import overwrites the curve's volumes | The Write review and the Import review say so. After Import, write the curves again; this is idempotent, so it is safe. A follow-up could make P3-03 ignore volume inside a child's Level span; that is a P3-03 change, not done here | manual note in the S7 check; follow-up proposed to the owner |

## 6. Owner decisions

**Decided 2026-12-04 by the owner: OD1-OD10 all taken as recommended (A).** A curve is a level; hits with their own volume get the curve value; curves reach `.osu` only through the reviewed "Write volume curves…" and Export; Group is a button plus a bindable command with no default key; Relative mode keeps dB offsets; no Bezier; rasterizer in `dawsu-hitsounding`; curves saved in `projects/volume-curves-<hash>.json`; the Shared Base Volume tab stays unchanged with a follow-up; no effect outside a curve's span. The options below are kept for the record.

**OD1. What does a P3-05 curve mean?**
- **A (recommended): a level.** Inside its span, sounds play at the curve's %.
  - Pros: writing it twice changes nothing; Relative group mode makes sense; it matches the spec's 0-100 % envelope.
  - Cons: inside the span, it replaces the mapper's section volumes.
- **B: a scale** (today's Shared Base meaning): multiply the volumes already there.
  - Pros: keeps the volume differences inside a section.
  - Cons: it compounds on every write (defect 1). It would need a stored baseline to be safe.
- **C: both**, through a `meaning` field.
  - Cons: two concepts in one lane, and more tests.

**OD2. A hit that holds its own volume (circles and spinners after a dawsu! save) inside a curve's span.** Sliders are not affected, because lazer ignores a slider's own volume. Slider node entries that hold a volume stay frozen in both options, because compile and ADR 0042 never change them.
- **A (recommended): write the curve value into its own field.**
  - Pros: the curve reaches every sound, and no line is added.
  - Cons: flattens per-hit accents in the span.
- **B: leave it and report "N hits keep their own volume".**
  - Pros: accents survive.
  - Cons: after a dawsu! save, the curve is inert on most circles (defect 2).

**OD3. When do curves reach the `.osu` files?**
- **A (recommended): "Write volume curves…" (reviewed, with backups) plus Export for targets that have a curve.**
  - Pros: nothing changes silently; Save stays "what you see".
  - Cons: one more button.
- **B: also on every Save of the open difficulty** (spec WF-01 item 4 says "on save/export").
  - Pros: no extra step.
  - Cons: Save changes volumes the editor does not show, and the curve becomes part of Save's failure surface.
- **C: Export only.**
  - Cons: maps hitsounded per difficulty never get their curve.

**OD4. The Group editing key.** `G` is already Zoom out (`editing_commands.rs:93-97`, pinned by a smoke test), a tap slot and the Grab label.
- **A (recommended): a `Group` button plus a bindable command with no default key.** If S7 step 0 finds no room in the command files, ship the button only and do the command as a follow-up.
  - Pros: no collision.
  - Cons: no one-key toggle until the user binds one.
- **B: `G` only while the pointer is over the overview.**
  - Pros: spec-like.
  - Cons: the same key does two things, which is easy to trigger by accident.
- **C: move Zoom out to another key.**
  - Cons: breaks Cubase parity and muscle memory.

**OD5. Relative mode math.**
- **A (recommended): the same ratio (dB change) at the edited time, applied to each row's own level.**
  - Pros: preserves the dB offsets between rows (spec L403).
  - Cons: rows near 5 % or 100 % clamp.
- **B: the same change in percentage points.**
  - Pros: simpler to explain.
  - Cons: does not keep the dB offsets; quiet rows change proportionally more.

**OD6. Bezier tension.**
- **A (recommended): defer; Ramp and Step only.**
  - Pros: no new curve kind, and nothing new to rasterize.
  - Cons: no S-curves yet.
- **B: add `Curve { tension }` now.**
  - Cons: grows the saved format, adds rasterizer and oracle cases, and costs about one more K slice.

**OD7. Which crate holds the rasterizer?** The ledger and the spec say `dawsu-osu-format`.
- **A (recommended): `dawsu-hitsounding`**, next to `volume_envelope.rs`, `cleanup.rs`, compile and the oracle-checked rules object. The ledger crate list is corrected at close.
  - Pros: the rasterizer needs `rules::answer` and `ControlPoints`, which `dawsu-osu-format` cannot reach (the dependency points the other way); `file.rs` is at its ratchet.
  - Cons: the ledger needs a one-line fix.
- **B: `dawsu-osu-format`.**
  - Cons: needs the control-point code moved or duplicated, which is a larger boundary change.

**OD8. Where are curves saved?**
- **A (recommended): a new file `projects/volume-curves-<hash>.json`.**
  - Pros: `base_layer.rs` (at its cap) is not touched; old Shared Base files keep their Scale meaning; old app versions never see level data.
  - Cons: one more file per mapset in app data.
- **B: a new `#[serde(default)]` field in `base-<hash>.json`.**
  - Pros: one file.
  - Cons: grows a file at its LOC cap, and mixes two meanings in one store.

**OD9. The existing Shared Base Volume tab and Export's "Apply volume envelope" (Scale, defects 1-6).**
- **A (recommended): leave them unchanged in P3-05.** File a follow-up using S0's probe result: either retire the tab in favour of the `Vol` lanes, or keep it as a one-time transform.
  - Pros: P3-05 changes no existing output.
  - Cons: the known compounding stays until the follow-up.
- **B: fix them in P3-05** by routing through the new rasterizer.
  - Cons: Scale cannot be made idempotent without a stored baseline; it adds about one K slice and a saved-data question.

**OD10. Before the first point and after the last point:**
- **A (recommended): no effect outside the span.**
  - Pros: a curve drawn over a chorus touches only the chorus.
  - Cons: a whole-map curve needs points at both ends.
- **B: hold the first and last values to the song's ends** (today's `at`, `volume_envelope.rs:103-123`).
  - Cons: one point silently levels the whole map.

## 7. Open assumptions
- Every row of a supported mode decompiles. Rows that fail show no `Vol` lane (P3-02 `RowStatus`).
- The `rules::answer` volume for a slider node with its own entry volume matches lazer. This is pinned by oracle case `slider-node-long-entries.osu`.
- The change review modal (`prompts.rs:157`) can show a `WritePlan` that is not from Copy. S5 step 0 confirms this. If it cannot, S5 adds a "Volume curves" label the way Copy is labelled (`output.rs:2123`).
- Rows are keyed by lower-case file name, as Shared Base does (`base_layer.rs:1155-1160`). Renaming a difficulty file outside dawsu! loses its curve; the old key stays in the file and is shown as a missing difficulty.
- P3-02's native panel keeps one time axis for all rows, so the lane can reuse its mapping.
- Not verified: whether any current user has Shared Base envelopes saved. OD9-A leaves them working as today either way.

> Added and changed assumptions and risks: section 8.4.

## 8. Revision 1 after /plan-review (2026-12-04)

**This section supersedes sections 2-5 and 7 where they differ.** Owner decisions OD1-OD10 (section 6) are settled: option A of each. They are not reopened here.

The independent review returned **Changes requested**: no critical, 8 major (M1-M8) and 11 minor (m1-m11) findings. The orchestrator re-checked every finding against `main` @ `990cea7`, which now includes P3-02 S1b (the overview worker job). The S1b merge changed only `mapset_overview.rs`, `async_jobs.rs` (+3), `app_save_io.rs` (+1) and `tests/busy_guard.rs` (`git diff --stat ceddfb3 990cea7`), so the other line references in sections 2-7 still hold.

- **Kept:** all 8 majors and 10 minors. Two majors are kept with a different fix than the review proposed (M3, M7), and one with a narrower one (M4).
- **Dropped:** m11 as a code change (it is wording only, folded into the 3.6 note below). The review's test `volume_write_with_no_open_document_works` is dropped: the Write reuses the existing review job, which needs the open document (M5, M8).
- **Erratum:** the green-line helpers are at `compile.rs:705-749` (the file has 749 lines), not `:705-760`. Section 2.5 is out of date: the P3-02 worker job is merged (`OverviewJobs` at `crates/dawsu-application/src/mapset_overview.rs:231`).
- **3.6 note (m11):** the "reads no audio" tests scan `use` lines. They are a tripwire, not the enforcement. The guard is the post-conditions in 3.6 item 3, which the self-check and the pre-write verification enforce.

### 8.1 Major findings

| # | Review claim | Checked in code | Fix in Revision 1 | Tests |
|---|---|---|---|---|
| M1 | A curve at 5 % writes 5 % lines, which the next Write reads as mapper mutes (Frozen, `<= 5`) and never changes again. | **Confirmed.** `VolumeEnvelope::new` clamps to 5..=100 (`volume_envelope.rs:48-51`); Frozen is "in-force volume <= 5" (section 3.2). | Curve values have a **6 % floor**. New constant `LEVEL_MIN_VOLUME = 6` in `volume_envelope.rs` (S0). The lane input, the Group math and the rasterizer target all clamp to 6..=100. A stored point under 6 (an old or hand-edited file) loads as 6, is shown as 6 in the lane and is written as 6. Frozen stays `<= 5`, so only mapper mutes are frozen. The stored type stays `VolumeEnvelope`. | S0 `level_min_is_six`; S1a `curve_point_under_6_is_written_as_6`, `curve_never_writes_a_line_at_or_below_the_frozen_threshold`, `curve_lowered_to_6_then_raised_rewrites_those_sounds`; S4 `loaded_points_are_normalised`; S6 `lane_clamps_input_to_6` |
| M2 | Sounds before the first timing line read the first line (`SamplePointAt`); the run model could put a green line before the first red line, which the ranking criteria forbid. | **Confirmed.** `sample_point_at` falls back to `self.sample.first()` (`lazer/control_points.rs:205-208`); compile treats this case (`compile.rs:681-686`). The repo's ranking-criteria rule reads: "no inherited point before first uninherited point". | New **step 0** of 3.3: sounds whose lookup is before the first timing line form a pre-first-line group that reads the first line. (1) The rasterizer **never inserts a green line strictly before the first red line**. A green line on the first red line's millisecond stays allowed (oracle case `at-red-and-green-pair.osu`). (2) An edit of the first line, or a line on its millisecond, reaches the pre-first-line sounds too. It is allowed only when every non-frozen, non-don't-care pre-first-line sound has the same target as the run it carries. (3) Otherwise the first line is left, and the run gets a line in the window `(first line time, run's first lookup]` (step 4 placement), or is `TooClose`. (4) Pre-first-line sounds whose target is not met keep their volume and are reported as `BeforeFirstLine`. They never make the self-check fail. (5) The self-check asserts that the output has no green line strictly before the first red line that the input did not have. | S1a `sounds_before_first_red_line_are_reported_not_lined`, `never_inserts_a_green_line_before_the_first_red_line`, `pre_first_line_sounds_keep_volume_when_first_line_cannot_carry_them`, `first_line_is_edited_when_pre_first_sounds_share_the_target`; S2 oracle case `raster-before-first-red.osu` |
| M3 | In Export, Copy writes the master's volumes into a curve target first, then the rasterizer rewrites them; repeated Exports may not converge. | **Confirmed by reading, not yet measured.** `copy_volumes` defaults to `true` (`crates/dawsu-application/src/export.rs:137`). Trace for a circle that reads a line at 50 % under a curve, with the master at 80 %: Export 1 leaves the circle reading the line (own volume 0, line 50). Export 2: Copy sees 50 != 80 and writes 80 into the circle's own field (`compile.rs:445-449`), then the rasterizer (OD2-A) writes 50 there. The bytes differ from Export 1. For slider nodes, Copy adds a line pair once (`compile.rs:658-700`); from then on it reports `LookupWindowTaken` because its own pair fills the window (`:668-673`). One `CopyOptions` value applies to all targets (`output.rs:2021-2044`, `copy.rs:340-380`). | **Write path:** convergence holds by the Level meaning and fixed-point rules F1-F4 (M4). **Export path:** a target with a Level curve must not get Copy's volumes, or Export never gives the same bytes twice. This is new owner question **OD11** (section 8.5; recommendation A: Copy keeps that target's volumes). S5b step 0 measures Export x3 on save-pack maps with sliders and node volumes before the change, and records the numbers in the PR. With OD11-A, `CopyOptions` gets a per-target "keep volumes" list (target indexes, in `options.targets` order). `copy.rs` reads it once, where the per-target context is built (`copy.rs:372`). The logic lives in a new child module `crates/dawsu-hitsounding/src/copy/keep_volumes.rs`, so `copy.rs` grows by at most 3 lines (hotfix margin; step 0 measures; if the ratchet refuses, extract first). A target that Copy refuses (`TargetOutcome` other than `Planned`) gets no curve, and the Export review says so. | S5b `export_twice_with_level_curve_is_byte_identical_on_save_pack_sliders` (Export x3, runs 1-3 identical), `curve_target_keeps_its_volumes_from_copy`, `non_curve_targets_still_get_copied_volumes`, `export_target_refused_by_copy_gets_no_curve_and_review_says_so` |
| M4 | Rewriting never undoes; lines pile up across curve edits; a cleared curve cannot be written. | **Confirmed by design** (section 1 non-goals: mapper lines are never removed; OD10-A keeps out-of-span volumes). | **Fixed-point rules** for the rasterizer, stated in 3.3 and tested: **F1** `rasterize(rasterize(f, c), c)` is byte-identical to `rasterize(f, c)`. **F2** An inserted line always changes the played volume of the next line-reading sound it reaches. It never repeats the volume in force before it, so no inserted line is redundant. **F3** Growth is bounded: after Writes with curves A, B, A, B, the green-line count equals the count after A, B. Lines go only where a curve has a change point, and a change point that already has a line adds none. **F4** A line made redundant by a later curve (an earlier line now equal to the one before it) is not removed by the rasterizer. When the existing preference `clean_redundant_greenlines` is on, the Write plan runs `WritePlan::clean_redundant_greenlines` (`output.rs:1361`), as Copy and Generate do (`app_save_io.rs:2316`, `:2572`). When it is off (the default), the review counts the lines: "N green lines no longer change any volume; turn on Clean redundant green lines to remove them on write". **One-way:** clearing or shrinking a curve does not restore earlier volumes. The Write review, the Write button tooltip and the section 1 non-goals say: "A Write is one-way. Clearing a curve does not restore earlier volumes; restore from the backup this Write makes, or use Revert." The Write button stays enabled only when any curve is non-empty; a Write with no change says "Nothing to write". | S1a `rasterize_twice_gives_identical_bytes`, `inserted_lines_never_repeat_the_volume_in_force`, `alternating_curves_line_count_is_pinned`, `empty_curve_changes_nothing`; S5a `second_write_changes_nothing`, `clearing_a_curve_and_writing_changes_nothing`, `redundant_lines_are_counted_with_cleanup_off_and_removed_with_cleanup_on` |
| M5 | Write planning and the curves persist are not placed on a thread; `safe_write` calls `sync_all`. | **Confirmed.** `safe_write` calls `sync_all` (`dawsu-foundation/src/safe_write.rs:100`, `:313`, `:332`). Planning reads and rasterizes every difficulty. | **Write planning** reuses `Application::review_job` (`app_save_io.rs:2253-2286`). It runs the plan on a worker thread, sets `busy`, shows progress ("Preparing output review…"), and delivers `JobResult::Review` into `output_review` (`:1729-1740`). The existing review modal (`apps/native/src/prompts.rs:321-336`) shows it, and `apply_output` writes it on a thread (`write_reviewed`, `:2648`). **Persist:** a single background writer per curves state. An edit updates memory, bumps the view revision and marks the state dirty. The overview poll starts one write thread with a snapshot when none is in flight. Edits made while a write runs are coalesced into one more write when it finishes (latest snapshot wins). A folder change or reset flushes a dirty snapshot first. No disk I/O on the UI thread (R7 tightened). | S4 `curve_edit_returns_before_persist_completes`, `edits_during_inflight_write_are_coalesced_into_one_more_write`, `folder_change_flushes_dirty_curves`, `curves_load_off_the_ui_thread`; S5a `write_volume_curves_plans_off_the_ui_thread` |
| M6 | A corrupt or newer curves file gives empty curves and is overwritten by the next edit; derive-deserialized points skip normalisation. | **Confirmed.** `CurveKind` is a closed serde enum (`volume_envelope.rs:15-24`); `VolumeEnvelope` derives `Deserialize`, which skips `new` (`:38-60`). `at` and `upsert` assume sorted, unique points. | File format `{ "version": 1, "curves": { "<lower-case file name>": VolumeEnvelope } }`. On load (on the loader thread): **parse failure** renames the file aside to `volume-curves-<hash>.corrupt-<unix seconds>.json` with `dawsu_foundation::safe_write::rename_waiting`, then starts empty with the status "Volume curves file was unreadable; kept as <name>". If the rename fails, the state is read-only. **`version` > 1** puts the state in read-only mode with the status "Volume curves were saved by a newer dawsu!; editing is off". The file is never written in that mode. Every loaded envelope goes through `VolumeEnvelope::new` and then the 6 % floor. Export reads the file the same way but never renames: an unreadable or newer file means no Level curves in that Export, and the review says so. | S4 `corrupt_file_is_kept_aside_before_first_write`, `newer_version_file_is_read_only_and_never_overwritten`, `loaded_points_are_normalised`; S5b `export_with_unreadable_curves_file_uses_no_level_curve_and_says_so` |
| M7 | Relative Group math is undefined for Move, for edits outside a row's span, and for rows whose points differ. | **Confirmed** (section 3.4 has one ratio rule only). | Relative mode, exactly (it replaces the Relative bullet in 3.4): (1) **Ratio.** `r = new / old`, where `old` is the source row's value at the edited time **before** the edit: `at(t)` (held value outside its span), or 100 when the source has no points. (2) **Add** on another row: only if that row has points and `t` is inside its span `[first, last]`. The row gets a point at `t` with `clamp(round(row.at(t) * r), 6, 100)`, which replaces a point already at `t` and keeps that point's curve kind. Otherwise the new point takes the edit's kind. **Outside a row's span, or on a row with no points, the row is unchanged.** (3) **Move {from, to, volume}**: `r = volume / source.at(to)`, taken before the move. A row with a point at `from` moves that point to `to` with `clamp(round(row.at(to) * r), 6, 100)` (evaluated before the move), keeping its kind and replacing a point at `to`. This holds even when `to` is outside that row's span, because the row's own point moves. A row with no point at `from` is treated as Add at `to` (rule 2). (4) **Remove** and **Toggle** act only on rows with a point at `t`. **Clear** clears every grouped row. (5) **Limit, documented in the tooltip:** Relative keeps the dB offset between rows at the edited times only. Ramps between points that sit at different times on different rows are not kept. Absolute is unchanged (copy the source's whole curve). | S3 `relative_edit_outside_row_span_leaves_row_unchanged`, `relative_leaves_rows_without_points_unchanged`, `relative_source_without_points_uses_100_as_old_level`, `relative_move_keeps_offset_at_destination`, `relative_move_from_inside_to_outside_row_span_moves_that_rows_point`, `relative_only_adds_points_at_edited_time`, `relative_clamps_to_six_and_hundred` |
| M8 | A volume-only `WritePlan` cannot be built outside `output.rs`; S5 is under-scoped. | **Confirmed.** `PlannedFile::new` is private (`output.rs:806`); `WritePlan.include_slider_audio` is private (`:1223`); `apply` runs `verify_planned_files_for_apply` (`:1615`, `:1646`), which uses `source.parent()` as the root (`:1400-1406`). `apply_output_in` refuses a plan whose `source` and `version` do not match the open document (`app_save_io.rs:2632-2640`). | S5 is split. **S5a (Write path)** adds `WritePlan::volume_only(source: &output::Source, files: Vec<(PathBuf, OsuFile, Vec<u8>)>, details)` in a new child module `crates/dawsu-application/src/output/volume_plan.rs`, declared by one `mod` line in `output.rs`. A child module can reach the private fields and `PlannedFile::new`. `expected` is the on-disk bytes read at plan time, and the baseline is the on-disk file, so the red-line and object signatures check the rasterizer's output. `source` and `version` come from the open document (`Source::from_document`), so `apply_output_in` accepts the plan. `mixes`, `pending` and `pending_snapshot` stay empty; `add_pending` is not called. `verify_planned_files_for_apply` is never skipped. **S5b (Export hook)** follows (section 8.3). | S5a `volume_write_runs_pre_write_verification`, `file_changed_on_disk_after_planning_is_refused`; architecture test for `output.rs` |

### 8.2 Minor findings

1. (m1) **Kept.** Step 4 placement: insert at the next run's first object time if it falls in the window `(prev lookup, next lookup]`. Otherwise insert at `floor(prev lookup) + 1` if that is `<=` the next lookup. Otherwise the later sound is `TooClose`. Earliest, so ticks and bodies change as late as possible. Pinned by `sounds_three_ms_apart_still_get_their_own_targets` (S1a).
2. (m2) **Kept.** All "same millisecond" checks use `round(raw)` of the raw file times. The curve's time base is lazer time (raw time + `offset_for(format_version)`, `lazer/control_points.rs:66-72`), as `ObjectAnswer` uses. A written line's raw time is `x - offset`. Test `fractional_and_pre_v5_times_compare_as_whole_ms` (S1a).
3. (m3) **Kept.** Head lookup is start + 5 and body lookup start + 6 (`rules.rs:308` with `i = 0`, `:303`). A mapper line in `(start + 5, start + 6]` splits them. The split is reported as `TooClose` and is not a self-check failure. Test `head_body_split_by_mapper_line_reports_too_close` (S1a).
4. (m4) **Kept.** An own volume of 1-5 is Frozen: it plays at 5 (`rules.rs:37-39`), matching the R15 rule. A Hold object is answered like a spinner (`rules.rs:221`) but compile writes it through field 5 after an end prefix (`compile.rs:459-466`). The rasterizer treats Hold objects as Frozen and reports them; it never writes them. Tests `own_volume_three_percent_is_frozen`, `hold_object_is_frozen_and_reported` (S1b).
5. (m5) **Kept.** "Silent" in the Frozen row of 3.2 is dropped. A sound with no samples in the rules answer is don't-care, like a tick. Test `sound_with_no_samples_is_dont_care` (S1b).
6. (m6) **Kept.** Absolute replaces the other rows' whole curves on the first edit. The `Absolute` switch tooltip says so: "Absolute: an edit copies this row's whole curve to every row. Undo brings the old curves back." (S7).
7. (m7) **Kept.** A Level target skips **both** the shared and the per-difficulty Scale envelope (`export.rs:722-738`). Test `level_curve_wins_over_shared_and_per_diff_scale_envelopes` (S5b).
8. (m8) **Kept.** Header status updated. Registering the plan (PL-P3-05) is the orchestrator's step.
9. (m9) **Kept.** Curves are keyed by the canonical mapset folder (hashed with `project::path_digest`, `project.rs:539`) and the lower-case file name. A rename or a folder move loses them, as for Shared Base. Listed in 8.4.
10. (m10) **Kept.** The lane consumes its own clicks; the row header and the row's waveform keep theirs (P3-02 S3 seek and open). Test `lane_click_does_not_seek_or_open` (S6).
11. (m11) **Dropped as a change.** Wording only; see the 3.6 note above.
12. **Withdrawn or renamed tests.**
    - `level_at_is_none_outside_the_span` moves from S1 to S0.
    - `relative_before_any_curve_uses_100` becomes `relative_source_without_points_uses_100_as_old_level` and `relative_leaves_rows_without_points_unchanged` (M7).
    - `relative_clamps_to_five_and_hundred` becomes `relative_clamps_to_six_and_hundred` (M1).
    - The review's `relative_edit_outside_row_span_uses_held_value` becomes `relative_edit_outside_row_span_leaves_row_unchanged` (M7: the row is unchanged).
    - The review's `curve_lowered_then_raised_rewrites_those_sounds` becomes `curve_lowered_to_6_then_raised_rewrites_those_sounds`.
    - `export_with_level_curve_is_idempotent` becomes `export_twice_with_level_curve_is_byte_identical_on_save_pack_sliders` (M3).
    - `missing_or_corrupt_file_gives_empty_curves_and_a_status` is split into `missing_file_gives_empty_curves`, `corrupt_file_is_kept_aside_before_first_write` and `newer_version_file_is_read_only_and_never_overwritten` (M6).
    - `hold_object_field_is_handled_or_refused` becomes `hold_object_is_frozen_and_reported` (m4).
    - The review's `volume_write_with_no_open_document_works` is dropped (M5, M8).
13. **File layout changes.**
    - The native lane is a child module of P3-02's panel, as P3-04 does it: `apps/native/src/mapset_overview/volume_lane.rs` (S6) and `apps/native/src/mapset_overview/volume_header.rs` (S7), not `apps/native/src/mapset_volume_lane.rs`.
    - The rasterizer is split across `volume_raster.rs`, `volume_raster/place.rs` and `volume_raster/own_volume.rs`, so no file nears the 600 LOC target.
    - Application tests go to standalone files under `crates/dawsu-application/src/tests/` (`volume_curves.rs`, `volume_write.rs`, `volume_export.rs`).
14. **Save after Write.** `save_after_volume_write_with_no_edits_changes_no_byte` (S5a) pins that opening a written difficulty and saving it unchanged is byte-neutral.

### 8.3 Revised slices (supersede section 4)

Every slice is one branch and one PR, built test-first. Step 0 of each (about 10 min): measure the files it touches with `cargo test -p dawsu-application --test architecture` (the workspace-wide LOC and ratchet test), check the interfaces it builds on against `main`, record drift in the PR and follow the merged code. Never raise a cap. A `mod` line in a file at its ratchet uses the +25 hotfix margin; if the test refuses, report it instead of raising the cap. Each slice runs targeted tests during TDD, then `node tools/verify-handoff.mjs --auto` once before handoff, then `/ready-review` with a READY comment on the PR. Each also runs `cargo check --workspace --no-default-features --message-format=short`.

Files shared with queued P3-04 slices (`crates/dawsu-application/src/mapset_overview.rs`, `apps/native/src/mapset_overview.rs`, `crates/dawsu-application/src/export.rs`, the two test `mod.rs` files): the queue's ownership guard serialises them. Each slice rebases onto whatever merged first and keeps its own hook lines.

**S0: Level constant, `level_at`, green-line helper extraction and the legacy probe.** D, 55 min. Depends on: none.
- Owned: `crates/dawsu-hitsounding/src/volume_envelope.rs`, `crates/dawsu-hitsounding/src/green_line_text.rs` (new), `crates/dawsu-hitsounding/src/compile.rs` (lines move out only), `crates/dawsu-hitsounding/src/lib.rs` (1 `mod` line), `crates/dawsu-application/src/tests/volume_curve_probe.rs` (new), `crates/dawsu-application/src/tests/mod.rs` (1 line).
- Reads: `crates/dawsu-hitsounding/src/rules.rs`, `crates/dawsu-application/src/export.rs`, `crates/dawsu-hitsounding/tests/copy_snapshot.rs`.
- Tests: `level_at_is_none_outside_the_span`, `level_at_matches_at_inside_the_span`, `level_min_is_six`, `green_line_text_copies_meter_effects_and_velocity_in_force`; the `#[ignore]` probe `legacy_envelope_export_twice_compounds`.
- Acceptance: (1) compile output is byte-identical (existing compile tests and `copy_snapshot.rs` unchanged and green); (2) the probe's two volume lists are in the PR for the OD9 follow-up.
- Done when: `cargo nextest run -p dawsu-hitsounding` passes.

**S1a: rasterizer core (line-reading sounds).** K, 120 min. Depends on: S0.
- Owned: `crates/dawsu-hitsounding/src/volume_raster.rs` (new: `rasterize`, `Raster`, `RasterError`, sound classes, self-check), `crates/dawsu-hitsounding/src/volume_raster/place.rs` (new: segments, runs, placement, pre-first-line rule), `crates/dawsu-hitsounding/src/volume_raster/tests.rs` (new), `crates/dawsu-hitsounding/src/lib.rs` (1 `pub mod` line).
- Reads: `rules.rs`, `lazer/control_points.rs`, `green_line_text.rs`, `verify.rs`, `cleanup.rs`, `crates/dawsu-osu-format/src/file.rs`.
- Scope: sections 3.2-3.3 for line-reading sounds, with 8.1 M1, M2, M4 (F1-F3) and 8.2 m1-m3. Every circle or spinner with an own volume > 0 is left unchanged and counted in `Raster.own_volume` (S1b writes them).
- Tests: the S1 list of section 4 minus the own-volume, node-entry and slider-own-volume tests and minus `level_at_is_none_outside_the_span`, plus `curve_point_under_6_is_written_as_6`, `curve_never_writes_a_line_at_or_below_the_frozen_threshold`, `curve_lowered_to_6_then_raised_rewrites_those_sounds`, `sounds_before_first_red_line_are_reported_not_lined`, `never_inserts_a_green_line_before_the_first_red_line`, `pre_first_line_sounds_keep_volume_when_first_line_cannot_carry_them`, `first_line_is_edited_when_pre_first_sounds_share_the_target`, `head_body_split_by_mapper_line_reports_too_close`, `fractional_and_pre_v5_times_compare_as_whole_ms`, `inserted_lines_never_repeat_the_volume_in_force`, `alternating_curves_line_count_is_pinned`, `own_volume_objects_are_left_and_counted`.
- Acceptance: (1) twice-rasterized output is byte-identical to once-rasterized output; (2) no green line is ever added strictly before the first red line, and no two green lines share a millisecond; (3) a curve value under 6 is written as 6, and lines at or under 5 % are never changed.
- Done when: `cargo nextest run -p dawsu-hitsounding volume_raster` passes.

**S1b: own-volume objects and the save-pack check.** K, 95 min. Depends on: S1a.
- Owned: `crates/dawsu-hitsounding/src/volume_raster/own_volume.rs` (new), `crates/dawsu-hitsounding/src/volume_raster.rs`, `crates/dawsu-hitsounding/src/volume_raster/tests.rs`, `crates/dawsu-hitsounding/tests/volume_raster.rs` (new).
- Reads: `compile.rs:417-470` (how compile writes field 5 and 6), `rules.rs`, `tests/fixtures/save-pack/`.
- Scope: OD2-A (3.2 "Own volume" row) with 8.2 m4 and m5.
- Tests: `own_volume_circle_gets_its_field_set_and_no_line`, `own_volume_spinner_gets_field_6_set`, `own_volume_outside_span_is_left`, `own_volume_three_percent_is_frozen`, `hold_object_is_frozen_and_reported`, `slider_own_hit_sample_volume_is_ignored_and_head_reads_the_line`, `node_entry_with_own_volume_is_frozen_and_reported`, `own_volume_rasterize_twice_gives_identical_bytes`, `sound_with_no_samples_is_dont_care`; integration `every_save_pack_map_rasterizes_and_self_checks`, `every_save_pack_map_rasterizes_twice_to_identical_bytes`.
- Acceptance: (1) inside the span, every own-volume circle and spinner plays the curve value with no added line; (2) every save-pack map rasterizes under a test curve, passes the self-check and is byte-stable on a second run.
- Done when: `cargo nextest run -p dawsu-hitsounding` passes.

**S2: oracle cases for the rasterizer.** K, 100 min. Depends on: S1b.
- Owned: `tests/fixtures/oracle-cases/raster-*.osu` (5 new: ramp over circles, slider with a 5 % tail mute, red line inside the span, own-volume circles, sounds before the first red line), `tests/fixtures/oracle-cases/README.md`, `tests/fixtures/lazer-oracle/oracle-cases/raster-*.osu.json` (generated), `crates/dawsu-hitsounding/tests/oracle.rs`, `crates/dawsu-hitsounding/tests/volume_raster.rs`.
- Tests: `oracle_case_files().len()` goes from 5 to 10 (`oracle.rs:161`); new `rasterized_cases_play_curve_volumes_in_lazer`, `rasterizer_output_matches_committed_oracle_inputs`.
- Acceptance: lazer agrees on every sample of the 5 cases; the JSON is regenerated and committed with the inputs.
- Done when: `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases` then `cargo nextest run -p dawsu-hitsounding --test oracle` pass.

**S3: Group editing math.** D, 55 min. Depends on: S0.
- Owned: `crates/dawsu-hitsounding/src/volume_group.rs` (new, tests inline), `crates/dawsu-hitsounding/src/lib.rs` (1 `pub mod` line).
- Scope: 3.4 with 8.1 M7 and the 6..=100 clamp.
- Tests: `group_off_edits_only_the_source`, `absolute_gives_identical_curves`, `relative_keeps_the_db_offset_between_rows`, the seven M7 tests, `remove_and_toggle_skip_rows_without_that_point`, `clear_clears_every_grouped_row`, `volume_group_reads_no_audio`.
- Acceptance: (1) one edit on one row gives the expected curves on every row in both modes; (2) no row leaves 6..=100; (3) a row is never changed outside its span by a Relative Add.
- Done when: `cargo nextest run -p dawsu-hitsounding volume_group` passes.

**S4: curve state, storage, undo and persist.** K, 120 min. Depends on: S3.
- Owned: `crates/dawsu-application/src/mapset_overview/volume_curves.rs` (new), `crates/dawsu-application/src/mapset_overview.rs` (about 6 hook lines: `mod` line, `OverviewJobs` field and its `Default`, reset flush, poll call), `crates/dawsu-application/src/tests/volume_curves.rs` (new), `crates/dawsu-application/src/tests/mod.rs` (1 line).
- Reads: `crates/dawsu-application/src/mapset_overview.rs` (`OverviewJobs` `:231`, `reset` `:294`, `request_mapset_overview` `:317`, `poll_mapset_overview` `:341`, `overview_follow_open_document` `:355`), `crates/dawsu-application/src/base_layer.rs:269-272` and `:514-518` (projects root), `crates/dawsu-application/src/project.rs:539`, `crates/dawsu-foundation/src/safe_write.rs`.
- Scope: 3.5 "State" and "Storage" with 8.1 M5 (load thread, coalesced writer) and M6 (format, corrupt and newer files). `VolumeCurvesState` is a field of `OverviewJobs`, so `async_jobs.rs` and `lib.rs` do not change. The loader runs on its own thread when the panel is visible and the folder has no loaded state. It does not touch the S1b job (`run_job`, `JobMsg`).
- Tests: `curves_load_once_per_folder_change_not_per_frame`, `curves_load_off_the_ui_thread`, `edits_refused_until_loaded`, `edit_bumps_view_revision`, `curve_edit_returns_before_persist_completes`, `edits_during_inflight_write_are_coalesced_into_one_more_write`, `one_gesture_is_one_undo_step`, `undo_redo_restore_all_grouped_rows`, `history_is_capped_at_100`, `folder_change_flushes_dirty_curves`, `folder_change_drops_state_and_history`, `missing_file_gives_empty_curves`, `corrupt_file_is_kept_aside_before_first_write`, `newer_version_file_is_read_only_and_never_overwritten`, `loaded_points_are_normalised`, `curve_edit_never_writes_an_osu_file`, `shared_base_envelopes_are_not_read_as_levels`, `state_survives_row_refresh`, `edit_for_unknown_or_unsupported_row_is_refused`.
- Acceptance: (1) edits, undo and redo work without the UI and survive a row refresh; (2) the curves file is the only file written, always off the UI thread; (3) a corrupt or newer curves file is never overwritten.
- Done when: `cargo nextest run -p dawsu-application volume_curves` passes.

**S5a: reviewed "Write volume curves" path.** K, 120 min. Depends on: S2, S4.
- Owned: `crates/dawsu-application/src/output/volume_plan.rs` (new), `crates/dawsu-application/src/output.rs` (1 `mod` line), `crates/dawsu-application/src/mapset_overview/volume_write.rs` (new), `crates/dawsu-application/src/mapset_overview.rs` (1 `mod` line), `crates/dawsu-application/src/tests/volume_write.rs` (new), `crates/dawsu-application/src/tests/mod.rs` (1 line).
- Reads: `output.rs:800-860`, `:1210-1241`, `:1361-1376`, `:1400-1420`, `:1567-1700`; `app_save_io.rs:1118` (`reload_from_disk`), `:1729-1740`, `:2253-2286`, `:2624-2660`; `view.rs:740-760`; `apps/native/src/prompts.rs:157-200`.
- Scope: 3.5 "Write" with 8.1 M4 (F4, one-way text), M5 (`review_job`) and M8 (`WritePlan::volume_only`). Step 0 decides what happens to the open difficulty when it is written: reload it after apply if it is clean (`reload_from_disk`), or exclude it with a review line. A dirty open difficulty is always refused.
- Tests: `write_volume_curves_plans_off_the_ui_thread`, `write_volume_curves_shows_review_and_writes_nothing_before_apply`, `write_makes_backups_first`, `second_write_changes_nothing`, `clearing_a_curve_and_writing_changes_nothing`, `write_with_no_changes_says_nothing_to_write`, `dirty_open_diff_is_refused`, `failed_self_check_writes_nothing`, `write_never_adds_moves_or_removes_objects`, `volume_write_runs_pre_write_verification`, `file_changed_on_disk_after_planning_is_refused`, `redundant_lines_are_counted_with_cleanup_off_and_removed_with_cleanup_on`, `save_after_volume_write_with_no_edits_changes_no_byte`, `review_lists_lines_added_and_edited_per_difficulty`. Run the write tests with `clean_redundant_greenlines` on and off.
- Acceptance: (1) nothing is written before the review is applied, and backups exist before the first write; (2) a second Write changes no byte; (3) the review says a Write is one-way.
- Done when: `cargo nextest run -p dawsu-application volume_write` passes.

**S5b: Export hook.** K, 90 min. Depends on: S5a. Waits on owner question OD11 (section 8.5).
- Owned: `crates/dawsu-application/src/export/volume_curves.rs` (new), `crates/dawsu-application/src/export.rs` (the envelope block moves out; net lines <= 0), `crates/dawsu-hitsounding/src/copy/keep_volumes.rs` (new, OD11-A), `crates/dawsu-hitsounding/src/copy.rs` (at most 3 lines, OD11-A), `crates/dawsu-application/src/tests/volume_export.rs` (new), `crates/dawsu-application/src/tests/mod.rs` (1 line).
- Reads: `export.rs:715-860`, `output.rs:2021-2110`, `:2283-2300`, `copy.rs:170-240`, `:340-380`, `:570-670`, `crates/dawsu-application/src/mapset_overview/volume_curves.rs`.
- Scope: 3.5 "Export hook" with 8.1 M3 (OD11) and M6 (Export reads, never renames), 8.2 m7. Step 0 measures Export x3 with a Level curve on save-pack maps with sliders and node volumes, before the change, and records the bytes and green-line counts in the PR.
- Tests: `export_twice_with_level_curve_is_byte_identical_on_save_pack_sliders`, `export_without_level_curve_is_byte_identical_to_before`, `export_reads_curves_file_itself_while_overview_hidden`, `level_curve_wins_over_shared_and_per_diff_scale_envelopes`, `apply_volume_envelope_off_skips_level_curves_too`, `curve_target_keeps_its_volumes_from_copy`, `non_curve_targets_still_get_copied_volumes`, `export_target_refused_by_copy_gets_no_curve_and_review_says_so`, `export_with_unreadable_curves_file_uses_no_level_curve_and_says_so`, `export_with_level_curve_never_adds_moves_or_removes_objects`.
- Acceptance: (1) three Exports with a Level curve give identical bytes; (2) Export without a Level curve gives the same bytes as before S5b.
- Done when: `cargo nextest run -p dawsu-application volume_export` and `cargo nextest run -p dawsu-hitsounding copy` pass.

**S6: `Vol` lane.** K, 120 min. Labels: visual. Depends on: S4, R-P3-02-S2, R-P3-02-S3.
- Owned: `apps/native/src/mapset_overview/volume_lane.rs` (new), `apps/native/src/mapset_overview.rs` (1-3 hook lines), `apps/native/src/smoke_tests/mapset_volume_lane.rs` (new), `apps/native/src/smoke_tests/mod.rs` (1 line).
- Reads: `apps/native/src/snap.rs`, `apps/native/src/shared_base.rs:275-371`, `crates/dawsu-application/src/mapset_overview/volume_curves.rs`.
- Scope: 3.7 "Lane", "Gestures" and "Undo" with the 6..=100 range (M1) and 8.2 m10. Read-only mode (M6) disables the lane gestures and shows the status.
- Tests: unit `lane_maps_time_and_volume_both_ways`, `step_draws_hold_then_jump`; smoke `vol_toggle_unfolds_lane_for_that_row_only`, `click_adds_point_drag_moves_it_one_undo_step`, `right_click_removes_point`, `double_click_toggles_ramp_step`, `escape_cancels_drag`, `lane_hidden_for_taiko_row`, `lane_shows_loading_until_curves_load`, `lane_clamps_input_to_6`, `lane_click_does_not_seek_or_open`, `read_only_curves_refuse_gestures`; P3-02's `mapset_overview_draw_is_one_quad_per_row` and `overview_never_edits` stay green and unweakened.
- Acceptance: (1) a mapper can draw, move, delete and switch points on any supported row, one undo step per gesture; (2) no `.osu` changes; (3) folded rows draw exactly as before.
- Done when: `cargo nextest run -p dawsu-native` passes.

**S7: Group header and the Write button.** D, 60 min (about 80 if the bindable command fits). Labels: visual. Depends on: S5a, S6.
- Owned: `apps/native/src/mapset_overview/volume_header.rs` (new), `apps/native/src/mapset_overview.rs` (1-2 hook lines), `apps/native/src/smoke_tests/mapset_volume_lane.rs`; only if step 0 finds room for the command: `crates/dawsu-editor/src/editing_commands.rs`, `crates/dawsu-application/src/commands.rs`.
- Reads: `crates/dawsu-editor/src/editing_commands.rs:93-97`, `apps/native/src/smoke_tests/zoom_sliders.rs:143-155`, `apps/native/src/prompts.rs:321-336`.
- Scope: 3.7 "Header" with the m6 tooltip and the M4 one-way text. Commands run through `Application::command(id)`, so the dispatch arm goes in `commands.rs`; native `lib.rs` is not touched. Step 0 measures `commands.rs` (ratchet 868). If it has no room, ship the button only and propose the command as a follow-up.
- Tests: smoke `group_absolute_edit_shows_on_every_row`, `group_relative_edit_keeps_row_offsets`, `write_volume_curves_opens_change_review`, `write_button_disabled_when_no_curve`, `g_still_zooms_out`; `zoom_keys_and_menu_zoom_the_timeline` unchanged.
- Manual GUI check on a **copied** mapset with 3 difficulties, in the built `dawsu-native`, opened in osu! stable or lazer: (1) draw a ramp on Easy and write it; the circles in the ramp get quieter step by step; (2) Group Relative: an edit on Expert moves Easy by the same dB at that time; (3) write again: "Nothing to write"; (4) a 5 % slider-end mute inside the curve stays 5 %; (5) lower the curve to its minimum (6 %), write, raise it, write: the sounds come back up; (6) clear the curve: the Write button is disabled and its tooltip says a Write is one-way. Paste the results and the commit SHA in the PR.
- Acceptance: (1) the smoke tests pass and `G` still zooms out; (2) the 6 manual steps pass.
- Done when: `node tools/verify-handoff.mjs --auto` passes.

**Estimate:** S0 55, S1a 120, S1b 95, S2 100, S3 55, S4 120, S5a 120, S5b 90, S6 120, S7 60 min: **about 15.6 h** plus reviews.

**Order:**
1. S0 now. S3 after S0, in parallel with S1a.
2. S1a, then S1b, then S2.
3. S4 after S3.
4. S5a after S2 and S4; S5b after S5a and the OD11 answer.
5. S6 after S4 and P3-02 S2 and S3.
6. S7 after S5a and S6.

After S7 merges and the owner's GUI check passes, the orchestrator sets P3-05 `passes: true`, fills `acceptance` and `tests` from this section and corrects the ledger's crate list (OD7).

### 8.4 Remaining risks and assumptions (add to sections 5 and 7)

- R7 is tightened: no disk read **or write** on the UI thread (M5).
- R12 (M4): earlier Writes are not undone, and lines made redundant by a curve change stay unless `clean_redundant_greenlines` is on. The review counts them. Backups and Revert are the way back.
- R13 (M3): until OD11 is answered, S5b cannot merge. With OD11-B, Export converges only from the second run, and every Export review shows Copy's volume changes on curve targets.
- R11 (P3-03 Import) stands. Copy-related churn in Export is handled by OD11; Import is not.
- Rename and move (m9): renaming a difficulty or moving the mapset folder loses its curves, as for Shared Base.
- Stable parity: the oracle covers lazer only. Stable's 5 ms lookup for slider repeats, tails and spinner ends is taken from the project dictionary; S7 manual step 1 in stable is the only check.
- Performance: `rules::answer` twice plus decompile per difficulty is assumed fine on the worker; S5a step 0 times a 10-difficulty set and records it.
- P3-02 S2 and S3 are not merged. S6 and S7 file names under `apps/native/src/mapset_overview/` follow P3-04's layout; step 0 follows the merged code.
- RC framing: placing green lines from a hand-drawn curve is an encoder, not generative hitsounding (AGENTS.md guardrail 2). This is a product judgement, not something code can prove.

### 8.5 Owner question OD11 (open)

**OD11. Export, for a target difficulty that has a volume curve: should Copy stop copying the master's volumes into that target?**

Today Copy writes the master's volumes into every target. The curve then overwrites them inside its span. From reading the code, the second Export changes the file again: circles get their own volume field, and slider nodes may get one extra green-line pair. Every later Export review also lists Copy's volume changes on that target.

- **A (recommended): yes.** For a target with a curve, Copy still copies the sounds but keeps that target's volumes. The curve sets volumes inside its span, and outside it the target keeps its own.
  - Pros: Export twice gives the same bytes, no extra lines, and a quiet review.
  - Cons: outside the curve's span, that target no longer follows the master's volumes. It costs one small Copy option (a child module plus at most 3 lines in `copy.rs`).
- **B: no.** Keep copying volumes.
  - Pros: outside the span, the target follows the master as today.
  - Cons: the file changes on the second Export (predicted from the code: it converges from the second run; S5b step 0 measures it, and if runs 1-3 already match, OD11 is moot). There may be one extra line pair per slider node, and the Export review always shows volume changes on curve targets.

### 8.6 S0 legacy probe result (2026-12-04, R-P3-05-S0)

Command: `cargo test -p dawsu-application --lib legacy_envelope_export_twice_compounds -- --ignored --nocapture`.
Map: red 0 @100 %, green 2000 @80 %, 4 circles; Source and Target identical; Shared Base envelope one Step point 0 ms @ 50 %; Copy defaults (copy_volumes on).

```
before:   lines [r0:100 g2000:80] own [1000:0 1500:0 2500:0 3000:0]
export 1: lines [r0:50 g2000:40] own [1000:0 1500:0 2500:0 3000:0]
export 2: lines [r0:25 g2000:20] own [1000:100 1500:100 2500:80 3000:80]
```

- Green-line volumes compound: 50 -> 25 and 40 -> 20 on Export 2.
- On Export 2, Copy writes the master's volumes (100 / 80) into the circles' own volume fields, and an own volume > 0 wins over the line (`crates/dawsu-hitsounding/src/lazer/samples.rs:158`). The circles then play at 100 / 80 %, not the intended 50 / 40 %.
- This confirms M3; S5b (OD11 = A) fixes it.
- Step 0: `compile.rs` non-test LOC was 757 (not 749, after `6c59f0d`), now 711; helpers moved unchanged to `green_line_text.rs`.
