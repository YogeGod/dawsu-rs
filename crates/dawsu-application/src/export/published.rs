//! The sample files a reviewed write puts in the mapset: marked as published so the folder
//! watch never takes them in as an edit, and decoded for a listen.

use crate::{Application, output, safe_child};
use dawsu_foundation::SampleIdentity;
use std::collections::BTreeSet;
use std::path::Path;

/// A sample file that a finished write put in the mapset or used again there.
pub(crate) struct Published {
    pub(crate) name: String,
    /// Export made it, by the export record. False for the mapper's own sample, also when a mix
    /// sounds the same and uses it again.
    pub(crate) made: bool,
}

impl Published {
    pub(crate) fn list(names: Vec<String>, made: &BTreeSet<String>) -> Vec<Self> {
        names.into_iter().map(|name| Self { made: made.contains(&name), name }).collect()
    }
}

/// The pending files and mixes a reviewed write puts in the mapset, by file name.
pub(crate) fn names(plan: &output::WritePlan) -> Vec<String> {
    let mut published = plan.pending_names();
    published.extend(plan.mix_paths().filter_map(|path| path.file_name()?.to_str().map(str::to_owned)));
    published
}

impl Application {
    /// A reviewed write did not go through. The Export window tells why, or the error line when it is
    /// closed, and nothing waits for the write any more.
    pub(crate) fn export_not_written(&mut self, error: &str) {
        (self.save_export.export.exported, self.save_export.then) = (None, None);
        self.publish_kept_after_failed_write();
        self.shell.status = "Output did not complete".into();
        if !self.save_export.export.take_write(&Err(error.to_owned())) {
            self.shell.error = Some(error.to_owned());
        }
        self.wrote_after_save(Some(error.to_owned()));
        self.look_after_refusal(error, self.open_folder());
    }

    /// A failed write may keep some of its sample files (a rollback that could not remove them):
    /// those still on disk are marked as published, so the folder watch skips them.
    fn publish_kept_after_failed_write(&mut self) {
        let publishing = std::mem::take(&mut self.save_export.export.publishing);
        let root = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
        let left: Vec<String> =
            publishing.into_iter().filter(|name| root.as_deref().is_some_and(|root| safe_child(root, name).is_ok_and(|path| path.is_file()))).collect();
        // Only the folder listing: a failed write records no sound set as written.
        if let Some(d) = self.doc_session.document.as_mut().filter(|_| !left.is_empty()) {
            d.files.extend(left);
            d.files.sort();
            d.files.dedup();
        }
    }

    /// Loads the clips of a finished write's new files for a listen, with no lane and no edit.
    /// A file that cannot be read is named in a warning, so the listen never skips it silently.
    pub(crate) fn load_published_clips(&mut self, published: &[String]) {
        self.save_export.export.publishing.clear();
        let root = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
        let fresh: Vec<&String> = published.iter().filter(|name| !self.playback.samples.contains_key(&SampleIdentity::File(name.to_string()))).collect();
        let mut unread = Vec::new();
        for name in fresh {
            let clip = root
                .as_deref()
                .ok_or_else(|| "no mapset folder".to_string())
                .and_then(|root| safe_child(root, name))
                .and_then(|path| dawsu_export::rc_master::decode_or_blank(&path, &|| false));
            match clip {
                Ok(clip) => {
                    self.playback.samples.insert(SampleIdentity::File(name.clone()), clip);
                }
                Err(_) => unread.push(name.clone()),
            }
        }
        if !unread.is_empty() {
            self.shell.warnings.push(format!("Listen skips these new sample files because they could not be read: {}", unread.join(", ")));
        }
    }
}
