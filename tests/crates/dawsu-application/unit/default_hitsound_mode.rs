use super::*;
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::compile::mix_reason;
use dawsu_test_support::Scratch;
use std::fs;

fn open_minimal_map(scratch: &Scratch) -> Application {
    let path = scratch.path("DefaultMode.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n",
        "256,192,1500,1,0,0:0:0:0:\r\n",
    );
    fs::write(&path, raw).unwrap();
    let mut app = Application::headless_persistent(scratch.path("data"));
    crate::tests::open(&mut app, path);
    app
}

#[test]
fn toggle_default_mode_switches_volume_line_and_shows_12_canonical_lanes() {
    let scratch = Scratch::new("default-mode-toggle");
    let mut app = open_minimal_map(&scratch);
    assert!(!app.default_hitsound_mode());
    assert!(!app.preferences().volume_lane_line_mode);

    app.set_default_hitsound_mode(true);
    assert!(app.default_hitsound_mode());
    assert!(app.preferences().volume_lane_line_mode, "toggling ON must switch to Line volume mode");

    let doc = app.document().unwrap();
    let (rows, backing) = crate::presentation::lane_header_rows(doc, &|_| false);
    assert_eq!(rows.len(), 12, "Default mode projects exactly the 12 canonical skin lanes");
    assert!(backing.is_empty());

    // Place conflicting additions and verify zero MixReason.
    let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let row_sw = doc.composer.lanes.iter().position(|l| l == &soft_whistle).unwrap() as i32;
    let row_dc = doc.composer.lanes.iter().position(|l| l == &drum_clap).unwrap() as i32;
    {
        let c = &mut app.doc_session.document.as_mut().unwrap().composer;
        c.insert(SongTime::from_ms(1000.0), row_sw);
        c.insert(SongTime::from_ms(1000.0), row_dc);
    }
    let m = &app.document().unwrap().composer.hitsounds().moments()[0];
    let layers: Vec<_> = m.hits().map(|l| (l.clone(), m.hit_volume(l))).collect();
    assert_eq!(mix_reason(&layers), None);
    assert!(!m.has_hit_volume_overrides());

    // Toggle OFF restores prior volume line mode.
    app.set_default_hitsound_mode(false);
    assert!(!app.default_hitsound_mode());
    assert!(!app.preferences().volume_lane_line_mode, "toggling OFF must restore prior volume mode");
}

#[test]
fn default_mode_preserves_hidden_lanes_and_syncs_drum_view_kit() {
    let scratch = Scratch::new("default-mode-hidden-and-drum-kit");
    let mut app = open_minimal_map(&scratch);
    let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    app.doc_session.document.as_mut().unwrap().composer.history.update_external(|h| {
        h.ensure_virtual_lane(&soft_whistle);
        h.set_lane_hidden(&soft_whistle, true);
    });
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle));

    let mut drum_view = crate::drum_view::DrumView::for_editor();
    drum_view.sync_on_document_open(&mut app);
    let before_kit = drum_view.active_map(&app).map(|m| m.name.clone());

    app.set_default_hitsound_mode(true);
    drum_view.sync_on_document_open(&mut app);
    assert_eq!(
        drum_view.active_map(&app).map(|m| m.name.as_str()),
        Some(dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME),
        "Drums tab must bind Default osu! kit while Default mode is ON"
    );
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle), "toggling Default mode ON must not mutate hidden_lanes");

    app.set_default_hitsound_mode(false);
    drum_view.sync_on_document_open(&mut app);
    assert_eq!(drum_view.active_map(&app).map(|m| m.name.clone()), before_kit, "Drums tab must restore prior kit when toggled OFF");
    assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle), "hidden_lanes must remain intact after toggling Default mode OFF");
}
