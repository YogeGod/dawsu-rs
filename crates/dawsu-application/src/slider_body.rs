use super::{Application, Document, SampleSet, lane_name, sample_path};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Lane, LaneSource, Place};

/// Read-only snapshot of a single slider's body, whistle, and tick sound settings.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderBodyInfo {
    pub index: usize,
    pub object: usize,
    pub start_ms: f64,
    pub end_ms: f64,
    pub set: Option<SampleSet>,
    pub whistle: bool,
    pub whistle_set: Option<SampleSet>,
    pub volume: i32,
    pub slide_label: String,
    pub whistle_label: String,
    pub tick_label: String,
    pub tick_times_ms: Vec<f64>,
}

/// Which slider-body component to audition from the Song-bar popover or Inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderBodyPreview {
    Slide,
    Tick,
    Whistle,
}

impl Document {
    /// A single slider selected by any of its hit points.
    pub fn selected_slider_body_index(&self) -> Option<usize> {
        let hits = self.composer.hitsounds();
        let mut selected = self.composer.selected.items().iter();
        let object_of = |moment: usize| match hits.moments().get(moment)?.place() {
            Place::SliderNode { object, .. } => Some(object),
            _ => None,
        };
        let slider = object_of(selected.next()?.moment)?;
        if selected.any(|hit| object_of(hit.moment) != Some(slider)) {
            return None;
        }
        hits.bodies().iter().position(|body| body.object() == slider)
    }
}

impl Application {
    /// Looks up the slider body index matching beatmap `object_index`, if that object is a slider.
    pub fn slider_body_for_object(&self, object_index: usize) -> Option<usize> {
        let doc = self.document()?;
        let line = doc.file.hit_objects().get(object_index)?.line();
        doc.composer.hitsounds().bodies().iter().position(|body| body.object().line() == line)
    }

    /// Returns a read-only summary of slider body `index` (set, whistle, volume, tick timestamps,
    /// and resolved sample labels) for the Song-bar right-click popover and Inspector.
    pub fn slider_body_info(&self, index: usize) -> Option<SliderBodyInfo> {
        let doc = self.document()?;
        let hits = doc.composer.hitsounds();
        let body = hits.bodies().get(index)?;
        let slide = body.slide();
        let whistle_lane = body.whistle_lane();
        let tick = body.tick();
        let object = doc.file.hit_objects().iter().position(|o| o.line() == body.object().line()).unwrap_or(0);
        Some(SliderBodyInfo {
            index,
            object,
            start_ms: body.start().ms(),
            end_ms: body.end().ms(),
            set: body.set(),
            whistle: body.whistle(),
            whistle_set: body.whistle_set(),
            volume: body.volume(),
            slide_label: lane_name(slide),
            whistle_label: lane_name(&whistle_lane),
            tick_label: lane_name(tick),
            tick_times_ms: body.ticks().iter().map(|t| t.ms()).collect(),
        })
    }

    /// Edits the currently selected slider's body sounds (selection-guarded wrapper around
    /// [`Self::edit_slider_body_at`]).
    pub fn edit_slider_body(
        &mut self,
        index: usize,
        set: Option<SampleSet>,
        whistle_set: Option<Option<SampleSet>>,
        whistle: bool,
        volume: i32,
    ) -> Result<(), String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.document.as_ref().ok_or("Open a difficulty first")?;
        if doc.selected_slider_body_index() != Some(index) {
            return Err("Select a hit point on the slider to change its body sounds".into());
        }
        self.edit_slider_body_at(index, set, whistle_set, whistle, volume)
    }

    /// Edits slider body `index` directly (without requiring selection first), e.g. from a
    /// right-click on the Song objects bar or instant controls in the Inspector.
    pub fn edit_slider_body_at(
        &mut self,
        index: usize,
        set: Option<SampleSet>,
        whistle_set: Option<Option<SampleSet>>,
        whistle: bool,
        volume: i32,
    ) -> Result<(), String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.document.as_mut().ok_or("Open a difficulty first")?;
        let body = doc.composer.hitsounds().bodies().get(index).ok_or("Slider body not found")?;
        // A changed volume is never under 5% (R15); a quieter one the map already has may stay.
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let volume = if volume == body.volume() { volume } else { volume.clamp(floor, 100) };
        let changed_set = set.filter(|&set| body.set().is_some_and(|before| before != set));
        let changed_volume = body.volume() != volume;
        let changed_whistle = body.whistle() != whistle;
        let changed_whistle_set = whistle_set.filter(|requested| *requested != body.whistle_set() || requested.is_none() && changed_set.is_some());
        if changed_set.is_none() && changed_whistle_set.is_none() && !changed_volume && !changed_whistle {
            return Ok(());
        }
        let default_mode = doc.composer.default_hitsound_mode;
        doc.composer.apply("Slider body sounds", |hits| {
            if let Some(set) = changed_set {
                hits.set_body_set(index, set);
            }
            if let Some(set) = changed_whistle_set {
                hits.set_body_whistle_set(index, set);
            }
            if changed_whistle {
                hits.set_body_whistle(index, whistle);
            }
            if changed_volume {
                hits.set_body_volume(index, volume);
                // The head's hits move with the body and stop at 5% too.
                let object = hits.bodies()[index].object();
                let head = hits.moments().iter().position(|m| m.place() == Place::SliderNode { object, node: 0 });
                if let Some(head) = head {
                    let id = dawsu_hitsounding::MomentId(head);
                    if default_mode {
                        hits.set_volume(id, volume);
                    } else {
                        let quiet: Vec<_> = hits.moment(id).hits().filter(|lane| hits.moment(id).hit_volume(lane) < floor).cloned().collect();
                        for lane in quiet {
                            hits.set_hit_volume(id, &lane, floor);
                        }
                    }
                }
            }
        });

        let playable_lanes = {
            let hits = self.document.as_ref().ok_or("Open a difficulty first")?.composer.history.document();
            let body = &hits.bodies()[index];
            [Some(body.slide().clone()), body.whistle().then(|| body.whistle_lane()), (!body.ticks().is_empty()).then(|| body.tick().clone())]
        };
        for id in playable_lanes.into_iter().flatten() {
            let _ = self.ensure_slider_lane_clip(&id, true);
        }
        self.sync_audio();
        self.bump_view_revision();
        Ok(())
    }

    /// Auditions slider body `index`'s slide, tick, or whistle sample on demand, decoding and
    /// caching the sample clip if it has not been loaded yet.
    pub fn audition_slider_body(&mut self, index: usize, which: SliderBodyPreview) -> Result<(), String> {
        let (target, volume) = {
            let doc = self.document.as_ref().ok_or("Open a difficulty first")?;
            let body = doc.composer.hitsounds().bodies().get(index).ok_or("Slider body not found")?;
            let id = match which {
                SliderBodyPreview::Slide => body.slide().clone(),
                SliderBodyPreview::Tick => body.tick().clone(),
                SliderBodyPreview::Whistle => body.whistle_lane(),
            };
            (id, body.volume())
        };
        let source = self.ensure_slider_lane_clip(&target, false)?;
        let gain = (volume as f32 / 100.0).clamp(0.05, 1.0);
        if let (Some(audio), Some(doc)) = (&self.audio, &self.document)
            && let Some(clip) = self.listen_clip(doc.composer.hitsounds(), &self.samples, &source)
        {
            audio.audition(clip.clone(), gain);
        }
        Ok(())
    }

    fn ensure_slider_lane_clip(&mut self, id: &SampleIdentity, register_composer_lane: bool) -> Result<SampleIdentity, String> {
        let (folder, lane, pending_snapshot) = {
            let doc = self.document.as_mut().ok_or("Open a difficulty first")?;
            let hits = doc.composer.history.document();
            let lane = hits.lane(id).cloned().unwrap_or_else(|| Lane { identity: id.clone(), source: LaneSource::Skin });
            if register_composer_lane && hits.lane(id).is_some() && !doc.composer.lanes.contains(&lane.identity) {
                doc.composer.lanes.push(lane.identity.clone());
            }
            let folder = doc.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
            (folder, lane, doc.pending.clone())
        };
        let source = lane.plays_as();
        if self.samples.contains_key(&source) {
            return Ok(source);
        }
        let defaults = &self.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        match sample_path(&lane, &folder, &pending_snapshot, defaults, &defaults_list)
            .and_then(|path| dawsu_audio::decode(&path).map_err(|err| err.to_string()))
        {
            Ok(clip) => {
                self.samples.insert(source.clone(), clip);
            }
            Err(error) if !self.warnings.contains(&error) => {
                self.warnings.push(error);
                self.view_revision = self.view_revision.wrapping_add(1);
            }
            Err(_) => {}
        }
        Ok(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    #[test]
    fn a_slider_body_volume_under_5_percent_becomes_5() {
        let fixture = Scratch::new("slider-body-volume-floor");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "slider fixture did not open");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        app.command("selectAll");
        let whistle = app.document().unwrap().composer.hitsounds().bodies()[0].whistle();
        app.edit_slider_body(0, None, None, whistle, 2).unwrap();

        let hits = app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.bodies()[0].volume(), 5, "typing 2 gives 5");
        let object = hits.bodies()[0].object();
        let head = hits.moments().iter().find(|m| m.place() == Place::SliderNode { object, node: 0 }).expect("the slider has a head");
        assert_eq!(head.volume(), 5, "the head moves with the body and stops at 5");
        assert!(head.hits().all(|lane| head.hit_volume(lane) >= 5));
    }

    #[test]
    fn edited_slider_cues_load_and_play_new_slide_whistle_and_tick_samples() {
        let fixture = Scratch::new("slider-preview-cues");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
        for (name, amplitude) in [
            ("soft-sliderslide.wav", 4096i16),
            ("soft-slidertick.wav", 4096),
            ("drum-sliderslide.wav", 8192),
            ("soft-sliderwhistle.wav", 16384),
            ("normal-sliderwhistle.wav", 4096),
            ("drum-sliderwhistle.wav", 20480),
            ("drum-slidertick.wav", 24576),
        ] {
            let mut wave = header.to_vec();
            wave.extend(amplitude.to_le_bytes());
            fs::write(fixture.path(name), wave).unwrap();
        }
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "slider fixture did not open");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        app.command("selectAll");
        app.edit_slider_body(0, Some(SampleSet::Drum), None, true, 80).unwrap();

        let doc = app.document().unwrap();
        let end = doc.composer.hitsounds().bodies()[0].end().ms();
        let cues = app.scheduled_sounds(doc);
        for amplitude in [0.25, 0.5] {
            assert!(
                cues.iter().any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude]),
                "missing {amplitude} loop"
            );
        }
        assert!(cues.iter().any(|cue| cue.at_ms > 1000.0 && cue.end_ms.is_none() && cue.clip.samples == [0.75]), "missing changed tick");

        for (choice, amplitude) in [(Some(SampleSet::Normal), 0.125), (None, 0.625)] {
            app.edit_slider_body(0, None, Some(choice), true, 80).unwrap();
            let doc = app.document().unwrap();
            assert_eq!(doc.composer.hitsounds().bodies()[0].whistle_set(), choice);
            assert!(
                app.scheduled_sounds(doc)
                    .iter()
                    .any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude])
            );
        }
        app.command("undo");
        let choice = app.document().unwrap().composer.hitsounds().bodies()[0].whistle_set();
        assert_eq!(choice, Some(SampleSet::Normal));
    }

    #[test]
    fn slider_body_info_direct_edit_bounds_check_and_uncached_audition() {
        let fixture = Scratch::new("slider-body-direct-edit");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
        let mut wave = header.to_vec();
        wave.extend(8192i16.to_le_bytes());
        fs::write(fixture.path("soft-sliderwhistle.wav"), &wave).unwrap();

        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);

        assert_eq!(app.slider_body_for_object(0), Some(0));
        assert_eq!(app.slider_body_for_object(99), None);
        let info = app.slider_body_info(0).expect("slider body 0");
        assert_eq!(info.object, 0);
        assert_eq!(info.volume, 60);
        assert!(!info.whistle);
        assert!(!info.tick_times_ms.is_empty());

        // Bounds check returns Err instead of panicking.
        assert!(app.edit_slider_body_at(99, None, None, false, 60).is_err());

        // Direct edit without selection succeeds.
        app.edit_slider_body_at(0, Some(SampleSet::Drum), Some(Some(SampleSet::Soft)), true, 75).unwrap();
        let after = app.slider_body_info(0).unwrap();
        assert_eq!(after.set, Some(SampleSet::Drum));
        assert!(after.whistle);
        assert_eq!(after.whistle_set, Some(SampleSet::Soft));
        assert_eq!(after.volume, 75);

        // Audition decodes an uncached whistle clip cleanly without error.
        app.audition_slider_body(0, SliderBodyPreview::Whistle).unwrap();
        assert!(app.audition_slider_body(99, SliderBodyPreview::Slide).is_err());
    }
}
