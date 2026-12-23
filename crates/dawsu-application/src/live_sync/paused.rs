//! Live Sync rests while a project file is open.

use crate::Application;

impl Application {
    /// Switched on, and not paused by an open project.
    pub(crate) fn live_sync_runs(&self) -> bool {
        self.shell.preferences.live_sync_enabled && !self.plugins.live_sync.paused
    }

    /// osu! has the map open, never the project's copy of it, so Live Sync rests while a project
    /// file is open. The mapper's choice stays for the next map.
    pub(crate) fn pause_live_sync(&mut self, paused: bool) {
        if self.plugins.live_sync.paused == paused {
            return;
        }
        let enabled = self.shell.preferences.live_sync_enabled;
        self.plugins.live_sync.paused = false;
        if enabled {
            self.set_live_sync_enabled(!paused);
            // That also wrote the switch down as the mapper's choice.
            self.shell.preferences.live_sync_enabled = true;
            self.save_preferences();
        }
        self.plugins.live_sync.paused = paused;
        self.plugins.live_sync.bump_coarse_revision();
    }
}
