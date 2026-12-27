//! A sound the open map plays that its folder does not hold yet, or not in this version: a pending
//! file. Media lists, previews, shows and assigns it like a file of the folder.
//!
//! [`Application::unsaved_sample`] gives it as a path, so it can wait in the same queue as picked
//! files. That path is the kept copy (named after its content) with the sound's own name behind it:
//! nothing is ever at it. `add_lane_from_file` and `replace_lane_sample` look it up again when its
//! turn comes and refuse it when the name stands for another sound by then.

use crate::Application;
use crate::lane_edit::{StagedSample, stage_sample_bytes};
use crate::pending::PendingFile;
use dawsu_audio::AudioClip;
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::LaneSource;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) struct UnsavedSample {
    file: PendingFile,
    pub(crate) lane: SampleIdentity,
    clip: Arc<AudioClip>,
}

impl UnsavedSample {
    /// The bytes the lane plays, checked, with the clip it already has: no decode.
    pub(crate) fn staged(self) -> Result<StagedSample, String> {
        let Self { file, clip, .. } = self;
        let bytes = std::fs::read(&file.path).map_err(|e| format!("The kept copy of {} could not be read: {e}", file.name))?;
        if sha256_hex(&bytes) != file.sha256 {
            return Err(format!("The kept copy of {} changed.", file.name));
        }
        let ext = file.path.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_owned();
        // As for a picked file: no new `.mp3` hitsounds.
        if ext == "mp3" { stage_sample_bytes(&ext, bytes) } else { Ok(StagedSample { ext, bytes, clip }) }
    }
}

impl Application {
    fn find_unsaved(&self, name: &str) -> Option<UnsavedSample> {
        let document = self.document()?;
        let file = document.pending.get(name)?;
        let plays = |source: &LaneSource| matches!(source, LaneSource::File(sample) if sample.eq_ignore_ascii_case(&file.name));
        let lane = document.composer.hitsounds().lanes().iter().find(|lane| plays(&lane.source))?.identity.clone();
        Some(UnsavedSample { file: file.clone(), clip: self.lane_clip(&lane)?, lane })
    }

    /// The path that stands for the unsaved sound `name` of a lane (see the module's text). `None`
    /// when the map folder's own file is what the lane plays.
    pub fn unsaved_sample(&self, name: &str) -> Option<PathBuf> {
        let UnsavedSample { file, .. } = self.find_unsaved(name)?;
        Some(file.path.join(&file.name))
    }

    /// The unsaved sound `source` stands for; `None` for the path of a real file.
    pub(crate) fn unsaved_from(&self, source: &Path) -> Result<Option<UnsavedSample>, String> {
        let kept = source.parent().filter(|kept| kept.parent() == Some(self.data_root().join("pending-samples").as_path()));
        let (Some(kept), Some(name)) = (kept, source.file_name().and_then(|name| name.to_str())) else { return Ok(None) };
        match self.find_unsaved(name).filter(|unsaved| unsaved.file.path == kept) {
            Some(unsaved) => Ok(Some(unsaved)),
            None => Err(format!("{name} changed. Select it again.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{open, sample_osu, wave};
    use dawsu_test_support::Scratch;

    struct Fx {
        scratch: Scratch,
        app: Application,
        map: PathBuf,
        normal: SampleIdentity,
        kick: SampleIdentity,
    }

    fn fixture(name: &str) -> Fx {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("map.osu"), sample_osu("Aleph-1", &["256,192,1000,1,0,0:0:0:70:"])).unwrap();
        std::fs::write(scratch.path("Kick.wav"), wave(5000)).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, folder.join("map.osu"));
        let document = app.document().unwrap();
        let (map, normal) = (document.path.clone(), document.composer.hitsounds().moments()[0].hits().next().unwrap().clone());
        let kick = app.add_lane_from_file(&map, &scratch.path("Kick.wav")).unwrap();
        Fx { scratch, app, map, normal, kick }
    }

    fn activate(app: &mut Application, lane: &SampleIdentity) {
        let row = app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
        app.set_active_lane(row);
    }

    fn active_file(app: &Application) -> PendingFile {
        let document = app.document().unwrap();
        let lane = &document.composer.lanes[app.active_lane()];
        let LaneSource::File(name) = &document.composer.hitsounds().lane(lane).unwrap().source else { panic!("a file") };
        document.pending.get(name).unwrap().clone()
    }

    #[test]
    fn assign_puts_the_bytes_and_the_clip_that_were_heard_on_the_lane() {
        let mut fx = fixture("unsaved-assign");
        let source = fx.app.unsaved_sample("Kick.wav").unwrap();
        let heard = fx.app.lane_clip(&fx.kick).unwrap();
        activate(&mut fx.app, &fx.normal);
        fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap();
        assert_eq!(std::fs::read(active_file(&fx.app).path).unwrap(), wave(5000));
        let lane = fx.app.document().unwrap().composer.lanes[fx.app.active_lane()].clone();
        assert!(Arc::ptr_eq(&fx.app.lane_clip(&lane).unwrap(), &heard), "the same clip, not decoded again");
        assert_eq!(fx.app.status(), "Assigned Kick.wav");
    }

    #[test]
    fn showing_the_old_sample_after_replacement_never_selects_the_new_sound() {
        let mut fx = fixture("superseded-show-lane");
        let original = fx.app.unsaved_sample("Kick.wav").unwrap();
        let next = fx.scratch.path("New.wav");
        std::fs::write(&next, wave(9000)).unwrap();
        activate(&mut fx.app, &fx.kick);
        fx.app.replace_lane_sample(&fx.map, &fx.kick, &next).unwrap();
        let replacement = fx.app.unsaved_sample("New.wav").unwrap();
        activate(&mut fx.app, &fx.normal);
        let before = fx.app.active_lane();
        let version = fx.app.document().unwrap().composer.history.version();
        // A stale Show request can arrive from the pending copy or the equivalent file on disk.
        let disk = fx.map.with_file_name("Kick.wav");
        std::fs::write(&disk, wave(5000)).unwrap();
        for path in [&original, &disk] {
            let error = fx.app.add_lane_from_file(&fx.map, path).expect_err("the original no longer has a row");
            assert!(error.contains("Kick.wav") && error.contains("Assign"), "{error}");
            assert_eq!(fx.app.active_lane(), before);
            assert_eq!(fx.app.document().unwrap().composer.history.version(), version);
        }
        fx.app.add_lane_from_file(&fx.map, &replacement).unwrap();
        assert_eq!(active_file(&fx.app).name, "New.wav");
        fx.app.command("undo");
        fx.app.add_lane_from_file(&fx.map, &original).unwrap();
        assert_eq!(active_file(&fx.app).name, "Kick.wav");
    }

    #[test]
    fn its_own_lane_keeps_it_as_it_is() {
        let mut fx = fixture("unsaved-own-lane");
        let source = fx.app.unsaved_sample("Kick.wav").unwrap();
        activate(&mut fx.app, &fx.kick);
        let before = fx.app.document().unwrap().pending.revision();
        fx.app.replace_lane_sample(&fx.map, &fx.kick, &source).unwrap();
        assert_eq!(fx.app.document().unwrap().pending.revision(), before, "no second copy");
    }

    #[test]
    fn a_name_that_stands_for_another_sound_by_now_is_refused() {
        let mut fx = fixture("unsaved-stale");
        let old = fx.app.unsaved_sample("Kick.wav").unwrap();
        fx.app.doc_session.document.as_mut().unwrap().pending.replace_in_place("Kick.wav", &wave(9000)).unwrap();
        activate(&mut fx.app, &fx.normal);
        let hits = fx.app.document().unwrap().composer.hitsounds().clone();
        assert!(fx.app.replace_lane_sample(&fx.map, &fx.normal, &old).unwrap_err().contains("Kick.wav changed"));
        assert!(fx.app.add_lane_from_file(&fx.map, &old).unwrap_err().contains("Kick.wav changed"));
        assert_eq!(*fx.app.document().unwrap().composer.hitsounds(), hits, "nothing changed");
        assert_ne!(fx.app.unsaved_sample("Kick.wav").unwrap(), old);
        // After the Save the folder's own file counts.
        fx.app.doc_session.document.as_mut().unwrap().pending.release("Kick.wav");
        assert_eq!(fx.app.unsaved_sample("Kick.wav"), None);
    }

    #[test]
    fn a_damaged_kept_copy_is_not_assigned_but_its_lane_still_shows() {
        let mut fx = fixture("unsaved-damaged");
        let source = fx.app.unsaved_sample("Kick.wav").unwrap();
        std::fs::write(source.parent().unwrap(), wave(1)).unwrap();
        activate(&mut fx.app, &fx.normal);
        let hits = fx.app.document().unwrap().composer.hitsounds().clone();
        assert!(fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap_err().contains("kept copy of Kick.wav"));
        assert_eq!(*fx.app.document().unwrap().composer.hitsounds(), hits);
        assert_eq!(fx.app.add_lane_from_file(&fx.map, &source).unwrap(), fx.kick);
        assert_eq!(fx.app.document().unwrap().composer.lanes[fx.app.active_lane()], fx.kick);
    }

    #[test]
    fn a_new_version_counts_before_the_file_that_is_still_in_the_folder() {
        let mut fx = fixture("unsaved-over-saved");
        std::fs::write(fx.map.with_file_name("Kick.wav"), wave(20)).unwrap();
        let source = fx.app.unsaved_sample("Kick.wav").unwrap();
        activate(&mut fx.app, &fx.normal);
        fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap();
        assert_eq!(std::fs::read(active_file(&fx.app).path).unwrap(), wave(5000), "the version the lane plays");
        assert!(fx.scratch.path("Kick.wav").is_file());
    }
}
