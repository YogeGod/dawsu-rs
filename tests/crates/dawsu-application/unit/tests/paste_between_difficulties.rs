//! Hits copied in one difficulty and pasted in another one of the same song.

use super::{open, sample_osu, skin, standard, until, wait, wave};
use crate::*;
use dawsu_editor_composer::HitKey;
use dawsu_hitsounding::{MomentId, Place, model::DrumStrike};
use dawsu_test_support::{Scratch, wav16};

struct Set {
    scratch: Scratch,
    app: Application,
}

/// [Hitsounds] is open. [Hard] and [Insane] have its song, [Other] another one. Each has circles at
/// 1000 and 2000 ms, and rim.wav is in the folder.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    std::fs::create_dir(scratch.path("mapset")).unwrap();
    for song in ["song.wav", "other.wav"] {
        std::fs::write(scratch.path(&format!("mapset/{song}")), wav16(8_000, 1, &vec![900; 80_000])).unwrap();
    }
    std::fs::write(scratch.path("mapset/rim.wav"), wave(3000)).unwrap();
    for (version, audio) in [("Hitsounds", "song.wav"), ("Hard", "song.wav"), ("Insane", "song.wav"), ("Other", "other.wav")] {
        let text = sample_osu(version, &["256,192,1000,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:"]).replace("audio.mp3", audio);
        std::fs::write(scratch.path(&format!("mapset/Song [{version}].osu")), text).unwrap();
    }
    let app = Application::headless_with_projects(scratch.path("data"));
    let mut set = Set { scratch, app };
    set.switch("Hitsounds");
    set
}

fn rim() -> SampleIdentity {
    SampleIdentity::File("rim.wav".into())
}

fn clap() -> SampleIdentity {
    skin(SampleSet::Soft, Hitsound::Clap)
}

type Hits = Vec<(f64, SampleIdentity, i32)>;

fn hits_of(app: &Application) -> Hits {
    let mut hits: Vec<_> = app
        .document()
        .unwrap()
        .composer
        .hitsounds()
        .moments()
        .iter()
        .flat_map(|m| m.hits().map(move |lane| (m.time().ms(), lane.clone(), m.hit_volume(lane))))
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    hits
}

impl Set {
    fn path(&self, version: &str) -> PathBuf {
        self.scratch.path(&format!("mapset/Song [{version}].osu"))
    }

    #[track_caller]
    fn switch(&mut self, version: &str) {
        let path = self.path(version);
        self.app.switch_difficulty(path, 0.0, 1.0);
        self.opened(version);
    }

    #[track_caller]
    fn opened(&mut self, version: &str) {
        wait(&mut self.app);
        until(&mut self.app, "the song", |app| !app.is_song_loading());
        assert_eq!(self.app.error(), None);
        assert!(self.app.document().unwrap().path.ends_with(format!("Song [{version}].osu")));
    }

    #[track_caller]
    fn discard_and_switch(&mut self, version: &str) {
        let path = self.path(version);
        self.app.switch_difficulty(path, 0.0, 1.0);
        assert!(self.app.has_pending_open());
        self.app.discard_and_open();
        self.opened(version);
    }

    #[track_caller]
    fn save(&mut self) {
        self.app.save();
        wait(&mut self.app);
        assert_eq!(self.app.error(), None);
        assert!(!self.app.is_dirty());
    }

    fn composer(&mut self) -> &mut dawsu_editor_composer::Composer {
        &mut self.app.doc_session.document.as_mut().unwrap().composer
    }

    /// Adds these hits, selects them alone and copies them.
    fn draw_and_copy(&mut self, hits: &[(f64, SampleIdentity, i32)]) {
        let composer = self.composer();
        let mut keys = Vec::new();
        composer.apply("Draw", |h| {
            for (time, lane, volume) in hits {
                let found = h.moments().iter().position(|m| m.time().ms() == *time).map(MomentId);
                let moment = found.unwrap_or_else(|| h.add_moment(dawsu_foundation::SongTime::from_ms(*time), *volume));
                h.add_hit_with_volume(moment, lane.clone(), *volume);
                keys.push(HitKey { moment: moment.0, lane: lane.clone() });
            }
        });
        composer.selected.replace(keys);
        self.app.command("copy");
    }

    fn hits(&self) -> Hits {
        hits_of(&self.app)
    }

    /// The hits that are not in `before`.
    fn new_hits(&self, before: &Hits) -> Hits {
        self.hits().into_iter().filter(|hit| !before.contains(hit)).collect()
    }
}

#[test]
fn hits_keep_time_sound_level_colour_and_strength_over_two_switches_wherever_the_playhead_is() {
    let mut set = set("paste-two-switches");
    let copied = [(1000.0, clap(), 35), (1500.25, rim(), 45), (1500.5, rim(), 80), (2000.0, rim(), 55)];
    let strike = DrumStrike { velocity: 47, row_id: Some("snare".into()) };
    set.draw_and_copy(&copied);
    let clip = set.app.lane_clip(&rim()).unwrap();
    set.composer().apply("Record", |h| {
        let at = h.moments().iter().position(|m| m.time().ms() == 1500.25).unwrap();
        h.set_strike(MomentId(at), &rim(), strike.clone());
        h.set_hit_color(MomentId(at), &rim(), Some("#112233"));
    });
    set.app.command("copy");
    set.discard_and_switch("Hard");
    let hard = set.hits();
    set.switch("Insane");
    let before = set.hits();
    set.app.seek(7_000.0);
    assert!(!set.app.is_dirty());

    set.app.command("paste");

    assert_eq!(set.app.status(), "Pasted 4 hits");
    assert_eq!(set.new_hits(&before), copied);
    let hits = set.composer().hitsounds();
    let pasted = hits.moments().iter().find(|m| m.time().ms() == 1500.25).unwrap();
    assert_eq!((pasted.hit_color(&rim()), pasted.strike(&rim())), (Some("#112233"), Some(&DrumStrike { velocity: 47, row_id: None })));
    assert_eq!(hits.moments().iter().filter(|m| m.place() != Place::NoObject).count(), 2, "no gameplay object is made");
    assert_eq!(set.app.lane_clip(&rim()).unwrap().samples, clip.samples);
    assert!(set.app.lane_clip(&clap()).is_some(), "a default sound that is new here plays at once");
    set.app.command("undo");
    assert_eq!(set.hits(), before);
    assert!(!set.app.is_dirty(), "one Undo takes back only the paste");
    set.app.command("redo");
    assert_eq!(set.new_hits(&before), copied);

    set.discard_and_switch("Hard");
    assert_eq!(set.hits(), hard, "the difficulty on the way has no part in it");
    assert!(!set.app.document().unwrap().composer.history.can_undo());
}

#[test]
fn copied_hits_survive_save_and_a_new_start_and_cut_hits_paste_after_an_ordinary_open() {
    let mut copied = set("paste-save-reopen");
    let source_bytes = std::fs::read(copied.path("Hitsounds")).unwrap();
    copied.draw_and_copy(&[(1000.0, rim(), 45), (1500.25, clap(), 80), (1500.5, clap(), 40), (2000.0, clap(), 35)]);
    copied.discard_and_switch("Hard");
    copied.app.command("paste");
    let want = copied.hits();
    copied.save();
    let Set { scratch, app } = copied;
    drop(app);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, scratch.path("mapset/Song [Hard].osu"));
    assert_eq!(hits_of(&app), want);
    assert_eq!(std::fs::read(scratch.path("mapset/Song [Hitsounds].osu")).unwrap(), source_bytes);

    let mut cut = set("paste-cut");
    cut.draw_and_copy(&[(1000.0, clap(), 35)]);
    cut.app.command("cut");
    assert!(!cut.hits().contains(&(1000.0, clap(), 35)));
    cut.save();
    let hard = cut.path("Hard");
    open(&mut cut.app, hard);
    let before = cut.hits();
    cut.app.command("paste");
    assert_eq!(cut.new_hits(&before), [(1000.0, clap(), 35)]);
}

#[test]
fn back_in_their_own_difficulty_and_after_a_new_copy_hits_paste_at_the_playhead() {
    let mut set = set("paste-home");
    set.draw_and_copy(&[(1000.0, clap(), 35), (1250.0, clap(), 45)]);
    set.save();
    set.switch("Hard");
    set.switch("Hitsounds");
    let before = set.hits();
    set.app.seek(4_000.0);
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [(4000.0, clap(), 35), (4250.0, clap(), 45)]);

    set.discard_and_switch("Hard");
    let before = set.hits();
    // Nothing selected: Copy keeps the hits of the other difficulty.
    set.app.command("copy");
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [(1000.0, clap(), 35), (1250.0, clap(), 45)]);
    // Copied here, they are hits of this difficulty.
    set.app.command("copy");
    set.app.seek(6_000.0);
    set.app.command("paste");
    assert_eq!(set.new_hits(&before)[2..], [(6000.0, clap(), 35), (6250.0, clap(), 45)]);
}

#[test]
fn hits_that_are_there_already_stay_and_redo_stays() {
    let mut set = set("paste-occupied");
    set.draw_and_copy(&[(1000.0, clap(), 35)]);
    set.discard_and_switch("Hard");
    set.composer().add(1000.0, clap(), 90, 0.0);
    set.composer().add(2000.0, clap(), 20, 0.0);
    set.app.command("undo");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.app.status(), "Pasted 0 hits · 1 already there (kept)");
    assert_eq!(set.hits(), before);
    set.app.command("redo");
    assert!(set.hits().iter().any(|(time, lane, _)| (*time, lane) == (2000.0, &clap())));
}

#[test]
fn a_cancelled_or_failed_switch_leaves_the_clipboard_and_the_hits_alone() {
    let mut set = set("paste-stays");
    set.draw_and_copy(&[(1000.0, clap(), 35)]);
    let hits = set.hits();
    let hard = set.path("Hard");
    set.app.switch_difficulty(hard, 0.0, 1.0);
    assert!(set.app.has_pending_open());
    set.app.clear_pending_open();
    std::fs::remove_file(set.path("Insane")).unwrap();
    let gone = set.path("Insane");
    set.app.switch_difficulty(gone, 0.0, 1.0);
    if set.app.has_pending_open() {
        set.app.discard_and_open();
    }
    wait(&mut set.app);
    assert!(set.app.take_error().is_some());
    assert_eq!(set.hits(), hits);
    set.app.seek(5_000.0);
    set.app.command("paste");
    assert_eq!(set.new_hits(&hits), [(5000.0, clap(), 35)], "still at the playhead of its own difficulty");
}

#[test]
fn another_song_and_another_mapset_clear_the_clipboard() {
    let mut set = set("paste-other-song");
    set.draw_and_copy(&[(1000.0, clap(), 35)]);
    set.discard_and_switch("Other");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.hits(), before);
    set.switch("Hard");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.hits(), before, "nor does it come back later");

    std::fs::create_dir(set.scratch.path("copy")).unwrap();
    for file in ["song.wav", "Song [Hard].osu"] {
        std::fs::copy(set.scratch.path("mapset").join(file), set.scratch.path("copy").join(file)).unwrap();
    }
    set.draw_and_copy(&[(1000.0, clap(), 35)]);
    set.app.command("undo");
    let copy = set.scratch.path("copy/Song [Hard].osu");
    open(&mut set.app, copy);
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.hits(), before);
}

#[test]
fn a_sound_that_was_never_saved_is_named_and_the_others_land() {
    let mut set = set("paste-unsaved-sound");
    std::fs::write(set.scratch.path("new-snare.wav"), wave(9000)).unwrap();
    let (map, file) = (set.app.document().unwrap().path.clone(), set.scratch.path("new-snare.wav"));
    let snare = set.app.add_lane_from_file(&map, &file).unwrap();
    set.draw_and_copy(&[(1000.0, clap(), 35), (1000.0, snare.clone(), 45), (2000.0, snare.clone(), 45)]);
    set.discard_and_switch("Hard");
    let (before, files) = (set.hits(), std::fs::read_dir(set.scratch.path("mapset")).unwrap().count());
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [(1000.0, clap(), 35)]);
    assert_eq!(set.app.status(), format!("Pasted 1 hit · 2 left out: no saved file here for {}", lane_name(&snare)));
    assert_eq!(std::fs::read_dir(set.scratch.path("mapset")).unwrap().count(), files, "a paste writes no file");

    // Save writes the file for the hit that plays it alone. The others can have it from then on.
    set.discard_and_switch("Hitsounds");
    let (map, file) = (set.app.document().unwrap().path.clone(), set.scratch.path("new-snare.wav"));
    let snare = set.app.add_lane_from_file(&map, &file).unwrap();
    set.draw_and_copy(&[(1500.0, snare.clone(), 45)]);
    set.save();
    set.switch("Hard");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [(1500.0, snare, 45)], "{}", set.app.status());
}

/// Save turns a new sound on top of a hitnormal into one mix, so its own file stays with the project
/// of that difficulty.
#[test]
fn a_new_sound_that_is_saved_only_as_part_of_a_mix_is_named_too() {
    let mut set = set("paste-only-in-a-mix");
    std::fs::write(set.scratch.path("new-snare.wav"), wave(9000)).unwrap();
    let (map, file) = (set.app.document().unwrap().path.clone(), set.scratch.path("new-snare.wav"));
    let snare = set.app.add_lane_from_file(&map, &file).unwrap();
    set.draw_and_copy(&[(1000.0, snare.clone(), 45)]);
    set.save();
    assert!(!set.scratch.path("mapset/new-snare.wav").exists());
    set.switch("Hard");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.hits(), before);
    assert_eq!(set.app.status(), format!("Pasted 0 hits · 1 left out: no saved file here for {}", lane_name(&snare)));
    // Its own difficulty has the sound still.
    set.switch("Hitsounds");
    set.app.seek(3_000.0);
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [(3000.0, snare, 45)]);
}

#[test]
fn hits_whose_name_plays_another_sound_here_are_left_out_and_named() {
    let mut changed = set("paste-changed-sound");
    changed.draw_and_copy(&[(1000.0, rim(), 45)]);
    changed.discard_and_switch("Hard");
    let before = changed.hits();
    std::fs::write(changed.scratch.path("mapset/rim.wav"), wave(12_000)).unwrap();
    changed.switch("Insane");
    changed.app.command("paste");
    assert_eq!(changed.hits(), before);
    assert_eq!(changed.app.status(), "Pasted 0 hits · 1 left out: another sound here for rim.wav");
    assert!(!changed.app.is_dirty());

    // A numbered sound without a file goes where the skin plays it too, and nowhere else.
    let lane = standard(SampleSet::Soft, Hitsound::Clap, 7);
    let mut numbered = set("paste-numbered");
    numbered.draw_and_copy(&[(1000.0, lane.clone(), 45)]);
    numbered.discard_and_switch("Hard");
    let before = numbered.hits();
    numbered.app.command("paste");
    assert_eq!(numbered.new_hits(&before), [(1000.0, lane, 45)]);
    std::fs::write(numbered.scratch.path("mapset/soft-hitclap7.wav"), wave(7000)).unwrap();
    numbered.discard_and_switch("Insane");
    let before = numbered.hits();
    numbered.app.command("paste");
    assert_eq!(numbered.hits(), before);
    assert_eq!(numbered.app.status(), "Pasted 0 hits · 1 left out: another sound here for soft-hitclap7");
}

#[test]
fn undoing_the_hit_and_kit_after_copy_cannot_turn_a_numbered_file_into_skin() {
    use crate::drum_view::DrumView;
    use dawsu_hitsounding::{
        drum_kit::{DrumKit, KitLane, KitPlan},
        drums::{BUILTIN_DRUM_MAPS, read_dawsudrum},
    };
    let mut set = set("paste-undo-kit");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut set.app);
    let file = "soft-hitclap7.wav";
    let lane = standard(SampleSet::Soft, Hitsound::Clap, 7);
    let bytes = wave(1900);
    let mut pending = set.app.document().unwrap().pending.clone();
    pending.add(file, &bytes).unwrap();
    let clip = dawsu_audio::decode_bytes(bytes.clone(), Some("wav")).unwrap();
    let mut map = read_dawsudrum(BUILTIN_DRUM_MAPS[0].1).unwrap();
    map.rows.truncate(1);
    map.rows[0].lane = Some(format!("BeatmapFile|{file}"));
    let binding = KitLane { identity: lane.clone(), slot: Some(lane.clone()), file: Some(file.into()) };
    let kit = DrumKit {
        name: "Clap".into(),
        lanes: [(map.rows[0].id.clone(), binding)].into(),
        map,
        audio: [(file.into(), bytes)].into(),
        defaults: Default::default(),
        silent_by_drum: false,
        silent_rows: Default::default(),
    };
    let plan = KitPlan { kit, changes: vec![], reuse: Default::default() };
    drums.apply_full_kit(&mut set.app, plan, pending, [(file.into(), clip)].into(), Default::default()).unwrap();
    set.draw_and_copy(&[(1000.0, lane.clone(), 45)]);
    assert_eq!(set.composer().hitsounds().lane(&lane).unwrap().plays_as(), SampleIdentity::File(file.into()));
    set.app.command("undo");
    set.app.command("undo");
    assert!(set.app.document().unwrap().pending.get(file).is_none());
    set.switch("Hard");
    let before = set.hits();
    set.app.command("paste");
    assert_eq!(set.hits(), before);
    assert_eq!(set.app.status(), "Pasted 0 hits · 1 left out: no saved file here for soft-hitclap7");
}

#[test]
fn hits_of_a_drum_instrument_stay_with_it_even_when_it_is_removed_after_a_cut() {
    let instrument = || {
        let processor = Box::new(super::SilentProcessor);
        let (mut handle, source) = drum_vst::DrumVstLiveHandle::new("kit".into(), "Kit".into(), "kit.vst3".into(), None, true, processor);
        handle.set_routed_notes(HashMap::from([(clap(), 38)]));
        (handle, source)
    };
    let mut copied = set("paste-instrument");
    let (handle, _source) = instrument();
    copied.app.plugins.drum_vst = Some(handle);
    copied.draw_and_copy(&[(1000.0, clap(), 35), (1000.0, rim(), 45)]);
    copied.discard_and_switch("Hard");
    let before = copied.hits();
    copied.app.command("paste");
    assert_eq!(copied.new_hits(&before), [(1000.0, rim(), 45)]);
    assert_eq!(copied.app.status(), format!("Pasted 1 hit · 1 left out: a drum instrument plays {}", lane_name(&clap())));

    let mut cut = set("paste-cut-instrument");
    cut.draw_and_copy(&[(1000.0, clap(), 35)]);
    let (handle, _source) = instrument();
    cut.app.plugins.drum_vst = Some(handle);
    cut.app.command("cut");
    cut.app.plugins.drum_vst = None;
    cut.app.command("copy");
    cut.discard_and_switch("Hard");
    let before = cut.hits();
    cut.app.command("paste");
    assert_eq!(cut.hits(), before);
    assert_eq!(cut.app.status(), format!("Pasted 0 hits · 1 left out: a drum instrument plays {}", lane_name(&clap())));
}

#[test]
fn sibling_paste_refuses_two_failed_decodes_but_keeps_a_blank_wav() {
    let mut set = set("paste-corrupt-and-blank");
    std::fs::write(set.scratch.path("mapset/rim.wav"), b"broken").unwrap();
    std::fs::write(set.scratch.path("mapset/blank.wav"), sample_checks::silent_wav_44(44_100, 2)).unwrap();
    set.switch("Hard");
    let silent = (1500.25, SampleIdentity::File("blank.wav".into()), 45);
    set.draw_and_copy(&[(1500.5, rim(), 55), silent.clone()]);
    set.discard_and_switch("Insane");
    let before = set.hits();
    set.app.take_notices();
    set.app.command("paste");
    assert_eq!(set.new_hits(&before), [silent]);
    assert!(set.app.status().starts_with("Pasted 1 hit · 1 left out:"), "{}", set.app.status());
    assert!(set.app.status().contains("rim.wav"));
    assert!(set.app.take_notices().iter().any(|note| note.body == set.app.status()));
}
