use super::*;
use crate::tests::standard as std_id;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;

fn decompile_fixture(osu_text: &str, files: &[&str]) -> (Hitsounds, OsuFile) {
    let parsed = OsuFile::read(osu_text.as_bytes().to_vec()).file;
    let folder: Vec<String> = files.iter().map(|s| (*s).to_string()).collect();
    let mut progress = |_, _| {};
    let Decompiled::Done(hits) = decompile(&parsed, &folder, &|| false, &mut progress) else {
        panic!("expected osu standard fixture to decompile");
    };
    (hits, parsed)
}

#[test]
fn choose_member_lane_follows_moment_then_timing_point_then_preferred_or_primary() {
    let osu = "osu file format v14\n\n[General]\nMode:0\nSampleSet:Drum\n\n[TimingPoints]\n0,500,4,3,1,100,1,0\n1000,-100,4,2,2,100,0,0\n2000,-100,4,3,0,100,0,0\n\n[HitObjects]\n256,192,500,1,8,1:2:2:0:\n";
    let (mut hits, file) = decompile_fixture(osu, &["drum-hitnormal.wav", "drum-hitnormal2.wav", "drum-hitnormal3.wav", "normal-hitclap2.wav"]);

    let d1 = std_id(SampleSet::Drum, Hitsound::Normal, 1);
    let d2 = std_id(SampleSet::Drum, Hitsound::Normal, 2);
    let d3 = std_id(SampleSet::Drum, Hitsound::Normal, 3);
    let s2 = std_id(SampleSet::Soft, Hitsound::Normal, 2);
    let members = vec![d1.clone(), d2.clone(), d3.clone()];

    // 1. Moment match at 500 ms: existing addition is Clap index 2 -> index matches d2 (over d1 primary).
    assert_eq!(choose_member_lane(&hits, &file, 500.0, &members, None), d2);

    // If an exact (Soft, 2) member is present at 500 ms (Soft Clap 2) or 750 ms (Soft Normal 2), exact pair wins over index-only match.
    let members_with_s2 = vec![d1.clone(), d2.clone(), d3.clone(), s2.clone()];
    assert_eq!(choose_member_lane(&hits, &file, 500.0, &members_with_s2, None), s2);
    let clap_s2 = std_id(SampleSet::Soft, Hitsound::Clap, 2);
    let clap_members = vec![std_id(SampleSet::Normal, Hitsound::Clap, 2), clap_s2.clone()];
    let m_clap = hits.add_moment(SongTime::from_ms(750.0), 100);
    hits.add_hit(m_clap, s2.clone());
    assert_eq!(choose_member_lane(&hits, &file, 750.0, &clap_members, None), clap_s2);

    // 2. Active timing point match at 1200 ms: (Soft, 2) active -> picks s2.
    assert_eq!(choose_member_lane(&hits, &file, 1200.0, &members_with_s2, None), s2);

    // At 2000 ms (Drum, index 0): Skin (Drum, 0) exact match wins if present.
    let d0 = std_id(SampleSet::Drum, Hitsound::Normal, 0);
    let with_skin = vec![d2.clone(), d1.clone(), d0.clone()];
    assert_eq!(choose_member_lane(&hits, &file, 2000.0, &with_skin, None), d0);

    // 3. Fallback when neither moment nor timing point narrows within members -> preferred else primary.
    let generic_members = vec![SampleIdentity::File("kick-a.wav".into()), SampleIdentity::File("kick-b.wav".into())];
    assert_eq!(choose_member_lane(&hits, &file, 1500.0, &generic_members, Some(&generic_members[1])), generic_members[1]);
    assert_eq!(choose_member_lane(&hits, &file, 1500.0, &generic_members, None), generic_members[0]);
}

// Grouped editing fixture: rows 0+1 merge into one kick group, row 2 is a snare, row 3 the
// hitnormal. File lanes keep `choose_member_lane` on its preferred/primary fallback.
fn kick_a() -> SampleIdentity {
    SampleIdentity::File("kick-a.wav".into())
}
fn kick_b() -> SampleIdentity {
    SampleIdentity::File("kick-b.wav".into())
}
fn snare() -> SampleIdentity {
    SampleIdentity::File("snare.wav".into())
}
fn normal() -> SampleIdentity {
    std_id(SampleSet::Normal, Hitsound::Normal, 0)
}

fn merged(rows: &[usize]) -> PaintRow<'_> {
    PaintRow { members: rows, sounds: rows, strike: None }
}

fn grouped_fixture() -> (Composer, OsuFile, DrumRowGroups) {
    let osu = "osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
    let (hits, file) = decompile_fixture(osu, &[]);
    let mut composer = Composer::new(hits);
    composer.lanes = vec![kick_a(), kick_b(), snare(), normal()];
    composer.tempo =
        dawsu_editor::tempo::TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);
    let groups =
        DrumRowGroups { groups: vec![vec![0, 1], vec![2], vec![3]], group_of_lane: HashMap::from([(0, 0), (1, 0), (2, 1), (3, 2)]), ..Default::default() };
    (composer, file, groups)
}

fn seed(composer: &mut Composer, at_ms: f64, lanes: &[SampleIdentity], volume: i32) -> usize {
    // `add_moment` appends, so the new moment's index is the current length.
    let id = composer.hitsounds().moments().len();
    composer.history.update_external(|h| {
        let m = h.add_moment(SongTime::from_ms(at_ms), volume);
        for lane in lanes {
            h.add_hit_with_volume(m, lane.clone(), volume);
        }
    });
    id
}

fn moment_at(composer: &Composer, at_ms: f64) -> Option<usize> {
    nearest_moment(composer.hitsounds(), at_ms, 0.5).map(|m| m.0)
}

fn has(composer: &Composer, at_ms: f64, lane: &SampleIdentity) -> bool {
    moment_at(composer, at_ms).is_some_and(|m| composer.hitsounds().moments()[m].has_hit(lane))
}

/// Moves `keys` in the drum rows as one step called `label`.
fn move_hits(composer: &mut Composer, file: &OsuFile, groups: &DrumRowGroups, label: &str, keys: &[HitKey], ms: f64, rows: i32) {
    let mut stroke = None;
    let ctx = DrumGroupContext::new(groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer, file, ctx, move_stroke: &mut stroke };
    target.begin(label);
    target.move_by(keys, ms, rows);
    target.commit();
}

#[test]
fn group_context_maps_visible_rows_to_coords_and_translates_grid_pointer() {
    let (composer, _file, groups) = grouped_fixture();
    // Only snare + kick rows visible, snare first: coord 0 = snare group, coord 1 = kick group.
    let ctx = DrumGroupContext::new(&groups, &composer.lanes, Some(&[2, 0, 1]));
    assert_eq!(ctx.coord_lanes, vec![vec![snare()], vec![kick_a(), kick_b()]]);
    assert_eq!(ctx.all_group_lanes.len(), 3);
    assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 0)).row, 1);
    assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 1)).row, 1);
    assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 2)).row, 0);
    // Hidden group and negative rows map to "no row".
    assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, 3)).row, -1);
    assert_eq!(ctx.translate_pointer(PointerInput::at(0.0, -1)).row, -1);
    // Value-lane input passes through untouched.
    let mut value = PointerInput::at(0.0, 7);
    value.surface = PointerSurface::ValueLane;
    assert_eq!(ctx.translate_pointer(value).row, 7);

    // No (or empty) visible rows: every group, in group order.
    let all = DrumGroupContext::new(&groups, &composer.lanes, Some(&[]));
    assert_eq!(all.coord_lanes.len(), 3);
    assert_eq!(all.coord_lanes[0], vec![kick_a(), kick_b()]);
}

#[test]
fn insert_hit_test_and_grouped_delete_with_undo_redo() {
    let (mut composer, file, groups) = grouped_fixture();
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

    target.begin("Insert");
    let key = target.insert(SongTime::from_ms(1000.0), 0).expect("inserted on kick group");
    target.commit();
    assert_eq!(key.lane, kick_a(), "new grouped hit lands on the primary member");
    assert_eq!(target.composer.audition_requests, vec![kick_a()]);
    // A second insert within 5 ms returns the occupied member instead of stacking.
    let again = target.insert(SongTime::from_ms(1003.0), 0).unwrap();
    assert_eq!(again, key);
    assert!(target.insert(SongTime::from_ms(1000.0), 9).is_none());
    assert!(target.insert(SongTime::from_ms(1000.0), -1).is_none());

    assert_eq!(target.hit_test(&PointerInput::at(1008.0, 0)), Some(key.clone()));
    assert_eq!(target.hit_test(&PointerInput::at(1020.0, 0)), None);
    assert_eq!(target.hit_test(&PointerInput::at(1000.0, 1)), None);
    assert_eq!(target.hit_test(&PointerInput::at(1000.0, -1)), None);
    assert_eq!(target.item_time(&key).ms(), 1000.0);

    // A sibling member on the same moment is removed together with the clicked one.
    let m = moment_at(target.composer, 1000.0).expect("inserted moment exists");
    assert_eq!(m, key.moment);
    // `update_external` also rewrites undo snapshots, so add through a normal undo step.
    target.composer.apply("Add sibling", |h| h.add_hit(MomentId(m), kick_b()));
    target.composer.selected.replace([key.clone()]);
    target.begin("Delete");
    target.delete(&[key.clone(), HitKey { moment: 99, lane: kick_a() }]);
    target.commit();
    assert!(!has(target.composer, 1000.0, &kick_a()) && !has(target.composer, 1000.0, &kick_b()));
    assert!(target.composer.selected.is_empty());
    // Deleting nothing removable is a no-op (no transaction needed).
    target.delete(std::slice::from_ref(&key));

    composer.undo();
    assert!(has(&composer, 1000.0, &kick_a()) && has(&composer, 1000.0, &kick_b()));
    composer.redo();
    assert!(!has(&composer, 1000.0, &kick_a()));
}

#[test]
fn delete_keeps_protected_hitnormals() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = seed(&mut composer, 500.0, &[normal(), snare()], 80);
    composer.protect_normals = true;
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
    target.begin("Delete");
    target.delete(&[
        HitKey { moment: m, lane: normal() },
        HitKey { moment: m, lane: snare() },
        // An ungrouped lane falls back to itself.
        HitKey { moment: m, lane: SampleIdentity::File("loose.wav".into()) },
    ]);
    target.commit();
    assert!(has(&composer, 500.0, &normal()), "protected hitnormal survives");
    assert!(!has(&composer, 500.0, &snare()));
}

#[test]
fn in_range_filters_by_group_coords_and_time_window() {
    let (mut composer, file, groups) = grouped_fixture();
    seed(&mut composer, 1000.0, &[kick_b(), snare()], 100);
    seed(&mut composer, 2000.0, &[normal()], 100);
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
    let lanes = |keys: Vec<HitKey>| keys.into_iter().map(|k| k.lane).collect::<HashSet<_>>();
    let (t0, t1) = (SongTime::from_ms(0.0), SongTime::from_ms(3000.0));
    assert_eq!(target.in_range(t0, t1, i32::MIN, i32::MAX).len(), 3);
    assert_eq!(lanes(target.in_range(t1, t0, 0, 0)), HashSet::from([kick_b()]));
    assert_eq!(lanes(target.in_range(t0, t1, -3, 1)), HashSet::from([kick_b(), snare()]));
    assert_eq!(lanes(target.in_range(SongTime::from_ms(1500.0), t1, 0, 9)), HashSet::from([normal()]));
    assert!(target.in_range(t0, t1, 5, 9).is_empty());
    assert!(target.in_range(t0, t1, 0, -1).is_empty());
}

#[test]
fn move_by_accumulates_stroke_switches_group_and_merges_into_existing_hit() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = seed(&mut composer, 1000.0, &[kick_b()], 70);
    seed(&mut composer, 1500.0, &[snare()], 100);
    let key = HitKey { moment: m, lane: kick_b() };
    composer.selected.replace([key.clone()]);
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };

    target.begin("Move");
    target.move_by(std::slice::from_ref(&key), 250.0, 0);
    // Same row: the preferred member lane and the hit's own volume are kept.
    assert!(has(target.composer, 1250.0, &kick_b()));
    let moved = moment_at(target.composer, 1250.0).unwrap();
    assert_eq!(target.composer.hitsounds().moments()[moved].hit_volume(&kick_b()), 70);
    assert!(target.move_stroke.is_some());
    assert!(target.composer.audition_requests.is_empty());

    // The second step adds to the stroke: +500 ms, one group down onto the snare at 1500.
    target.move_by(std::slice::from_ref(&key), 250.0, 1);
    target.commit();
    assert!(target.move_stroke.is_none());
    assert!(!has(target.composer, 1250.0, &kick_b()) && !has(target.composer, 1000.0, &kick_b()));
    let snare_m = moment_at(target.composer, 1500.0).unwrap();
    assert!(target.composer.selected.contains(&HitKey { moment: snare_m, lane: snare() }));
    assert_eq!(target.composer.audition_requests, vec![snare()]);

    composer.undo();
    assert!(has(&composer, 1000.0, &kick_b()));
}

/// R-B3-HIDDEN-HITS fix round 4 item 2: a Drums-view nudge in default mode keeps a hit on a
/// lane outside the default skin (here a map file) with its volume.
#[test]
fn default_mode_nudge_keeps_a_file_lane_hit() {
    let (mut composer, file, groups) = grouped_fixture();
    composer.default_hitsound_mode = true;
    let m = seed(&mut composer, 1000.0, &[kick_b()], 70);
    let key = HitKey { moment: m, lane: kick_b() };
    composer.selected.replace([key.clone()]);

    move_hits(&mut composer, &file, &groups, "Nudge", &[key], 250.0, 0);
    assert!(has(&composer, 1250.0, &kick_b()), "the nudged file-lane hit still exists");
    let moved = moment_at(&composer, 1250.0).unwrap();
    assert_eq!(composer.hitsounds().moments()[moved].hit_volume(&kick_b()), 70, "it keeps its volume");
    assert_eq!(composer.selected.items().len(), 1, "it stays selected");
}

/// Fix round 5 item 2: a file hit (primary, volume 30) dragged with a skin hit (volume 60) in
/// default mode: each keeps its own volume (the skin hit is placed first).
#[test]
fn default_mode_drag_of_a_file_hit_and_a_skin_hit_keeps_both_volumes() {
    let (mut composer, file, groups) = grouped_fixture();
    composer.default_hitsound_mode = true;
    let m = composer.hitsounds().moments().len();
    composer.history.update_external(|h| {
        let id = h.add_moment(SongTime::from_ms(1000.0), 30);
        h.add_hit_with_volume(id, kick_b(), 30);
        h.add_hit_with_volume(id, normal(), 60);
    });
    let keys = [HitKey { moment: m, lane: kick_b() }, HitKey { moment: m, lane: normal() }];
    composer.selected.replace(keys.clone());

    move_hits(&mut composer, &file, &groups, "Move", &keys, 250.0, 0);
    let moved = moment_at(&composer, 1250.0).expect("the hits moved");
    let at = &composer.hitsounds().moments()[moved];
    assert_eq!(at.hit_volume(&normal()), 60, "the skin hit keeps its volume");
    assert_eq!(at.hit_volume(&kick_b()), 30, "the file hit keeps its volume");
    assert_eq!(composer.selected.primary(), Some(&HitKey { moment: moved, lane: kick_b() }), "the primary stays first");
}

/// R-B3-HIDDEN-HITS-FOLLOWUP item 2: kick_a (70) and kick_b (40) on one beat, dragged one row
/// down onto the snare group, become one snare hit with the first hit's volume.
#[test]
fn move_of_two_kicks_onto_the_snare_group_merges_into_one_snare_hit() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = composer.hitsounds().moments().len();
    composer.history.update_external(|h| {
        let id = h.add_moment(SongTime::from_ms(1000.0), 70);
        h.add_hit_with_volume(id, kick_a(), 70);
        h.add_hit_with_volume(id, kick_b(), 40);
    });
    let keys = [HitKey { moment: m, lane: kick_a() }, HitKey { moment: m, lane: kick_b() }];
    composer.selected.replace(keys.clone());

    move_hits(&mut composer, &file, &groups, "Move", &keys, 0.0, 1);
    let at = moment_at(&composer, 1000.0).expect("the moment stays");
    let moment = &composer.hitsounds().moments()[at];
    assert_eq!(moment.hits().cloned().collect::<Vec<_>>(), vec![snare()], "one snare hit, no kicks");
    assert_eq!(moment.hit_volume(&snare()), 70, "the snare hit has the first hit's volume");
    let one = HitKey { moment: at, lane: snare() };
    assert_eq!(composer.selected.snapshot(), (vec![one.clone()], Some(one)), "one selected key");
}

/// Item 2: a clamp of several hits at 0 ms. The primary snare merges into an unselected snare
/// at 0 ms, kick_b merges into kick_a; the selection keeps its order (primary first).
#[test]
fn move_clamp_of_several_hits_at_zero_merges_and_keeps_the_selection_order() {
    let (mut composer, file, groups) = grouped_fixture();
    seed(&mut composer, 0.0, &[snare()], 50);
    let s = seed(&mut composer, 300.0, &[snare()], 90);
    let a = seed(&mut composer, 100.0, &[kick_a()], 70);
    let b = seed(&mut composer, 200.0, &[kick_b()], 40);
    let keys = [HitKey { moment: s, lane: snare() }, HitKey { moment: a, lane: kick_a() }, HitKey { moment: b, lane: kick_b() }];
    composer.selected.replace(keys.clone());

    move_hits(&mut composer, &file, &groups, "Move", &keys, -400.0, 0);
    let zero = moment_at(&composer, 0.0).expect("the 0 ms moment");
    let moment = &composer.hitsounds().moments()[zero];
    assert_eq!(moment.hits().count(), 2, "one snare and one kick at 0 ms");
    assert_eq!(moment.hit_volume(&snare()), 50, "the unselected snare at 0 ms keeps its volume");
    assert_eq!(moment.hit_volume(&kick_a()), 70, "kick_b merged into kick_a, which keeps the first volume");
    assert!(!has(&composer, 100.0, &kick_a()) && !has(&composer, 200.0, &kick_b()) && !has(&composer, 300.0, &snare()));
    assert_eq!(
        composer.selected.snapshot(),
        (vec![HitKey { moment: zero, lane: snare() }, HitKey { moment: zero, lane: kick_a() }], Some(HitKey { moment: zero, lane: snare() })),
        "the merged primary stays first, the placed kick follows"
    );
}

#[test]
fn move_items_restores_selection_and_moves_clamp_at_zero() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = seed(&mut composer, 100.0, &[snare()], 90);
    let key = HitKey { moment: m, lane: snare() };
    composer.selected.replace([key.clone()]);
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
    target.begin("Move");
    let moved = target.move_items(std::slice::from_ref(&key), -400.0, -5);
    target.commit();
    assert_eq!(moved.len(), 1);
    // Rows clamp to coord 0 (kick group) and time clamps to 0 ms.
    assert_eq!(moved[0].lane, kick_a());
    assert_eq!(target.item_time(&moved[0]).ms(), 0.0);
    assert_eq!(target.composer.selected.items().iter().cloned().collect::<Vec<_>>(), vec![key.clone()]);

    // Nothing to move: empty items and stale keys leave no stroke.
    target.move_by(&[], 10.0, 0);
    target.move_by(&[HitKey { moment: m, lane: kick_b() }], 10.0, 0);
    assert!(target.move_stroke.is_none());
    target.reset_move_anchor();
    assert!(target.move_stroke.is_none());
}

#[test]
fn toggle_listen_mute_covers_co_timed_group_members() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = seed(&mut composer, 1000.0, &[kick_a(), kick_b()], 100);
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
    let key = HitKey { moment: m, lane: kick_a() };
    target.toggle_listen_mute(&key);
    assert_eq!(target.composer.listen_muted.len(), 2);
    assert_eq!(target.composer.listen_version, 1);
    target.toggle_listen_mute(&key);
    assert!(target.composer.listen_muted.is_empty());
    // A key on a missing moment mutes just itself.
    let stale = HitKey { moment: 42, lane: SampleIdentity::File("loose.wav".into()) };
    target.toggle_listen_mute(&stale);
    assert_eq!(target.composer.listen_muted, vec![stale]);
}

#[test]
fn delegated_tool_target_calls_reach_the_composer() {
    let (mut composer, file, groups) = grouped_fixture();
    let m = seed(&mut composer, 1000.0, &[snare()], 60);
    let mut stroke = None;
    let ctx = DrumGroupContext::new(&groups, &composer.lanes.clone(), None);
    let mut target = DrumRowTarget { composer: &mut composer, file: &file, ctx, move_stroke: &mut stroke };
    let key = HitKey { moment: m, lane: snare() };
    assert_eq!(target.snap(SongTime::from_ms(1010.0)).ms(), 1000.0);
    assert!(!target.snap_steps(SongTime::from_ms(0.0), SongTime::from_ms(500.0)).is_empty());
    assert_eq!(target.insert_value(), 100);
    target.selection().replace([key.clone()]);
    assert!(target.composer.selected.contains(&key));

    target.begin("Volume");
    target.set_hit_values(&[(key.clone(), 40)]);
    target.set_values(&[(key.clone(), 40)]);
    target.commit();
    assert_eq!(target.composer.hitsounds().moments()[m].hit_volume(&snare()), 40);
    target.begin("Abandoned");
    target.cancel();
    assert!(!target.composer.history.is_transaction_open());

    target.open_tool_picker(&PointerInput::at(0.0, 0));
    assert!(target.composer.picker_requested);
}

#[test]
fn paint_hits_on_group_skips_occupied_steps_in_one_undo_step() {
    let (mut composer, file, _groups) = grouped_fixture();
    seed(&mut composer, 1000.0, &[kick_b()], 100);
    let steps = composer.paint_stroke_steps(1000.0, 1500.0).len();
    assert!(steps > 1);
    let placed = paint_hits_on_group(&mut composer, &file, &merged(&[0, 1]), 1000.0, 1500.0);
    assert_eq!(placed, steps - 1, "the occupied 1000 ms step is skipped");
    assert!(has(&composer, 1500.0, &kick_a()));
    assert!(!has(&composer, 1000.0, &kick_a()));
    assert_eq!(composer.audition_requests, vec![kick_a()]);
    // Repainting the same span places nothing; empty members place nothing.
    assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[0, 1]), 1000.0, 1500.0), 0);
    assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[99]), 1000.0, 1500.0), 0);
    assert_eq!(paint_hits_on_group(&mut composer, &file, &merged(&[0]), f64::NAN, 1500.0), 0);

    composer.undo();
    assert!(!has(&composer, 1500.0, &kick_a()));
    assert!(has(&composer, 1000.0, &kick_b()));
}

#[test]
fn toggle_step_hit_group_adds_snapped_hit_then_removes_it() {
    let (mut composer, file, _groups) = grouped_fixture();
    assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1010.0));
    assert!(has(&composer, 1000.0, &kick_a()), "grid snap moves the step onto 1000 ms");
    assert_eq!(composer.audition_requests, vec![kick_a()]);
    assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1002.0));
    assert!(!has(&composer, 1000.0, &kick_a()));

    composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
    assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[2]), 1010.0));
    assert!(has(&composer, 1010.0, &snare()), "object snap keeps the raw time");

    assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[0]), f64::NAN));
    assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[0]), -1.0));
    assert!(!toggle_step_hit_group(&mut composer, &file, &merged(&[99]), 100.0));

    composer.undo();
    assert!(!has(&composer, 1010.0, &snare()));
    composer.undo();
    assert!(has(&composer, 1000.0, &kick_a()));
}

#[test]
fn toggle_step_hit_group_in_objects_snap_lands_on_the_closest_object() {
    // Snap mode Objects: a drum step lands only on a hit object (owner, 2026-12-12).
    let osu = "osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    let (hits, file) = decompile_fixture(osu, &[]);
    let mut composer = Composer::new(hits);
    composer.lanes = vec![kick_a(), kick_b(), snare(), normal()];
    composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
    assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[2]), 1130.0));
    assert!(has(&composer, 1000.0, &snare()), "the step snaps to the object at 1000 ms");
    assert!(!has(&composer, 1130.0, &snare()), "no hit at the raw click time");
    assert!(toggle_step_hit_group(&mut composer, &file, &merged(&[0, 1]), 1800.0));
    assert!(has(&composer, 2000.0, &kick_a()) || has(&composer, 2000.0, &kick_b()), "a grouped step snaps to the object at 2000 ms");
}

#[test]
fn select_across_drum_groups_steps_to_the_nearest_next_group() {
    let (mut composer, _file, groups) = grouped_fixture();
    let m = seed(&mut composer, 1000.0, &[kick_a()], 100);
    let s = seed(&mut composer, 1010.0, &[snare()], 100);
    let rows = [0, 1, 2, 3];
    // Nothing selected: nothing happens.
    select_across_drum_groups(&mut composer, &rows, &groups, 1, 50.0);
    assert!(composer.selected.is_empty());

    composer.selected.replace([HitKey { moment: m, lane: kick_a() }]);
    select_across_drum_groups(&mut composer, &rows, &groups, 1, 50.0);
    assert!(composer.selected.contains(&HitKey { moment: s, lane: snare() }));
    assert_eq!(composer.selected.len(), 2);
    // Out of reach: the selection stays.
    composer.selected.replace([HitKey { moment: m, lane: kick_a() }]);
    select_across_drum_groups(&mut composer, &rows, &groups, 1, 5.0);
    assert_eq!(composer.selected.len(), 1);

    // An anchor outside every group falls back to plain lane stepping.
    let loose = DrumRowGroups { groups: vec![vec![2]], group_of_lane: HashMap::from([(2, 0)]), ..Default::default() };
    select_across_drum_groups(&mut composer, &rows, &loose, 1, 50.0);
    // Anchor group not among the given rows: nothing happens.
    let before = composer.selected.len();
    select_across_drum_groups(&mut composer, &[2, 3], &groups, 1, 50.0);
    assert_eq!(composer.selected.len(), before);
}
