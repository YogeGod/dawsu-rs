# P2-02 workspace declutter, Pattern Stamp removal and P2-01b folding menus

Status: **built.** S1-S6 merged; `roadmap-tasks.json` P2-02 and P2-01b `passes: true`. Revision 1 (after `/plan-review`, 0 critical, 4 major, all fixed below) and the owner decisions of 2026-12-03 are in §7.
Source of truth: the vault's `DECISIONS.md` entries "Picture round: narrow top bar + default workspace (Yoge, 2026-12-03)" and "FIX-09 transport centering split out of P2-01". Picture-round plates: vault `design/p2-02-declutter-plates/round1-3.png`. The owner's Cubase screenshots set the zoom-slider placement.

## 1. Goal and non-goals

**Goal.** Ship the locked picture-round decisions as six small PRs. Each PR passes its own tests and leaves `main` releasable:

| Slice | What the user sees |
|---|---|
| S1 | Pattern Stamp is gone: menu item, dialog, Inspector "Rhythm Gallery" and the editing code. |
| S2 | First launch opens with the Side Panel closed. "Batch Volume & Scale" shows only when hits are selected. |
| S3 | Cubase-style zoom: a time-zoom `− slider + Fit` at the timeline's bottom-right corner and a lane-height slider on the right edge. The status-bar zoom is removed. |
| S4 | The Media tab table becomes `Name \| Folder \| Length`. Rate moves to the filter drawer only. |
| S5 | Drum Map Setup uses plain headers. In note, Out note and Channel hide behind "Show MIDI columns". |
| S6 (P2-01b) | Below ~1700 px the six menus fold into one `☰` button and the transport sits on the window centre. |

**Non-goals.**
- No change to Copy/Export (P2-f), drum-slot bounce names (P2-g) or the Keysounds roll.
- No new crates and no new dependencies.
- No redesign of the Inspector beyond hiding one section.
- The "bottom mode tabs / Playhead Behavior Cluster" in the P2-02 ledger title are Phase 4 items. Their plan says they need their own `/plan-doc` (roadmap plan, Phase 4 list), so they are out of scope here. The ledger title is narrowed in S2 (task S2.4).

## 2. Current state

Paths are relative to the repo root. Line numbers are as of `924782c`.

- **Pattern Stamp**
  - Logic: `crates/dawsu-editor-composer/src/batch.rs:317` (`pattern_stamp_step`), `:344` (`pattern_stamp`), `:572` (`PatternStampOptions`); re-exported at `crates/dawsu-editor-composer/src/lib.rs:20`.
  - Application: `crates/dawsu-application/src/edit_workflows.rs:2,107`; `crates/dawsu-application/src/lib.rs:158`; command `crates/dawsu-application/src/commands.rs:255-257`; scene field `crates/dawsu-application/src/view.rs:310,711`.
  - UI: menu `apps/native/src/menus_data.rs:48`; enable rule `apps/native/src/menus.rs:171`; dialog `apps/native/src/edit_dialogs.rs:6-7,39,45,50,66-69,100,127-141,200,230`; presets `apps/native/src/inspector.rs:848-901`; Inspector section `apps/native/src/inspector_selection.rs:619-656`.
  - Tests: `crates/dawsu-editor-composer/tests/batch.rs:389,418,460,510`; `apps/native/src/smoke_tests/wave2_layout.rs:640-649`.
  - Docs: `README.md`, `docs/FEATURE-COVERAGE.md:10`, `docs/PRODUCT.md:19`, `rust/MAP.md:57`, `docs/MASTER_ROADMAP.md:124`.
  - No saved preference or project field stores stamp state. Removing it needs no migration.
- **Side Panel default:** `crates/dawsu-application/src/preferences.rs:195` (`show_browser: true`).
  - The legacy migration at `:368` copies `browser_open`, so the value of anyone who already has a preferences file is kept.
  - Smoke tests that open the Media tab assume the panel is open: `apps/native/src/smoke_tests/media_browser.rs:74,141,220,355,391` and `apps/native/src/smoke_tests/wave2_layout.rs:113-139`.
- **Batch Volume & Scale:** `apps/native/src/inspector_selection.rs:539-580`, with `can_batch = !busy && has_sel` at `:553`.
  - Tests: `apps/native/src/smoke_tests/wave2_layout.rs:492-512,596-637`; `apps/native/src/smoke_tests/timeline_inspector_edit.rs:259,625`.
- **Zoom:**
  - The status-bar slider and Fit are at `apps/native/src/status.rs:14-15,46,145-165`.
  - Row height: `crates/dawsu-application/src/lib.rs:874` (getter), `:1021` (setter), default 30 at `:669`. It is saved per project (`crates/dawsu-application/src/project.rs:75`). The UI today is ±15 % steps in `apps/native/src/popovers.rs:130-137`.
  - The vertical lane scrollbar is 8 px wide at `apps/native/src/timeline.rs:969-980`.
  - There is **no horizontal scrollbar**; the overview strip does horizontal navigation.
- **Media table:** headers in `apps/native/src/browser_table.rs:92-115`; Rate filter at `apps/native/src/browser_filters.rs:315`. `MediaSampleEntry.rel_path` (`crates/dawsu-media-pool/src/index.rs:19`) gives the folder.
- **Drum Map Setup:** headers in `apps/native/src/drum_setup_table.rs:132-143`; cells from `:158`. Label assertions are in `apps/native/src/smoke_tests/drum_map_setup.rs:42-61,274`.
- **Top menus:** the frame, `menus::bar_width` and `MenuBar` are at `apps/native/src/lib.rs:786-806`; `apps/native/src/menus.rs:188`. No Alt-key menu access exists today.
- **Prototype for S6:** centring code `top_bar.rs` and its test `fix09_transport_center.rs` are saved in `E:/dawsu-build/patches/`.
- **File-size cap.** These files are over 800 non-test LOC (legacy ratchet): `apps/native/src/timeline.rs`, `apps/native/src/lib.rs`, `crates/dawsu-application/src/lib.rs`, `crates/dawsu-application/src/view.rs`. Any new code goes in new or small modules. `inspector.rs`, `prefs.rs` and `inspector_selection.rs` are near the cap. S1 shrinks them.

## 3. Design

Each slice is independent apart from the order noted. Every slice changes only `apps/native` plus the named crates.

```mermaid
flowchart TD
  S1[S1 Remove Pattern Stamp] --> S2[S2 Panels default + contextual Batch Volume]
  S2 --> S3[S3 Cubase zoom sliders]
  S1 --> S4[S4 Media Folder column]
  S1 --> S5[S5 Drum Map plain headers]
  S6[S6 / P2-01b folding menus + centred transport]
```

The arrows are merge order only: S1 frees lines in `inspector_selection.rs` and `inspector.rs`. S4, S5 and S6 can go in any order.

- **S1.** This is a deletion, like P1-01: delete code, tests, menu rows and docs together.
  - `PatternStampOptions` and `pattern_stamp_step` go away. `view.rs`'s `pattern_stamp_step` scene field goes too.
  - Check that nothing else reads `pattern_stamp_step`. The scout found only the Rhythm Gallery.
- **S2.**
  - Flip `show_browser` to `false` in `Preferences::default`. Existing users keep their saved value, so only new installs change.
  - Batch Volume: wrap the section at `inspector_selection.rs:539` in `if has_sel { … }` and delete the greyed-out branch.
- **S3.** Add a new module `apps/native/src/zoom_sliders.rs` (keeps `timeline.rs` and `status.rs` from growing).
  - Time zoom: `− slider + Fit` in a 20 px strip at the bottom-right of the timeline, right of the overview strip. It reuses `status.rs`'s log10 mapping (`zoom_slider_value`, `ZOOM_MIN/MAX`), moved into the new module.
  - Lane height: a vertical slider 12 px wide in the corner above the vertical scrollbar at `timeline.rs:969`. It calls `set_row_height` and is clamped to the existing popover range (`popovers.rs:130-137`).
  - Remove the slider and Fit from `status.rs`.
  - Changing zoom or row height already bumps `view_revision` through existing setters. Nothing new is added on the audio thread.
- **S4.** Folder = the first path component of `rel_path` (owner: top folder). A file directly in the root shows `—`.
  - Sorting lives in `dawsu-media-pool`: add `SortColumn::Folder` and its comparison arm (`crates/dawsu-media-pool/src/query.rs:212-217,375-387`), then folder, then name. Rate leaves the table; its filter in the drawer stays.
  - Check the `rel_path` separator where paths are built (`crates/dawsu-media-pool/src/index.rs:140`) and split on both `/` and `\`.
- **S5.** Rename the headers: `M` becomes `Mute`, `Aud` becomes `Listen`, `Sample / Output` becomes `Sample`, `osu! Lane` becomes `osu! lane`.
  - Add a `show_midi_columns: bool` to the dialog state. Default off; it lives for the session only, with no preference.
  - When off, skip the I-Note, O-Note and Ch header and cell columns.
- **S6 (P2-01b).** Restore `top_bar.rs` from `E:/dawsu-build/patches/`. Then:
  - When `bar_rect.width() < 1700`, draw one `☰` `menu_button` whose popup lists the six top menus as submenus, reusing `menus::show`'s builders.
  - With the menus folded there is room, so `centered_offset` centres the transport.
  - Alt-key menu access does not exist today, so none is added (see §6).

## 4. Tasks

Each task finishes with `cargo nextest run -p <crates>`, `cargo clippy … -D warnings` and the architecture ratchet. Each PR also runs `node tools/verify-handoff.mjs --auto` once, then gets an independent `/ready-review` and a manual GUI check on a copied map.

### S1: remove Pattern Stamp (branch `p2-02-s1-remove-pattern-stamp`, about 1 h)

1. Delete the composer functions and options, the application re-exports and method, the `patternStamp` command, the scene field, the menu row and enable rule, the dialog arm, `RhythmPreset`/`rhythm_presets` and the Rhythm Gallery section.
   - **Accept:** `git grep -i -e pattern_stamp -e patternStamp -e "Pattern stamp" -e "Rhythm Gallery" -e rhythm_presets -- crates apps` is empty.
2. Delete the stamp tests (`batch.rs:389-…`, `edit_dialogs.rs:230`, `inspector.rs:899`, `wave2_layout.rs:640-649`). No other test is weakened.
   - **Accept:** `cargo nextest run -p dawsu-editor-composer -p dawsu-application -p dawsu-native` is green.
3. Add the smoke test `menus_have_no_pattern_stamp`: the Edit menu has no "Pattern stamp…" and the Inspector shows no "Rhythm Gallery".
   - **Accept:** the test passes, and it fails on `924782c`.
4. Docs: README, FEATURE-COVERAGE, PRODUCT, `rust/MAP.md`, CHANGELOG ("Removed: Pattern Stamp").
   - **Accept:** the grep from step 1 over `README.md docs rust` returns only CHANGELOG/MASTER_ROADMAP history lines.

### S2: first-launch panels and contextual Batch Volume (about 45 min)

1. `show_browser` default becomes `false`. Add the test `default_preferences_start_with_side_panel_closed`, and keep the legacy-migration test at `preferences.rs:448`.
   - **Accept:** the unit test passes.
2. Smoke tests that need the Media tab open the Side Panel explicitly in their setup (ribbon toggle), rather than relying on the default. Their assertions are not changed.
   - **Accept:** `media_browser.rs` and `wave2_layout.rs` are green.
3. Hide Batch Volume & Scale when nothing is selected. Add the smoke test `batch_volume_shows_only_with_selection`: with no selection the label is absent, and after selecting one hit it is present and enabled.
   - **Accept:** the new test passes, and the existing batch tests at `wave2_layout.rs:492-512,596-637` still pass after their setup selects hits first.
4. Narrow the P2-02 ledger title to the declutter items. Add a P4 note that the bottom mode tabs and Playhead Behavior Cluster stay in Phase 4.
   - **Accept:** `roadmap-tasks.json` still parses.

### S3: Cubase-style zoom sliders (about 2 h)

1. New `zoom_sliders.rs`: move `zoom_slider_value`, `ZOOM_MIN` and `ZOOM_MAX` there from `status.rs`, along with their existing tests.
   - **Accept:** the moved tests pass.
2. Time-zoom strip (`−`, slider, `+`, `Fit`) at the timeline's bottom-right. Dragging changes `ms_per_px` and keeps the playhead's screen x if it is visible, otherwise the view centre. `−`/`+` step the same factor as one Ctrl+wheel notch.
   - **Accept:** smoke `time_zoom_slider_zooms_and_fit_fits` covers a drag right that zooms in, `+`/`−` that change `ms_per_px` by the wheel factor, and Fit that shows the whole song.
3. Lane-height slider on the right edge above the scrollbar.
   - **Accept:** smoke `lane_height_slider_sets_row_height` drags up, after which `row_height()` increases, is clamped to the popover range and is saved with the project.
4. Remove the zoom and Fit from `status.rs`.
   - **Accept:** smoke `status_bar_has_no_zoom`. No existing test is weakened; tests that used the status-bar Fit switch to the new Fit.
5. Manual GUI check: both sliders sit like the owner's Cubase screenshots at 1280 and 1920 px, and they don't overlap the overview strip, the scrollbar or the Side Panel fold button.

### S4: Media table Folder column (about 45 min)

1. Add `folder_of(rel_path) -> &str` (first component, `—` if none) with unit tests for a nested path, a root-level file, and `\` and `/` separators.
2. Columns become `Name | Folder | Length`. Sorting on Folder works; the Rate column is gone and the Rate filter is unchanged.
   - **Accept:** extend `media_browser.rs` with: the Folder header is present, Rate is absent, and a Folder sort orders by folder.

### S5: Drum Map plain headers (about 45 min)

1. Rename the headers and add the "Show MIDI columns" checkbox, default off. Update the label assertions in `drum_map_setup.rs:42-61,274` to the new names. This is a rename, not a weakening: the same number of headers is checked per mode.
   - **Accept:** smoke `drum_map_midi_columns_toggle`: with the box off, "In note" is absent; after ticking it, "In note", "Out note" and "Channel" are present. The 1024x640 viewport check still passes.

### S6 / P2-01b: folding menus and centred transport (about 1.5 h)

1. Restore `top_bar.rs` and `fix09_transport_center.rs` from the patch folder.
2. Below 1700 px, show `☰` in place of the six menus. Its popup holds File…Help as submenus with the same items and enable rules.
   - **Accept:** smoke `narrow_window_menus_fold_into_one_button` at 1280 px: "File" as a top-level label is absent, `☰` is present, and clicking it then "File" shows "Open…". At 1920 px the six menus are visible.
3. Centring.
   - **Accept:** `transport_centered_at_1280_and_1920`, with `|transport.center.x - window.center.x| <= 1 px` at **both** widths (the full plan criterion, restored), plus `long_diff_name_truncates_without_overlap`.
4. Manual GUI check at 1280, 1600 and 1920 px.

## 5. Risks and mitigations

| Risk | Mitigation |
|---|---|
| S1 deletes a helper that other code still uses (`pattern_stamp_step` in a scene snapshot) | The step 1 grep must be empty, plus a workspace check and clippy. |
| S2 changes the first-launch layout and breaks smoke tests that assumed the panel was open | The tests open the panel explicitly; their assertions stay. |
| S2 hiding a section shifts the Inspector's layout and confuses existing tests | Tests select hits before batch actions; `timeline_inspector_edit.rs` tests are re-run. |
| S3 sliders overlap the overview strip, the scrollbar or the fold button at small sizes | The manual check at 1280/1920, plus a kittest assertion that the slider rects don't intersect the overview rect or the scrollbar rect. |
| S3 per-frame cost | Two widgets, no allocation per frame. |
| S5 renamed labels break muscle memory for Cubase users | Owner decision; the tooltips keep the old Cubase term, e.g. "Mute (M)". |
| S6 the folded menu misses an item or an enable rule | It reuses `menus::show` builders, not copies; the smoke test opens File→Open… from the folded menu. |
| Fold breakpoint wrong at another font scale; fold/unfold flicker at the boundary | Fold when the measured menu-row width + transport width + chip floor + Export/Save reserve exceeds the bar width, using last frame's widths, with 16 px hysteresis (unfold only when 16 px more room). |
| Files over the LOC cap | New code goes in `zoom_sliders.rs`, `top_bar.rs` and helpers; S1 removes about 200 lines first. |

## 6. Open assumptions

1. **Fit placement:** next to the bottom-right time slider. The owner has not confirmed this; it is the default unless overridden.
2. **No horizontal scrollbar exists.** The Cubase screenshots show the zoom at the end of a horizontal scrollbar. Here it sits at the bottom-right of the timeline, right of the overview strip. Adding a real horizontal scrollbar is not planned.
3. **Alt-key menu access:** none exists today, so S6 adds none.
4. **Rate column:** removed from the table only. The Rate filter in the drawer stays (`browser_filters.rs:315`).
5. **Project files:** no project or preference format changes. Removing Pattern Stamp touches no saved field (scout-verified; re-check in S1 step 1).
6. **"Show MIDI columns":** remembered for the session only, not saved. Saving it is easy to add if wanted.

## 7. Revision 1: plan-review fixes and owner decisions (supersedes the matching text above)

**Owner decisions, 2026-12-03:**
- Batch Volume & Scale is shown when hits are selected **or** a range is marked (`scene.range.is_some()`), and hidden otherwise.
- The ruler tool row's Zoom out / Zoom in / Fit all / shorter / taller lane buttons (`apps/native/src/timeline.rs:1221-1250`) are **removed**. The new corner sliders replace them. Keys G/H, the ±2 px lane commands and View › Fit difficulty stay.
- The Media Folder column shows the **top folder** under the library.

**S1 additions.**
- Also delete:
  - `active_bar_ms` (`apps/native/src/inspector.rs:836`);
  - `quantize_stamp_volume` (`crates/dawsu-editor-composer/src/batch.rs:603`, re-exported at `lib.rs:20`) and its tests;
  - the `EditDialog` fields `preset` and `snap_to_objects` (`apps/native/src/edit_dialogs.rs:21-22`), if nothing else uses them;
  - the `PatternStampOptions` `Default` impl;
  - the doc comments at `apps/native/src/lib.rs:204`, `edit_dialogs.rs:2-4` and `inspector.rs:2,833`.
- Keep `near_any` and `Target`, which `plan_batch` still uses (`batch.rs:237`).
- The grep gains `-e active_bar_ms -e quantize_stamp`.
- The docs list gains `docs/wiki/First-Project.md:49`, `rust/TESTS.md:58,80` and `README.md:21`.

**S2 fixes.**
- **S2.2:** the real breakage is `apps/native/src/smoke_tests/wave2_layout.rs:95-139`, which starts by clicking "Hide Side Panel". That test opens the panel first. The `media_browser.rs` tests already set `show_browser = true`. Run the full `-p dawsu-native` suite, because the timeline width depends on `show_browser` (`apps/native/src/lib.rs:367`).
- **S2.3** is an **owner-approved contract change**:
  - Replace the comment at `inspector_selection.rs:539` with the new rule.
  - Invert `wave2_layout.rs:492-512`: with no selection and no range, the section is absent; with a range and no selection, it is present and "Edit range…" is enabled.
  - Move the `timeline_inspector_edit.rs:625` header assertion to after the `Ctrl+A` at `:626`.
  - Tests: `batch_volume_shows_only_with_selection_or_range`, covering three cases: neither, selection only, range only.
- The claim "only new installs change" is narrowed: users whose saved file lacks the `BrowserOpen`/`show_browser` key also get the new default (`preferences.rs:20,368`).

**S3 fixes.**
- **Time-zoom slider.** It goes through the same path as `status::Ask::Zoom` (`apps/native/src/lib.rs:1010-1014`), keeping the FIX-05 `View::zoom_out_cap`. `−`/`+` use `view.zoom_at(anchor, factor, cap)`, like the ruler buttons did. This is native view state, not an `Application` setter, so the claim that it bumps `view_revision` is dropped.
- `time_zoom_slider_zooms_and_fit_fits` adds an assertion that dragging to the minimum stops at the cap.
- **S3.3** saves the project, reloads it and checks `row_height()`. `set_row_height` clamps to 20-65 and does not mark the project dirty (`crates/dawsu-application/src/lib.rs:1021-1024`), so the save is explicit in the test.
- **S3.4** rewrites `apps/native/src/smoke_tests/fix05_scroll_zoom.rs:183-184` against the new strip, keeping its cap assertion.
- **S3.5 (new):** remove the ruler-row zoom and lane buttons.
  - Test: `ruler_row_has_no_zoom_buttons`.
  - Every existing test that clicked them switches to the corner sliders or the G/H keys, with its assertions kept.

**S4:** `cargo nextest run -p dawsu-media-pool -p dawsu-native`, plus a unit test for `SortColumn::Folder` in `query.rs`.

**S5 fixes.**
- Full rename map: `M`→`Mute`, `I-Note`→`In note`, `O-Note`→`Out note`, `Ch`→`Channel`, `Aud`→`Listen`, `Sample / Output`→`Sample`, `osu! Lane`→`osu! lane`.
- The header (`drum_setup_table.rs:134`, fixed 11-entry array) and the cells (`sound_row`, `:158`) both come from **one** column list filtered by `show_midi_columns`, so they cannot misalign.
- Update the `#[expect(clippy::too_many_arguments)]` reason text.
- Tooltips keep the Cubase term, for example "Mute (M)".

**S6 fixes.**
- **S6.1:** first commit `top_bar.rs` and `fix09_transport_center.rs` from `E:/dawsu-build/patches/` as their own commit, because the folder is outside git.
- Then **rewrite** the `< 1920` branch of `transport_centered_at_1280_and_1920`: require `|transport.center.x - window.center.x| <= 1 px` at 1280, 1600 and 1920, folded or not.
- Use the measured fold rule with hysteresis from §5; the fixed "< 1700 px" text above is superseded.
- The fold button uses the project icon set (`chrome::icon`) with the accessible label "Menus", not a ☰ glyph.
- Check that a kittest click opens an egui 0.37 submenu; if it only opens on hover, the test uses hover.
