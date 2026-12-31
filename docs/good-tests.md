# Good tests

These tests caught a real mistake between 25 November and 25 December 2026. Each one already existed,
went red because of a mistake in dawsu!, and dawsu! was then corrected. Do not delete or weaken them in
a clean-up. A test that is not listed is not bad: it only did not catch anything in those 30 days.

Checked in the failed GitHub runs (GitHub has them from 10 December) and in the Claude and Codex
sessions on the owner's computer. Failures from a slow computer, and tests that changed because
dawsu! changed on purpose, do not count.

| Test | What it caught | When and where |
|---|---|---|
| [`both_sides_keep_their_changes_over_several_exports`](../crates/dawsu-application/tests/unit/project_file/tests/to_osu/newer.rs) | In-progress export fix lost a change the mapper made in osu!; production code was corrected. Later reds were deliberate fix-removal checks. | 2026-12-24, on the PC |
| [`reopened_hs_ownership_removes_only_created_circles_and_survives_undo`](../crates/dawsu-application/tests/unit/tests/project_workflow/editor_session.rs) | New follow-after-osu!-save code wrongly accepted a stale circle record, so no save-problem review appeared. Follow logic was fixed. | 2026-12-23, on the PC |
| [`the_rebuild_list_finds_filters_and_plays_sounds_without_changing_the_ticks`](../apps/gui/tests/unit/smoke_tests/drum_sounds.rs) | New velocity bar gave its play buttons the same names as the sound list's buttons; the buttons were renamed. | 2026-12-23, on the PC |
| [`three_tier_source_priority_prefers_notenames_then_cradle_then_preset`](../crates/dawsu-application/tests/unit/tests/drum_rebuild.rs) | Rebuild ticked an extra choke from another kit just because it shared a note number; matching was fixed. | 2026-12-23, on the PC |
| [`every_corner_radius_comes_from_the_theme`](../apps/gui/tests/unit/smoke_tests/one_radius.rs) | New velocity bar hard-coded its corner radius instead of using the theme; the bar was corrected. | 2026-12-23, on the PC |
| [`sample_editor_d2_d3_tabs_dynamics_layer_b_bounce_and_undo`](../apps/gui/tests/unit/smoke_tests/sample_editor_d2_d3.rs) | New checkbox screen-reader names duplicated module titles, so two controls were called Compressor; renamed them to Use Compressor. | 2026-12-22, on the PC |
| [`production_rs_files_respect_non_test_loc_cap_and_ratchet`](../tests/architecture/architecture.rs) | sample_editor.rs grew to 814 lines, over the 800-line project limit; part was moved into a new module. | 2026-12-22, on the PC |
| [`vst3_pack_dialog_group_edits_in_the_sample_editor`](../apps/gui/tests/unit/smoke_tests/pack_maker.rs) | A review fix left an old failed render recorded, so the pack Sample Editor never opened; a successful render now clears it. | 2026-12-22, on the PC |
| [`an_exact_name_wins_and_other_spellings_never_cross_a_sample_or_an_index`](../crates/dawsu-hitsounding/tests/drums.rs) | A change made an index-1 drum row point at a missing file instead of the skin's sound; the change was reverted. | 2026-12-22, on the PC |
| [`a_mix_with_the_silent_hitnormal_is_written_without_asking`](../crates/dawsu-application/tests/unit/default_copies.rs) | New silent-hitnormal export code wrongly left default-sound files to ask about; the export mixing code was fixed, test unchanged. | 2026-12-22, on the PC |
| [`recovery_after_deleting_an_owned_circle_keeps_original_ownership`](../crates/dawsu-application/tests/unit/tests/tick_sound_saves.rs) | New precise-timestamp code broke autosave recovery after deleting a hit; the recovery comparison was fixed. | 2026-12-20, on the PC |
| [`rebuild_from_instrument_takes_the_users_kick_default`](../crates/dawsu-application/tests/unit/drum_library_osu_target_tests.rs) | Rebuild kept the old kick sound slot after the user changed their default; production code was fixed. | 2026-12-20, on the PC |
| [`validates_songs_containment_and_rejects_traversal`](../crates/dawsu-live-sync/tests/unit/protocol.rs) | Live Sync rejected song paths written with backslashes on Linux and macOS; the path check now converts them. | 2026-12-16, GitHub run 49889507293 |
| [`drum_map_setup_scroll_room_is_generous_on_900p_and_1080p`](../apps/gui/tests/unit/drum_setup.rs) | A layout change squeezed the Drum Maps list too small on short windows; the list height was corrected. | 2026-12-16, GitHub run 49704231305 |
| [`double_click_cycles_the_section_first_clicked_even_when_the_scroll_moves_it`](../apps/gui/tests/unit/smoke_tests/overview_listen_sections.rs) | A background update between two clicks forgot the first clicked section, so double-click cycled the wrong one. | 2026-12-13, GitHub run 49142619077 |
| [`top_bar_search_button_keeps_transport_centered_with_long_map_name`](../apps/gui/tests/unit/smoke_tests/ux_wave1.rs) | Adding the Focus/Studio switch to the top bar pushed the play controls off centre; the layout code was fixed. | 2026-12-12, on the PC |
| [`top_bar_search_button_opens_palette_and_keeps_transport_centered`](../apps/gui/tests/unit/smoke_tests/ux_wave1.rs) | Adding the Focus/Studio switch to the top bar pushed the play controls off centre; the layout code was fixed. | 2026-12-12, on the PC |
| [`drum_instrument_filter_in_the_menu_types`](../apps/gui/tests/unit/smoke_tests/toolbar_collapse.rs) | In a narrow window the mode switch covered the toolbar's more button, so its menu could not open; layout fixed. | 2026-12-12, on the PC |
| [`drum_instrument_list_in_the_menu_picks`](../apps/gui/tests/unit/smoke_tests/toolbar_collapse.rs) | In a narrow window toolbar controls overlapped, so the drum instrument list would not open from the menu; layout fixed. | 2026-12-12, on the PC |
| [`moved_controls_work_from_the_menus`](../apps/gui/tests/unit/smoke_tests/toolbar_collapse.rs) | In a narrow window toolbar controls overlapped, so controls moved into the menu did not work; layout fixed. | 2026-12-12, on the PC |
| [`export_and_copy_primary_controls_fit_inside_cramped_viewport`](../apps/gui/tests/unit/smoke_tests/export_copy.rs) | New toolbar collapsing left an export control missing in a cramped window; layout code was fixed and the test left unchanged. | 2026-12-12, on the PC |
| [`color_popover_fits_cramped_viewport_and_escape_preserves_selection`](../apps/gui/tests/unit/smoke_tests/track_event_colors.rs) | New toolbar collapsing broke the Track Color popover fitting a cramped window; layout code was fixed, test unchanged. | 2026-12-12, on the PC |
| [`no_blocking_sleep_or_raw_fs_write_in_production_sources`](../apps/gui/tests/architecture.rs) | Sign-in wait loop slept inside the app's UI crate, which project rules ban; the loop was moved into the test-helper crate. | 2026-12-12, on the PC |
| [`grid_lines_run_through_every_row`](../apps/gui/tests/unit/smoke_tests/overview_listen_sections.rs) | Hiding grid lines in Objects snap also removed them from Overview rows; fixed to hide only editor lanes. | 2026-12-12, on the PC |
| [`a_left_out_default_copy_never_moves_unlisted`](../crates/dawsu-application/tests/unit/export/tests/output_and_cleanup.rs) | A new mix-reuse change reused circle indexes too broadly, so a left-out default copy was no longer held. The code was narrowed. | 2026-12-11, on the PC |
| [`header_with_zoom_fits_at_1024x640`](../apps/gui/tests/unit/smoke_tests/overview_ruler_zoom.rs) | Draft integrity check pushed the Open in editor button off a small window; the header layout was changed. | 2026-12-11, on the PC |
| [`preferences_f1_tabs_filter_isolation_toggle_and_close`](../apps/gui/tests/unit/smoke_tests/palette_menus_prefs_modes.rs) | A long new shortcut description widened the Shortcuts list and broke Preferences tab clicks; the description was shortened. | 2026-12-05, on the PC |
| [`compact_ribbon_fits_1024px_without_overflow_and_full_keeps_insert_vol_visible`](../apps/gui/tests/unit/ribbon.rs) | A new Typing button made the toolbar too wide at 1024 px; it was moved to the status bar. | 2026-12-04, on the PC |
