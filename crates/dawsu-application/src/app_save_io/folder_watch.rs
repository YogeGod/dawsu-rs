use crate::{Application, safe_child};
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use std::path::Path;
use std::sync::Arc;

impl Application {
    pub(crate) fn poll_sample_folder(&mut self) {
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        let Some(document) = &self.doc_session.document else {
            return;
        };
        let mut additions = self.doc_session.sample_watch.poll(document);
        additions.retain(|(name, _)| document.files.binary_search(name).is_err());
        // A file another program wrote under a pending name leaves the lane on its kept copy.
        // Save uses the file when it holds the same bytes and otherwise refuses and names it.
        let (clashes, additions): (Vec<_>, Vec<_>) = additions.into_iter().partition(|(name, _)| document.pending.get(name).is_some());
        let root = document.path.parent().map(Path::to_path_buf);
        let clashes: Vec<String> = clashes.into_iter().map(|(name, _)| name).collect();
        self.doc_session.sample_watch.remember_reported(clashes.iter().cloned());
        let document = self.doc_session.document.as_ref().expect("open document");
        let differing: Vec<String> = clashes
            .into_iter()
            .filter(|name| {
                let kept = document.pending.get(name).and_then(|file| std::fs::read(&file.path).ok());
                let on_disk = root.as_ref().and_then(|root| safe_child(root, name).ok()).and_then(|path| std::fs::read(path).ok());
                kept != on_disk
            })
            .collect();
        if !differing.is_empty() {
            self.shell.status = format!(
                "Another program wrote {} in the mapset. dawsu!'s new sample of that name keeps playing; rename or remove the other file before saving.",
                differing.join(", ")
            );
            self.bump_view_revision();
        }
        if !additions.is_empty() {
            self.mapset_overview_files_added();
        }
        self.register_added_samples(additions);
    }

    pub(crate) fn poll_osu_watch(&mut self) {
        // The watch tells about a change once, and a busy map cannot load it.
        if self.is_mapset_busy() || self.is_stroke_open() || self.doc_session.moved_question.is_some() {
            return;
        }
        let Some(document) = &self.doc_session.document else {
            return;
        };
        let live_sync = self.live_sync_runs();
        if !cfg!(test) {
            self.doc_session.osu_watch.set_live_sync_fast(live_sync);
        }
        if !self.doc_session.osu_watch.poll(&document.path, document.file.original_bytes()) {
            if self.doc_session.osu_watch.take_missing() {
                let map = document.path.clone();
                self.open_file_is_gone(map);
            }
            return;
        }
        if live_sync {
            self.spawn_live_sync_disk_parse();
            return;
        }
        if !self.has_unsaved_edits() {
            self.start_reload_from_disk("Reloaded changes from disk", false);
        } else {
            self.doc_session.external_osu_changed = true;
            self.shell.status = "Map changed on disk. Reload or keep your edits.".into();
            self.bump_view_revision();
        }
    }

    /// After a write kept its files: the pending files it wrote are mapset files now, and the
    /// snapshot record lists the sound set files among them and among those the project keeps.
    pub(crate) fn pending_published(&mut self, names: &[String], kept: &[String]) {
        let Some(d) = self.doc_session.document.as_mut() else { return };
        for name in names {
            d.pending.release(name);
        }
        d.files.extend(names.iter().cloned());
        d.files.sort();
        d.files.dedup();
        if let Err(error) = self.record_written_sets(&[names, kept].concat()) {
            self.shell.error = Some(format!("The files were written. The saved hit record could not be updated: {error}"));
            self.bump_view_revision();
        }
    }

    pub(crate) fn register_added_samples(&mut self, additions: Vec<(String, Arc<AudioClip>)>) {
        self.register_samples(additions, true);
    }

    /// Registers decoded samples as lanes. Files on disk join `Document.files`; pending files
    /// only join the hits' folder listing.
    pub(crate) fn register_samples(&mut self, additions: Vec<(String, Arc<AudioClip>)>, on_disk: bool) {
        if additions.is_empty() {
            return;
        }
        let Some(document) = &mut self.doc_session.document else {
            return;
        };
        let mut names = Vec::with_capacity(additions.len());
        for (name, clip) in additions {
            self.playback.samples.insert(SampleIdentity::File(name.clone()), clip);
            names.push(name);
        }
        if on_disk {
            document.files.extend_from_slice(&names);
            document.files.sort();
            document.files.dedup();
        }
        let composer = &mut document.composer;
        composer.history.update_external(|hits| hits.add_folder_samples(&names));
        for lane in composer.history.document().lanes() {
            if !composer.lanes.contains(&lane.identity) {
                composer.lanes.push(lane.identity.clone());
            }
        }
        self.bump_view_revision();
    }
}

#[cfg(test)]
mod export_watch_tests {
    use crate::Application;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_hitsounding::copy::CopyOptions;
    use std::path::Path;
    use std::time::{Duration, Instant};

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

    fn wait_main(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "main job did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn preview(app: &mut Application, target: &Path) -> u64 {
        let options = crate::ExportOptions {
            targets: vec![target.to_path_buf()],
            copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() },
            ..crate::ExportOptions::default()
        };
        let id = app.request_export_preview(options).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.poll();
            let status = app.export_status();
            if !status.running && !status.waiting {
                assert!(status.error.is_none(), "{:?}", status.error);
                return id;
            }
            assert!(Instant::now() < deadline, "preview did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Export's own new mixes are mapset files once written: the 1 s folder watch does not take
    /// them in as lanes, so the edit stays the same and a preview made after the write stays
    /// current however late the watch runs.
    #[test]
    fn the_folder_watch_after_an_export_leaves_the_next_preview_current() {
        let scratch = dawsu_test_support::Scratch::new("export-watch-own-mixes");
        std::fs::write(scratch.path("source.osu"), format!("{}256,192,1000,1,0,1:0:3:100:\n", MAP.replace("DIFF", "Source"))).unwrap();
        std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend([0x00, 0x20, 0x00, 0x20]);
        std::fs::write(scratch.path("normal-hitnormal3.wav"), &wav).unwrap();
        let source = scratch.path("source.osu").canonicalize().unwrap();
        let target = scratch.path("target.osu").canonicalize().unwrap();
        let mut app = Application::headless();
        let data = source.parent().unwrap().join("data");
        app.shell.data_root = data.clone();
        app.doc_session.project_root = Some(data.join("projects"));
        app.request_open(source);
        wait_main(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap, 100, 1.0);

        let id = preview(&mut app, &target);
        let mixes: Vec<String> =
            app.export_status().preview.unwrap().plan.mix_paths().filter_map(|path| path.file_name()?.to_str().map(str::to_owned)).collect();
        assert!(!mixes.is_empty(), "the export writes a new mix");
        app.run_export_in(id, scratch.path("backups")).unwrap();
        wait_main(&mut app);
        assert!(app.export_status().write_error.is_none(), "{:?}", app.export_status().write_error);
        // Listening to the target right after the write, before any watch scan, plays the new mixes.
        let is_mix = |id: &SampleIdentity| matches!(id, SampleIdentity::File(name) if mixes.iter().any(|mix| mix.eq_ignore_ascii_case(name)));
        let written = dawsu_osu_format::OsuFile::read(std::fs::read(&target).unwrap()).file;
        let dawsu_hitsounding::Decompiled::Done(hits) =
            dawsu_hitsounding::decompile(&written, &app.doc_session.document.as_ref().unwrap().files, &|| false, &mut |_, _| {})
        else {
            panic!("the written target decompiles");
        };
        let silent = std::sync::Arc::new(dawsu_audio::AudioClip { samples: vec![0.0], channels: 1, sample_rate: 48_000 });
        let (expected, _) = crate::app_playback::cue_schedule::build_export_preview_cues(&app, &hits, |id| is_mix(id).then(|| silent.clone()));
        let (played, _) =
            crate::app_playback::cue_schedule::build_export_preview_cues(&app, &hits, |id| app.playback.samples.get(id).filter(|_| is_mix(id)).cloned());
        assert!(!expected.is_empty(), "the written target plays a new mix");
        assert_eq!(played.len(), expected.len(), "every new mix cue has its clip right after the write");
        let id = preview(&mut app, &target);
        let version = app.doc_session.document.as_ref().unwrap().composer.history.version();
        let lanes = app.doc_session.document.as_ref().unwrap().composer.lanes.len();
        // Over two scan intervals of the folder watch.
        let until = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < until {
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        let document = app.doc_session.document.as_ref().unwrap();
        assert_eq!(document.composer.history.version(), version, "the watch took in Export's own mixes as an edit");
        assert_eq!(document.composer.lanes.len(), lanes, "the watch took in Export's own mixes as lanes");
        for mix in &mixes {
            assert!(document.files.binary_search(mix).is_ok(), "{mix} is a mapset file: {:?}", document.files);
            assert!(app.playback.samples.contains_key(&SampleIdentity::File(mix.clone())), "{mix} has its clip");
        }
        app.run_export_in(id, scratch.path("backups")).unwrap();
        wait_main(&mut app);
        assert!(app.export_status().write_error.is_none(), "{:?}", app.export_status().write_error);
    }
}
