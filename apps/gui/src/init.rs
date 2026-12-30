//! Initial state for one editor window.

use super::*;

impl Native {
    pub(super) fn new(#[allow(unused_mut)] mut app: Application, update_state: std::sync::Arc<updater::StagedUpdate>, initial_zoom: f32) -> Self {
        #[allow(unused_mut)]
        let mut prefs = prefs::Prefs::default();
        #[cfg(not(test))]
        {
            if app.preferences().auto_check_updates {
                prefs.start_update_check(&update_state, true);
            }
            // Load the saved Map Preview skin's playback-only hitsounds in production only so
            // headless smoke_tests remain isolated from %LOCALAPPDATA% and osu.Game.Resources.dll.
            app.set_preview_skin_audio(skin::read_pick());
        }
        let song_height = timeline_ux::clamp_song_height(app.preferences().song_bar_height);
        let sizes = panel_sizes::PanelSizes::read(app.data_root());
        Self {
            app,
            view: timeline::View { song_height, sizes, ..timeline::View::default() },
            lanes: timeline::Lanes::default(),
            song: timeline::Song::default(),
            rows_for: None,
            song_generation: 0,
            transport: transport::Transport::default(),
            follow: follow_ui::FollowState::default(),
            token: None,
            inspector: inspector::Inspector::default(),
            scene: None,
            palette: palette::Palette::default(),
            browser: browser::Browser::default(),
            drums: dawsu_application::drum_view::DrumView::for_editor(),
            drum_view: None,
            drum_rev: 0,
            drum_ui: drums::DrumUi::default(),
            auto_opened_drum_picker_for: None,
            keys_mode: false,
            roll: roll::Roll::default(),
            roll_for: None,
            mixer: mixer::Mixer::default(),
            mixer_rect: None,
            prompt_open: false,
            prompt_cache: prompts::PromptCache::default(),
            tool_picker: None,
            color_popover: color_popover::ColorPopoverState::default(),
            slider_popover: slider_popover::SliderPopoverState::default(),
            folder_menu: folder_dnd::FolderMenuState::default(),
            export: export::Export::default(),
            stem_window: stems::StemWindow::default(),
            kit_bounce: bounce::KitBounce::default(),
            key_bounce: bounce::KeyBounce::default(),
            prefs,
            start: start::Start::default(),
            feedback: Default::default(),
            zoom: None,
            // Test builds never auto-open the first-run tour: its "done" marker is in the real
            // %LOCALAPPDATA%, so on a fresh machine (the release CI runner) it covered the editor
            // and swallowed the headless tests' clicks and drags.
            #[cfg(not(test))]
            quick: quick_start::QuickStart::default(),
            #[cfg(test)]
            quick: quick_start::QuickStart::without_auto_open(),
            closing: closing::Closing::default(),
            drum_vst: drum_vst::DrumVstWindow::default(),
            revert: revert::Revert::default(),
            zones: workspace_zones::ZoneRects::default(),
            ribbon: diagnostics::Ribbon::default(),
            map_preview: true,
            preview_window: false,
            preview: preview::Preview::default(),
            midi_import: midi_import::MidiImport::default(),
            lane_options: popovers::LaneOptions::default(),
            shared_base: shared_base::SharedBase::default(),
            toasts: toasts::Stack::default(),
            add_lane: add_lane::AddLane::default(),
            lane_menu: lane_menu::LaneMenu::default(),
            bulk_delete: None,
            copy: copy_dialog::CopyDialog::default(),
            generate: prompts::GenerateDialog::default(),
            export_osz: prompts::ExportOszDialog::default(),
            time_sig: time_sig::TimeSignatures::default(),
            edit_dialog: edit_dialogs::EditDialog::default(),
            quasimode: quasimode::Quasimode::default(),
            keys_quasimode: quasimode::Quasimode::default(),
            stroke: false,
            musical_typing: false,
            writes: announce::Seen::default(),
            playback_start: dawsu_application::presentation::PlaybackStart::default(),
            sound_sets: sound_sets::SoundSets::default(),
            update_state,
            strip_matched: std::collections::HashMap::new(),
            strip_leniency: shared_base::DEFAULT_LENIENCY_MS,
            selection_stamp: None,
            last_zoom: initial_zoom,
            osu_link_rx: None,
            debug_drawer: debug_drawer::DebugDrawer::default(),
            sample_editor_ui: sample_editor::SampleEditorUiState::default(),
            overview: overview_screen::State::default(),
            #[cfg(test)]
            open_map_dialog_requests: 0,
            #[cfg(test)]
            import_osz_dialog_requests: 0,
            #[cfg(test)]
            open_keysound_dialog_requests: 0,
            #[cfg(test)]
            attach_stem_dialog_requests: 0,
        }
    }
}
