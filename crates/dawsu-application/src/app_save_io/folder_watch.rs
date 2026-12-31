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
        if self.is_mapset_busy() || self.is_stroke_open() || self.doc_session.moved_question.is_some() || self.doc_session.project_question.is_some() {
            return;
        }
        let Some(document) = &self.doc_session.document else {
            return;
        };
        if self.editor_view.drum_row_groups.is_some() {
            document.pending.others().follow(self.doc_session.osu_watch.siblings_revision());
        }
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
#[path = "../../../../tests/crates/dawsu-application/unit/app_save_io/folder_watch_export_watch_tests.rs"]
mod export_watch_tests;
