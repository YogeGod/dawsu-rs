use super::*;
use crate::view::{snapshot_native_scene, snapshot_scene};

const HS_SIBLING_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Art\r\nVersion:Hitsounds\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

#[test]
fn snapshot_native_scene_matches_scene_without_overlays_or_disk_reads() {
    let scratch = Scratch::new("native-scene-perf");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let main_osu = folder.join("main.osu");
    let hs_osu = folder.join("hs.osu");
    std::fs::write(&main_osu, SLIDER_MAP).unwrap();
    std::fs::write(&hs_osu, HS_SIBLING_MAP).unwrap();

    let mut app = Application::headless();
    open(&mut app, main_osu);

    let full = snapshot_scene(&app, true).expect("full scene");
    let native = snapshot_native_scene(&app).expect("native scene");

    assert_eq!(native.path, full.path);
    assert_eq!(native.lanes.len(), full.lanes.len());
    assert_eq!(native.lane_order, full.lane_order);
    assert_eq!(native.sections, full.sections, "native Keysounds still consumes scene.sections");
    assert_eq!(native.hs_difficulties, vec![hs_osu.canonicalize().unwrap_or_else(|_| hs_osu.clone())]);
    assert!(native.combos.is_none(), "native scene must skip unused combo overlay");
    assert!(native.gameplay.is_none(), "native scene must skip unused gameplay overlay");

    // Deleting the sibling .osu file after open proves snapshot_native_scene and snapshot_scene
    // read cached hs_difficulties rather than performing synchronous fs::read_to_string per frame.
    std::fs::remove_file(&hs_osu).unwrap();
    let native_after = snapshot_native_scene(&app).expect("native scene after sibling removal");
    assert_eq!(native_after.hs_difficulties.len(), 1, "must use cached hs_difficulties without disk reads");
}

#[test]
fn view_state_token_without_transport_ignores_playing_toggle_only() {
    let scratch = Scratch::new("token-transport-split");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let main_osu = folder.join("main.osu");
    std::fs::write(&main_osu, SLIDER_MAP).unwrap();

    let mut app = Application::headless();
    open(&mut app, main_osu);

    let t_stopped = app.view_state_token();
    let s_stopped = t_stopped.without_transport();

    // Toggling playing changes full token while scene token stays equal.
    app.playback.simulated_playing = Some(true);
    let t_playing = app.view_state_token();
    assert_ne!(t_stopped, t_playing);
    assert_eq!(s_stopped, t_playing.without_transport(), "playing toggle alone must not invalidate scene cache");

    // Neither do the Song, Hitsounds and Master faders: no lane or hit shows them.
    for step in 0..60 {
        app.set_bus_gain(|p| (p.song_gain, p.hitsound_gain, p.master_gain) = (step as f32 / 60.0, step as f32 / 30.0, 0.5));
    }
    assert_ne!(t_playing, app.view_state_token());
    assert_eq!(s_stopped, app.view_state_token().without_transport(), "a fader drag must not invalidate scene cache");
    assert_eq!(app.playback_hitsound_gain(), 59.0 / 30.0);

    // Non-transport mutations (e.g., view_revision bump) still invalidate scene token.
    app.bump_view_revision();
    assert_ne!(s_stopped, app.view_state_token().without_transport());
}

#[test]
fn add_difficulty_updates_and_prunes_cached_hs_difficulties() {
    let scratch = Scratch::new("doc-add-diff-hs-sync");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let main_osu = folder.join("main.osu");
    let extra_osu = folder.join("extra.osu");
    std::fs::write(&main_osu, SLIDER_MAP).unwrap();

    let mut app = Application::headless();
    open(&mut app, main_osu);
    assert!(snapshot_native_scene(&app).unwrap().hs_difficulties.is_empty());

    std::fs::write(&extra_osu, HS_SIBLING_MAP).unwrap();
    let canonical_extra = extra_osu.canonicalize().unwrap_or_else(|_| extra_osu.clone());
    app.doc_session.document.as_mut().unwrap().add_difficulty(canonical_extra.clone());
    assert_eq!(snapshot_native_scene(&app).unwrap().hs_difficulties, vec![canonical_extra.clone()]);

    // Overwriting the same file as a regular non-HS difficulty must prune stale hs_difficulties.
    std::fs::write(&extra_osu, SLIDER_MAP).unwrap();
    app.doc_session.document.as_mut().unwrap().add_difficulty(canonical_extra);
    assert!(snapshot_native_scene(&app).unwrap().hs_difficulties.is_empty());
}
