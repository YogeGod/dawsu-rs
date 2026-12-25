use crate::Application;
pub use dawsu_hitsounding::{SetMergeGroup, SetMergeInfo, detect_set_merges};

impl Application {
    /// Returns all sample-set merges detected on the currently open difficulty (cached per
    /// `(document_generation, history.version())` so UI queries run in `O(1)` after the first pass).
    pub fn set_merges(&self) -> Vec<SetMergeInfo> {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let key = (self.doc_session.document_generation, doc.composer.history.version());
        if let Ok(guard) = self.doc_session.base_layer.merges_cache.lock()
            && let Some((doc_gen, ver, cached)) = guard.as_ref()
            && (*doc_gen, *ver) == key
        {
            return cached.clone();
        }
        let merges = detect_set_merges(doc.composer.hitsounds());
        if let Ok(mut guard) = self.doc_session.base_layer.merges_cache.lock() {
            *guard = Some((key.0, key.1, merges.clone()));
        }
        merges
    }

    /// Toggles inline sample-set merge visibility (`Preferences::show_set_merges`), saves
    /// preferences, and bumps `view_revision`.
    pub fn set_show_set_merges(&mut self, show: bool) {
        if self.shell.preferences.show_set_merges == show {
            return;
        }
        self.shell.preferences.show_set_merges = show;
        self.save_preferences();
        self.bump_view_revision();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn open_map(app: &mut Application, path: &Path) {
        app.request_open(path.to_path_buf());
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.is_busy() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error().is_none(), "{:?}", app.error());
    }

    #[test]
    fn set_merges_detects_mixed_sets_and_invalidates_cache_on_edit() {
        let scratch = Scratch::new("app-set-merges");
        let map = scratch.path("Test [Hard].osu");
        // Native Normal hitnormal + Soft clap at 1000 ms is NOT a merge.
        fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[Metadata]\nVersion: Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:2:0:0:\n",
        )
        .unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        assert!(app.set_merges().is_empty());
        assert!(!app.preferences().show_set_merges);

        open_map(&mut app, &map);
        assert!(app.set_merges().is_empty(), "Normal hitnormal + Soft clap must not report a merge");

        // Add a Drum whistle at 1000 ms -> Soft clap + Drum whistle is an Additions merge.
        let drum_whistle = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
        let doc = app.doc_session.document.as_mut().unwrap();
        doc.composer.apply("Add Drum Whistle", |hits| {
            hits.add_hit_with_volume(dawsu_hitsounding::MomentId(0), drum_whistle, 80);
        });
        let merges = app.set_merges();
        assert_eq!(merges.len(), 1);
        assert_eq!(merges[0].group, SetMergeGroup::Additions);
        assert_eq!(merges[0].winning_set, SampleSet::Soft);
        assert!((merges[0].time_ms - SongTime::from_ms(1000.0).ms()).abs() < 1e-6);

        // Second call hits the cache cleanly and returns identical output.
        assert_eq!(app.set_merges(), merges);

        // Undo invalidates the cache via history.version().
        app.command("undo");
        assert!(app.set_merges().is_empty());
    }

    #[test]
    fn set_show_set_merges_bumps_view_revision_and_skips_redundant_writes() {
        let mut app = Application::headless();
        assert!(!app.preferences().show_set_merges);
        let t0 = app.view_state_token();
        app.set_show_set_merges(false);
        assert_eq!(app.view_state_token(), t0);

        app.set_show_set_merges(true);
        assert!(app.preferences().show_set_merges);
        let t1 = app.view_state_token();
        assert_ne!(t1, t0);

        app.set_show_set_merges(true);
        assert_eq!(app.view_state_token(), t1);
    }
}
