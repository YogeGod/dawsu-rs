//! The menu and shortcut commands the editor hands to the window (`requested_edit`): they open a
//! dialog, a picker or a folder, or copy a timestamp, here in `Native` (moved out of `lib.rs`).

use crate::{Native, prefs, toasts};
use eframe::egui;

impl Native {
    /// Runs the command the editor asked for, when the window owns it; others stay requested.
    pub(crate) fn run_requested_command(&mut self, ctx: &egui::Context, editing: bool) {
        match self.app.requested_edit() {
            Some("newDiff") => {
                self.app.take_requested_edit();
                self.inspector.open_new_difficulty(&self.app);
            }
            Some("openFolder") => {
                self.app.take_requested_edit();
                prefs::open_folder(&mut self.app, dawsu_application::folders::Folder::Map);
            }
            Some("openHitsoundFolder") => {
                self.app.take_requested_edit();
                prefs::open_folder(&mut self.app, dawsu_application::folders::Folder::Library);
            }
            Some("importOsz") => {
                self.app.take_requested_edit();
                self.pick_and_import_osz();
            }
            Some("exportOsz") => {
                self.app.take_requested_edit();
                self.export.open_at(crate::export::places::Place::Osz);
            }
            Some("jumpToTime") => {
                self.app.take_requested_edit();
                self.transport.open_jump(self.app.visual_position_ms());
                ctx.request_repaint();
            }
            Some("copyOsuTimestamp") => {
                self.app.take_requested_edit();
                let stamp = (editing && !self.keys_mode)
                    .then(|| dawsu_application::presentation::selection_timestamp(&self.app))
                    .flatten()
                    .unwrap_or_else(|| dawsu_application::presentation::modding_timestamp(self.app.visual_position_ms(), &[]));
                ctx.copy_text(stamp.clone());
                self.app.set_status(format!("Copied {stamp}"));
                toasts::show(toasts::Input { tone: "info", title: "Copied osu! timestamp".into(), body: stamp, ..Default::default() });
            }
            Some("reviewOutput") => {
                self.app.take_requested_edit();
                self.open_export();
            }
            Some("makeHitsoundPack") => {
                self.app.take_requested_edit();
                self.open_vst3_kit_modal(editing, true);
            }
            Some("rebuildFromInstrument") => {
                self.app.take_requested_edit();
                self.open_vst3_kit_modal(editing, false);
            }
            Some("removeUnusedSounds") if editing => {
                self.app.take_requested_edit();
                self.edit_dialog.unused.start(&self.app);
            }
            _ => {}
        }
    }
}
