//! The file windows of Open map… and Import .osz….

use crate::Native;

impl Native {
    pub(crate) fn pick_and_open_map(&mut self) {
        #[cfg(test)]
        {
            self.open_map_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(map) = rfd::FileDialog::new().add_filter("osu! difficulty or dawsu! project", &["osu", "dawsuhs"]).pick_file() {
            self.app.request_open(map);
            self.overview.arm_origin();
            self.start.home = false;
        }
    }

    pub(crate) fn pick_and_import_osz(&mut self) {
        #[cfg(test)]
        {
            self.import_osz_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(paths) = rfd::FileDialog::new().set_title("Import .osz archives").add_filter("osu! beatmap archive", &["osz"]).pick_files()
            && !paths.is_empty()
        {
            self.app.request_open_many(paths);
            self.overview.arm_origin();
            self.start.home = false;
        }
    }
}
