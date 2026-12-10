# Plan: Issue #262 — Skip Redundant Skin Copies & Pack Compatible Role Mix Indexes

> **Status:** Revised after independent principal plan review (`681c8338` — all 3 Critical, 2 Major, and 3 Minor findings incorporated). Ready for final approval before implementation.

## 1. Goal and non-goals

### Goal
1. **Skip redundant same-slot skin copies on Save:** When a per-role mix slot holds only a single default skin sound matching the slot's `(SampleSet, Hitsound)` at full object volume (and no bare mapset sample shadows it), omit that file so osu! falls back to the player's skin automatically (matching `hitsounds-rs`'s `CustomIndex::needs_file` behavior).
2. **Fix the silent cross-set sound loss in Save:** Remove the blanket `retain(|mix| !is_held(mix))` filter in `crates/dawsu-application/src/document.rs:514` so necessary cross-set default sounds (such as a `drum-hitclap` written into a `soft-hitclap2.wav` slot) are actually written on Save instead of silently turning into the wrong sample set.
3. **Pack compatible per-role mixes onto shared custom indexes:** Upgrade `IndexedMixes` in `crates/dawsu-export/src/mix_index.rs` to pack non-conflicting fresh role files onto one shared custom index (producing the minimal cross-set files across indexes 2–3 on Issue #262's 6-circle repro instead of 11 files across indexes 2–6), while strictly preventing written-slot collisions, skin-fallback slot collisions, and `hitnormal` any-set overrides.
4. **Verify read-back and cross-diff integrity:** Prove with automated tests that `verify_compiled_osu` (`crates/dawsu-hitsounding/src/verify.rs`) and `integrity::check` (`crates/dawsu-hitsounding/src/integrity.rs`) pass cleanly on maps using packed shared indexes with omitted skin-fallback files.

### Non-goals
- Changing native single-set compilation (`crates/dawsu-hitsounding/src/compile_skin.rs` already compiles index 0/1 pure-skin hits with zero `.wav` files).
- Mutating pre-existing on-disk custom indexes in place (pre-existing indexes remain strictly read-only reuse so sibling difficulties are never corrupted).
- Changing Export/Copy/Generate's `R-EXPORT-DEFAULT-COPIES` review dialog semantics unless explicitly opted in (see Open Assumptions).

---

## 2. Current state

- **Per-role rendering (`crates/dawsu-export/src/mixdown.rs:163-210`, `render_role_merge`):** Reads default skin WAV bytes via `resolve_lane_path` + `fs::read` even for a single-layer `LaneSource::Skin` lane whose `(set, role)` matches the output slot at `v == volume`.
- **Per-role staging & deduplication (`crates/dawsu-application/src/mixes.rs:494-555, 802-817`, `merge_moment`, `RoleMerges`):** Hashes every returned file into `roles.by_files` (bypassing `allocate_roles` on cache hits), allocates an index via `indexes.allocate_roles(...)`, stages all files, and zips `&mut self.staged[before..]` positionally against `merge.files` for `default_copies::mark` (lines 523–524). Both Save (`prepare_by_role`, line 452) and Export/Copy/Generate (`prepare_with_options`, line 558) route through `merge_moment`. `mixes.rs` is currently at its exact legacy non-test LOC baseline (`949` LOC in `crates/dawsu-application/tests/architecture.rs:42`).
- **Role index allocation (`crates/dawsu-export/src/mix_index.rs:92-103, 228-237`, `hitnormal_indexes_in`, `allocate_roles`):** Reuses a pre-existing on-disk index only on exact full-set match, and otherwise calls `self.reserve()` for every distinct file bundle — never packing compatible fresh role files onto one shared index.
- **Publish safety guards (`crates/dawsu-application/src/mixes.rs:863-880`, `publish`):** Rejects duplicate non-reused staged files at the same path (`!(earlier.reuse && mix.reuse)`) and rejects writing any new file onto an index already present in `occupied_indexes(root, ...)`.
- **Silent Save regression (`crates/dawsu-application/src/document.rs:514`, `prepare_save`):** Runs `mix_files.staged.retain(|mix| !crate::default_copies::is_held(mix))`. Because `default_copies::copied_sounds` (`crates/dawsu-application/src/default_copies.rs:154-161`) flags *all* full-volume default-skin files regardless of whether the sound's sample set matches the slot, direct Save silently drops necessary cross-set files (e.g. `drum-hitclap` in `soft-hitclap2.wav`).
- **osu!lazer skin fallback lookup (`crates/dawsu-hitsounding/src/rules.rs:180-208`, `standard_plays_skin`, `beatmap_file`):** For custom index `>= 2`, osu! checks `<set>-<sound><index>`, `Gameplay/<set>-<sound><index>`, and bare `<sound>` (with `""`, `.wav`, `.mp3`, `.ogg`, case-insensitively) before falling back to the player's skin.
- **Index 0 green-line rule (`crates/dawsu-hitsounding/src/compile.rs:492-510`):** When a moment encodes `want.index == Some(0)` on a timing point with `point.index() >= 1`, `Placement::OnObjects` refuses Save (`ProblemKind::NeedsGreenLine`) and `Placement::GreenLines` emits extra green lines.
- **Verification & integrity (`crates/dawsu-hitsounding/src/verify.rs:144-153`, `crates/dawsu-hitsounding/src/integrity.rs:157-180`):** `verify_compiled_osu` compares post-merge slots cleanly and `integrity::check` compares resolved `Plays::Skin` outcomes via `resolve_one`, so omitted skin-fallback files at custom indexes `>= 2` are already handled cleanly.

---

## 3. Design

```mermaid
flowchart TD
    A["prepare_by_role (Save) / prepare_with_options (Export, Copy, Generate)"] --> B["merge_roles(layers) -> RoleMerge"]
    B --> C["render_role_merge(..., skip_same_slot_skin, &folder_index)"]
    C --> D{"Single LaneSource::Skin layer,\nv == volume, same (set, role),\nno bare mapset file?"}
    D -- "Yes (when skip_same_slot_skin)" --> E["Omit file; record (set, role) in skin_slots"]
    D -- "No (cross-set, custom, scaled, multi-layer, or bare-shadowed)" --> F["Keep (orig_idx, RoleOutput)"]
    E --> G["IndexedMixes::allocate_roles_packed(root, listing, &folder_index, kept, skin_slots, needs_skin_hitnormal)"]
    F --> G
    G --> H{"1. Read-only reuse of\non-disk index in self.reuse?"}
    H -- "All kept match on disk,\nstandard_plays_skin for all skin_slots,\nno hitnormal collision" --> I["Reuse index (reuse = true, 0 new files)"]
    H -- "No" --> J{"2. Pack into existing\nfresh PlannedRoleIndex?"}
    J -- "Compatible written, skin_slots,\nand single-hitnormal-set rule" --> K["Merge into shared index;\nreturn ONLY newly added files"]
    J -- "No" --> L["3. Reserve fresh index;\ncreate PlannedRoleIndex (safe even if kept is empty)"]
    I --> M["stage_roles (no duplicate non-reused files) + aligned default_copies::mark"]
    K --> M
    L --> M
    M --> N["publish() -> verify_compiled_osu & integrity::check"]
```

### A. Exact same-slot skin-fallback predicate (`crates/dawsu-export/src/mixdown.rs` + `crates/dawsu-hitsounding/src/rules.rs`)
- Promote `dawsu_hitsounding::rules::standard_plays_skin(folder: &FolderIndex, set: SampleSet, role: Hitsound, index: i32) -> bool` (`rules.rs:180`) to `pub`, and expose `pub fn folder_has_bare_hitsound(folder: &FolderIndex, role: Hitsound) -> bool` using the exact same `""`/`.wav`/`.mp3`/`.ogg` + `check_map_path` rules as `beatmap_file`.
- Inside `render_role_merge` (after peak-adjusted `volume` is computed), accept `skip_same_slot_skin: bool` and `folder: &FolderIndex`. Skip a `RoleFile` when `skip_same_slot_skin` is `true` **iff all 4 hold**:
  1. `file.layers.as_slice()` is a single layer `[(identity, v)]` with `*v == volume`.
  2. `source.lane(identity).or_else(|| target.lane(identity))` has `matches!(lane.source, LaneSource::Skin)`.
  3. `lane.plays_as()` equals `SampleIdentity::Standard { set, sound: Sound::Hit(role), .. }` with `set == file.set && role == file.role`. (Cross-set sounds like `drum-hitclap` in a `soft-hitclap` slot are **never** skipped.)
  4. `!folder_has_bare_hitsound(folder, file.role)`.
- `render_role_merge` returns:
  - `volume: i32`
  - `kept_files: Vec<(usize, RoleOutput)>` (preserving the original index into `merge.files` so `default_copies::mark` zips exact kept layers with zero misalignment)
  - `skin_slots: BTreeSet<(SampleSet, Hitsound)>` (every skipped slot; caller also adds `(object_normal, Hitsound::Normal)` when `!merge.has_hitnormal()` or when `Hitsound::Normal` was skipped).

### B. Safe shared-index packing in `IndexedMixes` (`crates/dawsu-export/src/mix_index.rs`)
Add in-plan fresh index tracking to `IndexedMixes`:

```rust
struct PlannedRoleIndex {
    index: u32,
    /// `(set, role)` -> `(extension, bytes)` already staged on this fresh index in this plan.
    written: BTreeMap<(SampleSet, Hitsound), (String, Vec<u8>)>,
    /// Slots earlier moments sharing this index rely on being absent (skin fallback).
    skin_slots: BTreeSet<(SampleSet, Hitsound)>,
    /// True if any earlier moment on this index relies on skin hitnormal (blocks ANY hitnormal file).
    needs_skin_hitnormal: bool,
    /// The single `(set, extension, bytes)` hitnormal written on this index, if any.
    hitnormal: Option<(SampleSet, String, Vec<u8>)>,
}
```

A candidate `PlannedRoleIndex` is compatible with a moment `(needed_files, needed_skin_slots, needs_skin_hitnormal)` iff:
1. **Single-hitnormal-set & skin-hitnormal rule (`LegacySkin.cs:609-633`, fixes Review Critical #2):**
   - If `needs_skin_hitnormal` and `cand.hitnormal.is_some()`: incompatible.
   - If `moment_hitnormal.is_some()` and `cand.needs_skin_hitnormal`: incompatible.
   - If `cand.hitnormal` is `Some(existing)` and `moment_hitnormal` is `Some(incoming)`: require `existing == incoming` (same `(set, ext, bytes)`). At most one distinct `Hitsound::Normal` file ever exists on a packed index, so even if Export's `default_copies::hold_back` later omits a default hitnormal, osu! can never fall back to a different set's custom hitnormal on that index.
2. **Written-vs-written:** For each `(set, role, ext, bytes)` in `needed_files`, if `cand.written` already contains `(set, role)`, its `(ext, bytes)` must be identical.
3. **New-written-vs-existing-skin:** No `(set, role)` in `needed_files` exists in `cand.skin_slots`.
4. **Existing-written-vs-new-skin:** No `(set, role)` in `needed_skin_slots` exists in `cand.written`.

Allocation order in `allocate_roles_packed(root, listing, folder, needed_files, needed_skin_slots, needs_skin_hitnormal)`:
1. **Read-only on-disk reuse (`self.reuse`, fixes Review Major #4):** Reuse an existing on-disk index only when:
   - if `needs_skin_hitnormal`, `!hitnormals.contains(&index)`;
   - `needed_skin_slots.iter().all(|&(s, r)| standard_plays_skin(folder, s, r, index as i32))` (full osu!lazer R11–R13 lookup including `.ogg`, `.mp3`, extensionless, case-folding, and `Gameplay/`);
   - every file in `needed_files` exists on disk with matching bytes via `has_contents(...)`.
   Never write new files onto a pre-existing on-disk index (protects sibling diffs and `publish()`'s `occupied_indexes` guard).
2. **Pack into existing fresh `PlannedRoleIndex` (`self.planned_roles`, lowest index first):** If compatible, merge into `cand` and return `(cand.index, false, newly_added_indices)` where `newly_added_indices` contains ONLY files not already staged on `cand.index` (preventing duplicate non-reused `StagedMix` entries in `publish()`).
3. **Reserve fresh index (fixes Review Critical #3):** Call `self.reserve()` (which always returns an unused index `>= 2`), insert a new `PlannedRoleIndex`, and return all `needed_files` to stage once. Even when `needed_files` is empty (e.g. `NoHitnormal` pure-skin addition on a `sampleIndex = 1` map), reserving a clean unused index `>= 2` writes **0 files** and compiles cleanly under both `Placement::GreenLines` and `Placement::OnObjects` with zero spurious green lines.

### C. Wire `merge_moment` & fix Save's silent cross-set loss (`crates/dawsu-application/src/mixes.rs` + `document.rs`)
- **Remove `roles.by_files` completely** from `RoleMerges` and `merge_moment` (fixes Review Critical #1 and frees ~8 LOC so `mixes.rs` stays `<= 949` non-test LOC!). `roles.by_layers` stays valid because identical `layers` produce identical `kept_files`, `skin_slots`, and `needs_skin_hitnormal`.
- **Cache `FolderIndex` once in `RoleMerges`** (`folder_index: Option<FolderIndex>`) alongside `folder_listing` (fixes Review Minor #7) and pass `&FolderIndex` into `render_role_merge` and `allocate_roles_packed`.
- **Align `default_copies::mark`:** Zip `&mut self.staged[before..]` against `newly_added_indices.iter().map(|&i| merge.files[kept[i].0].layers.as_slice())`.
- **Remove `mix_files.staged.retain(|mix| !crate::default_copies::is_held(mix));` at `document.rs:514`.**
- `prepare_by_role` (Save) passes `skip_same_slot_skin = true`; `prepare_with_options` (Export, Copy, Generate) keeps `skip_same_slot_skin = false` by default so `R-EXPORT-DEFAULT-COPIES` review UI and existing tests stay intact.

---

## 4. Tasks

### Task 1 — Expose `standard_plays_skin` + `folder_has_bare_hitsound` and add skin-slot omission in `render_role_merge`
- **Files:** `crates/dawsu-hitsounding/src/rules.rs`, `crates/dawsu-export/src/mixdown.rs`.
- **Acceptance criterion:** With `skip_same_slot_skin = true`, single-layer `LaneSource::Skin` slots matching `(file.set, file.role)` at `v == volume` with no bare `<sound>.*` in `folder` are omitted from rendered outputs and recorded in `skin_slots`. Cross-set default sounds, volume-scaled skin sounds, multi-layer mixes, custom samples, and bare-shadowed slots are always rendered.
- **Verification:** Unit tests in `crates/dawsu-export/src/mixdown.rs` covering all 5 cases (`cargo test -p dawsu-hitsounding -p dawsu-export --locked`).

### Task 2 — Add `PlannedRoleIndex` safe packing to `IndexedMixes`
- **Files:** `crates/dawsu-export/src/mix_index.rs`.
- **Acceptance criterion:** Compatible fresh role sets pack onto one shared custom index and return only newly added files to stage; conflicting written bytes, written-vs-skin-slot conflicts, hitnormal-vs-skin-hitnormal conflicts, two distinct hitnormal sets `(Normal, Normal)` vs `(Soft, Normal)`, and pre-existing on-disk indexes with `.ogg` / `Gameplay/` skin-slot collisions are never packed/reused together; empty `needed_files` handles reuse/packing/fresh-reserve cleanly with 0 files written.
- **Verification:** Unit tests in `crates/dawsu-export/src/mix_index.rs` covering all cases (`cargo test -p dawsu-export --locked`).

### Task 3 — Wire `merge_moment` and fix Save's cross-set filter
- **Files:** `crates/dawsu-application/src/mixes.rs`, `crates/dawsu-application/src/document.rs`, `crates/dawsu-application/tests/document.rs`.
- **Acceptance criterion:** `roles.by_files` removed, `FolderIndex` cached in `RoleMerges`, `prepare_by_role` enables `skip_same_slot_skin = true`, `stage_roles` stages only newly added files, `default_copies::mark` aligns with kept `RoleFile` indices, `document.rs:514`'s blanket `retain(!is_held)` removed, `mixes.rs` stays `<= 949` non-test LOC, and `publish()` succeeds with zero duplicate-write errors.
- **Verification:**
  1. Issue #262 6-circle cross-set regression test in `crates/dawsu-application/tests/document.rs`: Save writes only the 5 necessary cross-set files across indexes 2–3, zero same-slot skin copies, decoded audio matches authored sounds on reopen, and re-saving is byte-identical.
  2. Update `save_never_writes_unmodified_default_sound_copies_on_role_mix` (`tests/document.rs:601`) to assert `["normal-hitnormal3.wav", "soft-hitwhistle2.wav", "test.osu"]` (`1000 ms` reuses existing `normal-hitnormal3.wav` with 0 new files; `2000 ms` writes only the 1 necessary cross-set `soft-hitwhistle2.wav` holding `drum-hitwhistle`).
  3. Add 3-moment `skin_slots` sequence test (M1: `drum-hitwhistle` + skin `soft-hitclap`; M2: custom `soft-hitfinish`; M3: `drum-hitwhistle` + skin `soft-hitfinish` -> M1 & M2 share index 2, M3 gets index 3).
  4. Add fresh custom hitnormal + skin-hitnormal separation test (proving they get separate indexes).
  5. Add `NoHitnormal` pure-skin addition test on a `sampleIndex = 1` map under both `Placement::GreenLines` and `Placement::OnObjects` (0 files written, zero refusal / zero spurious green lines).
  6. Run `cargo test -p dawsu-application --test document --locked`.

### Task 4 — Verify `verify.rs`, `integrity.rs`, Export/Copy/Generate, and full workspace gate
- **Files:** `crates/dawsu-application/src/default_copies.rs` (add Export hitnormal-packing regression test), `crates/dawsu-application/tests/document.rs` (verify `verify_compiled_osu` and `integrity::check` clean on packed shared indexes with omitted skin slots).
- **Acceptance criterion:** `verify_compiled_osu` and `integrity::check` pass clean on packed shared indexes with omitted skin slots; Export test with default `normal-hitnormal` + custom `soft-hitclap` alongside custom `soft-hitnormal` + custom `soft-hitfinish` proves `hold_back` cannot corrupt Moment 1's hitnormal; all existing `default_copies` tests pass; `architecture` LOC ratchets pass; full workspace gate green.
- **Verification:**
  - `cargo test -p dawsu-hitsounding -p dawsu-export -p dawsu-application --locked`
  - `cargo test -p dawsu-application --test architecture --locked`
  - `node tools/verify-handoff.mjs --auto`

---

## 5. Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Silent cross-set sound loss (currently live on `HEAD` at `document.rs:514`) | Remove blanket `retain(!is_held)` once `skip_same_slot_skin = true` handles exact same-slot omissions; verify written audio bytes on reopen. |
| `roles.by_files` bypassing `skin_slots` compatibility checks | Remove `roles.by_files` completely; `allocate_roles_packed` is the single source of deduplication & packing. |
| Export `default_copies::hold_back` exposing another set's custom hitnormal on a packed index | Allow at most one distinct `Hitsound::Normal` file per `PlannedRoleIndex` (`existing == incoming`). |
| Empty `kept_files` falling back to index `0` and failing `Placement::OnObjects` | Reserve/reuse a clean unused index `>= 2` with 0 files written instead of forcing index `0`. |
| On-disk reuse shadowed by `.ogg`, `.mp3`, case variants, or `Gameplay/` | Use `pub rules::standard_plays_skin(folder, set, role, index)` (osu!lazer R11–R13 exact semantics). |
| `publish()` rejecting duplicate non-reused `StagedMix` entries (`mixes.rs:867`) | `allocate_roles_packed` returns only newly added files for `stage_roles`. |
| Writing new files onto a pre-existing on-disk index breaking sibling diffs (`mixes.rs:876`) | Pre-existing on-disk indexes in `self.reuse` remain strictly read-only reuse. |
| `crates/dawsu-application/src/mixes.rs` exceeding its `949` non-test LOC baseline | Removing `roles.by_files` frees ~8 LOC; put all filtering/packing logic in `dawsu-export`. |
| Pending ledger `claimed_names` on manually deleted files (`pending.rs:290-299`) | Low likelihood; fails closed safely with no silent corruption. |

---

## 6. Open assumptions

1. **Export / Copy / Generate same-slot copies:** This plan keeps `skip_same_slot_skin = false` in `prepare_with_options` so Export's `"Default sound copies"` review dialog (`R-EXPORT-DEFAULT-COPIES`) continues offering opt-in `"Write the copy"` without breaking existing tests, while still gaining safe shared-index packing. Flipping Export to also skip same-slot copies unconditionally is a 1-line toggle + `default_copies` test update if desired later.
2. **Save behavior for cross-set default sounds:** Follows Issue #262's expected result (write necessary cross-set files like `drum-hitclap` in `soft-hitclap2.wav` so osu! plays the authored sound) rather than `e9e5bfb`'s blanket zero-WAV filter.
3. **Exact Issue #262 6-circle fixture:** Build the 6-circle regression test directly from Issue #262's description (6 circles with 2–3 default skin sounds from mixed sample sets at uniform volume per circle, verifying only the 5 cross-set files are written across indexes 2–3).
