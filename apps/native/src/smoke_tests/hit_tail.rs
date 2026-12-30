use super::*;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};

#[test]
fn mapper_03_shorten_one_crash() {
    shorten_crash(48000, 38400, |h| {
        let rect = h.get_by_label("Crash cutoff").rect();
        drag(h, egui::PointerButton::Primary, rect.center(), egui::pos2(rect.left() + rect.width() * 0.4, rect.center().y));
        assert_eq!(h.state().app.hit_tail().unwrap().end(), 15360);
    });
}

#[test]
fn mapper_03_type_cutoff_one_digit_per_frame() {
    shorten_crash(44100, 37485, |h| {
        h.state_mut().app.set_hit_tail_end(37484);
        h.run_steps(3);
        assert!(project_file::says(h, "Ends at 00:01.850"));
        h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "End after").click();
        h.run_steps(3);
        h.key_press_modifiers(CTRL, egui::Key::A);
        h.run_steps(2);
        for digit in ["3", "2", "0"] {
            h.event(egui::Event::Text(digit.into()));
            h.run_steps(1);
            assert_eq!(h.state().app.hit_tail().unwrap().end(), 37484);
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().app.hit_tail().unwrap().end(), 14112);
        assert!(project_file::says(h, "Frame 14112"));
        assert!(project_file::says(h, "Ends at 00:01.320"));
    });
}

fn shorten_crash(rate: u32, frames: usize, edit: impl FnOnce(&mut Harness<'_, Native>)) {
    let _guard = palette_lock();
    let scratch = Scratch::new(&format!("mapper-03-{rate}"));
    let root = scratch.path("mapset");
    fs::create_dir_all(&root).unwrap();
    let map = root.join("Studio - Afterglow (Mapper) [Hard].osu");
    fs::write(&map,"osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Afterglow\nArtist:Studio\nCreator:Mapper\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,72,1,0\n\n[HitObjects]\n256,192,1000,1,4,1:1:1:72:\n256,192,2000,1,4,1:1:1:80:\n").unwrap();
    let mut noise = 0x9c83_5ab1_u32;
    let samples: Vec<_> = (0..frames)
        .map(|i| {
            let t = i as f32;
            // Broadband attack and beating partials with a faster, uneven metallic decay.
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let hiss = noise as i32 as f32 / i32::MAX as f32;
            let ring = (t * 0.49).sin() + (t * 0.493).sin() + (t * 0.734).sin();
            let swell = 0.69 + 0.19 * (t * 0.009).cos() + 0.12 * (t * 0.0037).cos();
            (0.57 * hiss + 0.14 * ring) * swell * (-t / 13500.).exp()
        })
        .collect();
    let bytes = dawsu_application::sample_checks::encode_pcm16_wav(&samples, rate, 1).unwrap();
    let source = root.join("normal-hitfinish.wav");
    fs::write(&source, &bytes).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(3);
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    let key = h
        .state()
        .app
        .document()
        .unwrap()
        .composer
        .selection_in_time_order()
        .into_iter()
        .find(|key| matches!(key.lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Finish), .. }))
        .unwrap();
    let original = h.state().app.lane_clip(&key.lane).unwrap();
    h.state_mut().app.select_hit(key.clone(), false);
    h.run_steps(3);
    let before = h.state().app.document().unwrap().composer.history.position();
    h.get_by_label("Shorten hit…").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.hit_tail().is_some_and(|t| !t.loading()) || n.app.error().is_some());
    assert_eq!(h.state().app.error(), None);
    h.run_steps(4);
    edit(&mut h);
    h.get_by_label("Audition cut").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.hit_tail().is_some_and(|t| !t.loading()));
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(4., 4.)));
    h.run_steps(3);
    assert!(crate::smoke_tests::project_file::says(&h, "This hit · 00:01.000 · 72%"));
    assert!(crate::smoke_tests::project_file::says(&h, "Next hit · 00:02.000 · 80%"));
    assert!(crate::smoke_tests::project_file::says(&h, "Ends at 00:01.320"));
    if rate == 48000 {
        project_file::shoot(&mut h, "mapper-03");
    }
    let name = h.state().app.hit_tail().unwrap().name().to_owned();
    h.get_by_label("Apply to this hit").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.hit_tail().is_none());
    assert_eq!(h.state().app.error(), None);
    let composer = &h.state().app.document().unwrap().composer;
    assert_eq!(composer.history.position(), before + 1);
    let changed = composer.selection_in_time_order()[0].clone();
    assert_ne!(changed.lane, key.lane);
    assert_eq!(composer.hitsounds().moments()[0].hit_volume(&changed.lane), 72);
    assert!(composer.hitsounds().moments()[1].has_hit(&key.lane));
    let cut = h.state().app.lane_clip(&changed.lane).unwrap();
    let end = rate as usize * 320 / 1000;
    let fade_start = end - (rate as usize * 12 + 500) / 1000;
    assert_eq!(cut.samples.len(), end);
    assert_eq!(cut.samples[..fade_start], original.samples[..fade_start]);
    assert_eq!(cut.samples.last(), Some(&0.));
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert!(!root.join(&name).exists());
    h.state_mut().app.go_to_history(before);
    let composer = &h.state().app.document().unwrap().composer;
    assert!(composer.hitsounds().moments()[0].has_hit(&key.lane));
    assert!(!composer.lanes.contains(&changed.lane));
    fs::write(root.join(&name), b"occupied").unwrap();
    h.state_mut().app.go_to_history(before + 1);
    settle_jobs(&mut h, "refused conflicting redo");
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), before);
    assert!(h.state_mut().app.take_error().is_some());
    fs::rename(root.join(name), root.join("other.wav")).unwrap();
    h.state_mut().app.go_to_history(before + 1);
    settle_jobs(&mut h, "retry shortened hit");
    assert_eq!(h.state().app.error(), None);
    assert_eq!(h.state().app.lane_clip(&changed.lane).unwrap().samples, cut.samples);
}

#[test]
fn mapper_03b_two_lanes_stop_open_hat() {
    let _guard = palette_lock();
    let scratch = Scratch::new("mapper-03b");
    let mut h = hat_map(&scratch);
    let before = h.state().app.document().unwrap().composer.history.position();
    for label in ["Cutoff rules…", "Closed Hat.wav", "Pedal.wav", "Audition hit"] {
        let label = if label.ends_with(".wav") { cutoff_lane_label(&h, &SampleIdentity::File(label.into())) } else { label };
        h.get_by_role_and_label(egui::accesskit::Role::Button, label).click();
        h.run_steps(2);
        step_until(&mut h, Duration::from_secs(10), |n| n.app.cutoff_draft().is_some_and(|d| !d.loading()) || n.app.error().is_some());
        assert_eq!(h.state().app.error(), None);
        h.run_steps(3);
    }
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(4., 4.)));
    h.run_steps(3);
    assert!(project_file::says(&h, "2 of 3 hits shortened"));
    assert!(project_file::says(&h, "320 ms"));
    assert!(project_file::says(&h, "180 ms"));
    assert!(project_file::says(&h, "Full length"));
    project_file::shoot(&mut h, "mapper-03b");
    h.get_by_label("Apply rule").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.cutoff_draft().is_none());
    let composer = &h.state().app.document().unwrap().composer;
    assert_eq!(composer.history.position(), before + 1);
    assert_eq!(composer.hitsounds().choke_rules()["Open Hat.wav"].triggers.len(), 2);
    h.state_mut().app.go_to_history(before);
    assert!(h.state().app.document().unwrap().composer.hitsounds().choke_rules().is_empty());
    h.state_mut().app.go_to_history(before + 1);
    h.run_steps(4);
    h.get_by_label("Cutoff rules…").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.cutoff_draft().is_some_and(|d| !d.loading()));
    h.run_steps(3);
    assert_eq!(h.state().app.cutoff_draft().unwrap().source, "Open Hat.wav");
    h.get_by_label("Remove rule").click();
    h.run_steps(3);
    assert!(h.state().app.document().unwrap().composer.hitsounds().choke_rules().is_empty());
}

// The picker can prefix a filename with its drum lane name. AccessKit matches the entire label.
fn cutoff_lane_label<'a>(h: &'a Harness<'_, Native>, lane: &SampleIdentity) -> &'a str {
    let draft = h.state().app.cutoff_draft().unwrap();
    let (_, label) = draft.lanes.iter().find(|(id, _)| id == lane).unwrap();
    label
}

#[test]
fn mapper_03b_five_lanes_and_four_examples_fit_without_scrolling() {
    let _guard = palette_lock();
    let scratch = Scratch::new("mapper-03b-picker");
    let mut h = hat_map_with_extra_hits(&scratch, &[(2100, "Kick"), (2200, "Snare"), (3000, "Open Hat")]);
    h.set_size(egui::vec2(1564., 871.));
    h.run_steps(3);
    let button = egui::accesskit::Role::Button;
    h.get_by_role_and_label(button, "Cutoff rules…").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.cutoff_draft().is_some_and(|d| !d.loading()));
    h.run_steps(3);
    for name in ["Closed Hat.wav", "Pedal.wav", "Snare.wav"] {
        let lane = SampleIdentity::File(name.into());
        let rect = h.get_by_role_and_label(button, cutoff_lane_label(&h, &lane)).rect();
        click_at(&mut h, rect.center_bottom() - egui::vec2(0., 2.), 1);
        step_until(&mut h, Duration::from_secs(10), |n| n.app.cutoff_draft().is_some_and(|d| !d.loading()));
        h.run_steps(3);
        assert!(h.state().app.cutoff_draft().unwrap().triggers.contains(&lane), "{name}");
    }
    let fourth = h.get_by_role_and_label(button, "00:03.000").rect();
    click_at(&mut h, fourth.center_bottom() - egui::vec2(0., 2.), 1);
    assert_eq!(h.state().app.cutoff_draft().unwrap().current, 3);
}

fn hat_map(scratch: &Scratch) -> Harness<'static, Native> {
    hat_map_with_extra_hits(scratch, &[])
}

fn hat_map_with_extra_hits(scratch: &Scratch, extra: &[(i32, &str)]) -> Harness<'static, Native> {
    let root = scratch.path("mapset");
    fs::create_dir_all(&root).unwrap();
    let map = root.join("Studio - Afterglow (Mapper) [Hats].osu");
    let mut osu = String::from(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Afterglow\nArtist:Studio\nCreator:Mapper\nVersion:Hats\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,72,1,0\n\n[HitObjects]\n",
    );
    let hits = [(1000, "Open Hat"), (1320, "Closed Hat"), (1500, "Open Hat"), (1680, "Pedal"), (2000, "Open Hat")];
    for &(time, name) in hits.iter().chain(extra) {
        osu.push_str(&format!("256,192,{time},1,0,1:1:1:72:{name}.wav\n"));
        let samples: Vec<_> = (0..38400)
            .map(|i| {
                let t = i as f32;
                let hiss = (i as u32).wrapping_mul(2654435761).rotate_left(11) as i32 as f32 / i32::MAX as f32;
                (0.44 * hiss + 0.21 * (t * 0.79).sin() + 0.22 * (t * 1.171).cos()) * (0.78 + 0.22 * (t * 0.004).sin()) * (-t / 15600.).exp()
            })
            .collect();
        fs::write(root.join(format!("{name}.wav")), dawsu_application::sample_checks::encode_pcm16_wav(&samples, 48000, 1).unwrap()).unwrap();
    }
    fs::write(&map, osu).unwrap();
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(3);
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    let key = h
        .state()
        .app
        .document()
        .unwrap()
        .composer
        .selection_in_time_order()
        .into_iter()
        .find(|key| key.lane == SampleIdentity::File("Open Hat.wav".into()))
        .unwrap();
    h.state_mut().app.select_hit(key, false);
    h.run_steps(3);
    h
}

#[test]
fn mapper_03_used_only_follows_named_cut_through_redo() {
    let _guard = palette_lock();
    let scratch = Scratch::new("mapper-03-used");
    let mut h = hat_map(&scratch);
    let native = h.state_mut();
    native.lane_options.toggle_used(native.scene.as_ref());
    native.token = None;
    h.run_steps(3);
    h.get_by_label("Shorten hit…").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.hit_tail().is_some_and(|t| !t.loading()));
    let name = h.state().app.hit_tail().unwrap().name().to_owned();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "End after").click();
    h.run_steps(3);
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    for digit in ["1", "2", "0"] {
        h.event(egui::Event::Text(digit.into()));
        h.run_steps(1);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().app.hit_tail().unwrap().end(), 5760);
    assert!(project_file::says(&h, "Ends at 00:01.120"));
    h.get_by_label("Apply to this hit").click();
    h.run_steps(2);
    step_until(&mut h, Duration::from_secs(10), |n| n.app.hit_tail().is_none());
    h.run_steps(4);
    let visible = |n: &Native| {
        assert!(n.lane_options.used.is_some());
        n.lanes.rows.iter().any(|r| r.name == name && r.names(n.app.active_lane()) && r.hits_ms.contains(&1000.))
    };
    assert!(visible(h.state()));
    let pos = h.state().app.document().unwrap().composer.history.position();
    h.state_mut().app.go_to_history(pos - 1);
    h.run_steps(3);
    assert!(!h.state().lanes.rows.iter().any(|r| r.name == name));
    assert!(h.state().lanes.rows.iter().any(|r| r.name == "Open Hat.wav" && r.names(h.state().app.active_lane()) && r.hits_ms.contains(&1000.)));
    h.state_mut().app.go_to_history(pos);
    settle_jobs(&mut h, "redo named cut");
    h.run_steps(3);
    assert!(visible(h.state()));
}
