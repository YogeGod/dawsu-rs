# P3-05: Continuous volume automation, Group editing and the minimal green-line rasterizer (plan)

Status: **draft for owner approval.** No code changes yet. Not yet in the plan register. Next: owner answers OD1-OD10 (section 6), then `/plan-review`.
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

## 4. Tasks (queue-ready slices)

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
| R11 | P3-03 interaction: after a curve is written into a child, every covered child moment differs from the master in volume. P3-03's check reports VolumeOnly (does not block Clean, P3-03 OD3) but `import_would_change()` is true, and Import overwrites the curve's volumes | The Write review and the Import review say so. After Import, write the curves again; this is idempotent, so it is safe. A follow-up could make P3-03 ignore volume inside a child's Level span; that is a P3-03 change, not done here | manual note in the S7 check; follow-up proposed to the owner |

## 6. Open owner decisions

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
