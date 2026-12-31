use super::*;
use crate::tests::{sample_osu, until};
use dawsu_test_support::Scratch;
use std::fs;

fn open_and_settle_scan(app: &mut Application, path: &Path) {
    app.request_open(path.to_path_buf());
    until(app, "open + sibling scan", |app| !app.is_busy() && !app.jobs.async_jobs.shared_base_scan.is_active());
    assert!(app.error().is_none(), "{:?}", app.error());
}

#[test]
fn auto_resolves_densest_non_hs_sibling_on_hitsounds_diff_and_hides_on_regular_diff() {
    let scratch = Scratch::new("guide-auto-resolve");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let hs = mapset.join("Artist - Song (Mapper) [Hitsounds].osu");
    let normal = mapset.join("Artist - Song (Mapper) [Normal].osu");
    let insane = mapset.join("Artist - Song (Mapper) [Insane].osu");
    let extra_hs = mapset.join("Artist - Song (Mapper) [Hitsounds 2].osu");

    fs::write(&hs, sample_osu("Hitsounds", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&normal, sample_osu("Normal", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&insane, sample_osu("Insane", &["256,192,1000,1,0,0:0:0:0:", "256,192,1500,1,0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&extra_hs, sample_osu("Hitsounds 2", &["256,192,3000,1,0,0:0:0:0:"])).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    assert_eq!(app.guide_choice(), &GuideChoice::Auto);

    open_and_settle_scan(&mut app, &hs);
    assert!(app.document().unwrap().hs_mode);

    let diffs = app.guide_diffs();
    let versions: Vec<&str> = diffs.iter().map(|(v, _, _)| v.as_str()).collect();
    assert_eq!(versions, vec!["Insane", "Normal"]);
    assert_eq!(diffs[0].2, 3);
    assert_eq!(diffs[1].2, 1);

    let (label, objects) = app.guide_objects().expect("Auto should resolve densest non-HS sibling");
    assert_eq!(label, "Insane");
    assert_eq!(objects.len(), 3);

    // Switching to Off hides it; choosing a specific File shows that file.
    app.set_guide_choice(GuideChoice::Off);
    assert!(app.guide_objects().is_none());
    app.set_guide_choice(GuideChoice::File(normal.clone()));
    let (label, objects) = app.guide_objects().expect("Explicit File choice shows Normal");
    assert_eq!(label, "Normal");
    assert_eq!(objects.len(), 1);

    // Switching to a regular diff inside the SAME mapset preserves explicit File choice,
    // while Auto stays hidden on regular diffs.
    open_and_settle_scan(&mut app, &insane);
    assert!(!app.document().unwrap().hs_mode);
    assert_eq!(app.guide_choice(), &GuideChoice::File(normal.clone()));
    assert_eq!(app.guide_objects().map(|(l, _)| l), Some("Normal"));

    app.set_guide_choice(GuideChoice::Auto);
    assert!(app.guide_objects().is_none(), "Auto must stay hidden on non-HS diff");
}

#[test]
fn guide_choice_is_session_only_and_resets_on_mapset_switch_and_close() {
    let scratch = Scratch::new("guide-reset-mapset");
    let mapset_a = scratch.path("mapset_a");
    let mapset_b = scratch.path("mapset_b");
    fs::create_dir_all(&mapset_a).unwrap();
    fs::create_dir_all(&mapset_b).unwrap();

    let a_hs = mapset_a.join("Song A [Hitsounds].osu");
    let a_hard = mapset_a.join("Song A [Hard].osu");
    let b_hs = mapset_b.join("Song B [Hitsounds].osu");
    let b_easy = mapset_b.join("Song B [Easy].osu");

    fs::write(&a_hs, sample_osu("Hitsounds", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&a_hard, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&b_hs, sample_osu("Hitsounds", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    fs::write(&b_easy, sample_osu("Easy", &["256,192,2000,1,0,0:0:0:0:"])).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open_and_settle_scan(&mut app, &a_hs);
    app.set_guide_choice(GuideChoice::Off);
    assert_eq!(app.guide_choice(), &GuideChoice::Off);

    // Same mapset difficulty switch preserves session choice.
    open_and_settle_scan(&mut app, &a_hard);
    assert_eq!(app.guide_choice(), &GuideChoice::Off);

    // Different mapset resets to Auto.
    open_and_settle_scan(&mut app, &b_hs);
    assert_eq!(app.guide_choice(), &GuideChoice::Auto);
    assert_eq!(app.guide_objects().map(|(l, _)| l), Some("Easy"));

    // Closing document resets to Auto.
    app.set_guide_choice(GuideChoice::File(b_easy.clone()));
    app.close_document();
    assert_eq!(app.guide_choice(), &GuideChoice::Auto);
    assert!(app.guide_objects().is_none());

    // Reopening mapset_a starts fresh at Auto (not persisted in SessionSettings).
    open_and_settle_scan(&mut app, &a_hs);
    assert_eq!(app.guide_choice(), &GuideChoice::Auto);
    assert_eq!(app.guide_objects().map(|(l, _)| l), Some("Hard"));
}

#[test]
fn guide_objects_match_decompile_moments_one_to_one() {
    let scratch = Scratch::new("guide-decompile-parity");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).unwrap();

    let hs = mapset.join("Parity [Hitsounds].osu");
    // Sibling with circle (1000), slider with 2 slides/repeat (2000..3000 -> head 2000, repeat 2500, tail 3000),
    // and spinner (4000..5500 -> end 5500).
    let ref_diff = mapset.join("Parity [Reference].osu");
    fs::write(&hs, sample_osu("Hitsounds", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    let ref_content = sample_osu("Reference", &["256,192,1000,1,0,0:0:0:0:", "256,192,2000,2,0,L|396:192,2,140", "256,192,4000,8,0,5500"]);
    fs::write(&ref_diff, &ref_content).unwrap();

    let parsed = dawsu_osu_format::OsuFile::read(ref_content.as_bytes().to_vec()).file;
    let decompiled = match dawsu_hitsounding::decompile(&parsed, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("expected clean decompile"),
    };
    let mut expected_times: Vec<f64> =
        decompiled.moments().iter().filter(|m| !matches!(m.place(), dawsu_hitsounding::Place::NoObject)).map(|m| m.time().ms()).collect();
    expected_times.sort_by(f64::total_cmp);

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open_and_settle_scan(&mut app, &hs);
    let (label, objects) = app.guide_objects().expect("Reference guide populated");
    assert_eq!(label, "Reference");
    let actual_times: Vec<f64> = objects.iter().map(|o| o.time_ms).collect();
    assert_eq!(actual_times, expected_times);
    assert_eq!(
        objects.iter().map(|o| o.kind).collect::<Vec<_>>(),
        vec![GuideObjectKind::Circle, GuideObjectKind::SliderHead, GuideObjectKind::SliderRepeat, GuideObjectKind::SliderTail, GuideObjectKind::SpinnerEnd,]
    );
}
