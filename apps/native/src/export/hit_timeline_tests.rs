use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SongTime, Sound};
use dawsu_hitsounding::{Place, ProblemKind};
use egui_kittest::Harness;

fn lane(sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(sound), index: CustomIndex::new(5) }
}

fn moment(ms: f64, lanes: &[Hitsound], outcome: MomentOutcome) -> MomentReport {
    MomentReport { source_time: SongTime::from_ms(ms), lanes: lanes.iter().copied().map(lane).collect(), outcome }
}

fn copied() -> MomentOutcome {
    MomentOutcome::Matched { target_time: SongTime::from_ms(0.0), target_place: Place::NoObject, distance_ms: 0.0 }
}

fn no_room() -> MomentOutcome {
    MomentOutcome::DoesNotFit { target_time: SongTime::from_ms(0.0), target_place: Place::NoObject, reason: ProblemKind::NeedsGreenLine }
}

/// One line with marks at these times.
fn line(marks: &[(f64, Fate)]) -> Line {
    Line { name: "Snare".into(), marks: marks.iter().map(|&(ms, fate)| Mark { ms, fate, why: None }).collect() }
}

/// `lines` lines over a song part from 1 to 9 seconds.
fn timeline(lines: usize) -> HitTimeline {
    let lines = (0..lines).map(|_| line(&[(1000.0, Fate::Copied), (9000.0, Fate::Copied)])).collect();
    HitTimeline { lines, first_ms: 1000.0, last_ms: 9000.0 }
}

const SONG: f64 = 60_000.0;

fn preset(osu: bool) -> [WheelAction; 5] {
    WheelKeys::ALL.map(|keys| crate::status::preset_wheel(osu, keys))
}

/// A view 600 px wide with all hits of `timeline` in it.
fn fitted(timeline: &HitTimeline) -> (Look, Reach) {
    let reach = Reach::of(timeline, SONG);
    let mut look = Look { width: 600.0, ..Look::default() };
    look.fit(timeline, reach);
    (look, reach)
}

/// The lines are those of the main timeline, in its order and with its names. A sound without a
/// line there comes last. A moment without a sound has no mark.
#[test]
fn lines_follow_the_main_timeline() {
    let sounds = Sounds(HashMap::from([(lane(Hitsound::Clap), (0, "Snare".into())), (lane(Hitsound::Normal), (1, "Kick".into()))]));
    let moments = [
        moment(3000.0, &[Hitsound::Normal, Hitsound::Finish], copied()),
        moment(1000.0, &[Hitsound::Normal, Hitsound::Clap], no_room()),
        moment(500.0, &[], copied()),
        moment(4000.0, &[Hitsound::Clap], MomentOutcome::NoTarget),
    ];
    let timeline = HitTimeline::of(&moments, &[], &sounds, super::super::words::why);
    let lines: Vec<_> =
        timeline.lines.iter().map(|line| (line.name.as_str(), line.marks.iter().map(|mark| (mark.ms, mark.fate)).collect::<Vec<_>>())).collect();
    let finish = dawsu_application::lane_name(&lane(Hitsound::Finish));
    assert_eq!(
        lines,
        [
            ("Snare", vec![(1000.0, Fate::DoesNotFit), (4000.0, Fate::NoObject)]),
            ("Kick", vec![(1000.0, Fate::DoesNotFit), (3000.0, Fate::Copied)]),
            (finish.as_str(), vec![(3000.0, Fate::Copied)]),
        ]
    );
    assert_eq!((timeline.first_ms, timeline.last_ms), (1000.0, 4000.0));
    assert_eq!(timeline.lines[1].marks[1].why, None);
    assert_eq!(timeline.lines[0].marks[1].why.as_deref(), Some("This difficulty has no objects."));
    assert!(timeline.has(Fate::DoesNotFit) && HitTimeline::of(&[], &[], &sounds, |_| String::new()).is_empty());
}

#[test]
fn many_lines_get_thinner() {
    assert_eq!([1, 7, 10, 40].map(|lines| timeline(lines).line_height()), [LINE_MAX, 30.0, 21.0, LINE_MIN]);
}

/// Marks that meet are one, and the one that does not fit shows.
#[test]
fn marks_that_meet_are_drawn_once() {
    let line = line(&[(0.0, Fate::Copied), (100.0, Fate::DoesNotFit), (150.0, Fate::Copied), (1000.0, Fate::NoObject), (99_000.0, Fate::Copied)]);
    let look = Look { start_ms: 0.0, ms_per_px: 100.0, width: 600.0, follows: false };
    let shown: Vec<_> = line.in_view(&look).into_iter().map(|(x, mark)| (x, mark.fate)).collect();
    assert_eq!(shown, [(0.0, Fate::DoesNotFit), (10.0, Fate::NoObject)]);
}

#[test]
fn the_pointer_finds_the_mark_that_does_not_fit_first() {
    let timeline = HitTimeline { lines: vec![line(&[(1000.0, Fate::Copied), (1060.0, Fate::DoesNotFit)]), line(&[])], first_ms: 1000.0, last_ms: 1060.0 };
    let look = Look { start_ms: 0.0, ms_per_px: 10.0, width: 600.0, follows: false };
    let time = Rect::from_min_size(pos2(200.0, 50.0), vec2(600.0, 200.0));
    let at =
        |x: f32, line: usize| mark_at(&timeline, &look, time, pos2(200.0 + x, line_y(time, timeline.line_height(), line))).map(|(line, mark)| (line, mark.ms));
    assert_eq!(at(101.0, 0), Some((0, 1060.0)));
    assert_eq!(at(95.0, 0), Some((0, 1000.0)));
    assert_eq!((at(130.0, 0), at(100.0, 1), at(100.0, 2)), (None, None, None));
    assert!(mark_at(&timeline, &look, time, pos2(300.0, 60.0)).is_none(), "the ruler has no marks");
}

#[test]
fn the_first_view_shows_all_hits_with_some_room() {
    let (look, _) = fitted(&timeline(1));
    assert_eq!((look.start_ms, look.end_ms()), (500.0, 9500.0));
}

#[test]
fn zoom_keeps_the_time_under_the_pointer() {
    let (mut look, reach) = fitted(&timeline(1));
    let at = look.ms_of(150.0);
    look.zoom(150.0, 0.5, reach);
    assert_eq!((look.ms_per_px, look.ms_of(150.0)), (7.5, at));
    look.zoom(150.0, 1e-9, reach);
    assert_eq!(look.ms_per_px, CLOSEST);
    look.zoom(150.0, 1e9, reach);
    assert_eq!((look.start_ms, look.end_ms().round()), (0.0, SONG), "at most the whole song");
}

/// Hits before and after the song can be reached too.
#[test]
fn the_view_stays_in_the_song() {
    let early = HitTimeline { lines: vec![line(&[(-2000.0, Fate::NoObject), (70_000.0, Fate::Copied)])], first_ms: -2000.0, last_ms: 70_000.0 };
    let (mut look, reach) = fitted(&early);
    assert!(reach.from < -2000.0 && reach.to > 70_000.0);
    look.zoom(300.0, 0.1, reach);
    look.start_ms = -1e9;
    look.keep_inside(reach);
    assert_eq!(look.start_ms, reach.from);
    look.start_ms = 1e9;
    look.keep_inside(reach);
    assert!((look.end_ms() - reach.to).abs() < 1e-6);
}

/// While the song plays the view turns the page. It stops after the mapper moves the view, and
/// goes on once the playhead is in view again.
#[test]
fn a_playing_song_takes_the_view_along() {
    let (mut look, reach) = fitted(&timeline(1));
    look.zoom(0.0, 0.1, reach);
    let at = |playhead_ms: f64, playing: bool| Playing { playhead_ms, playing, duration_ms: SONG, wheel: preset(false) };
    let start = look.start_ms;
    look.turn_page(at(start + 10.0, true), false, reach);
    look.turn_page(at(look.end_ms() + 5.0, false), false, reach);
    assert_eq!(look.start_ms, start, "a stopped song moves nothing");
    let left = look.end_ms() + 5.0;
    look.turn_page(at(left, true), false, reach);
    assert!(look.start_ms > start && (look.start_ms..look.end_ms()).contains(&left));

    look.start_ms = 0.0;
    look.turn_page(at(left + 10.0, true), true, reach);
    look.turn_page(at(left + 20.0, true), false, reach);
    assert_eq!(look.start_ms, 0.0, "the mapper moved it away");
    look.follow();
    look.turn_page(at(left + 30.0, true), false, reach);
    assert!(look.start_ms > start, "Listen goes to the playhead");
}

#[test]
fn ruler_labels_have_room_and_show_what_the_zoom_needs() {
    for ms_per_px in [CLOSEST, 1.0, 15.0, 400.0, 5000.0] {
        assert!(label_step(ms_per_px) / ms_per_px >= LABEL_PX, "{ms_per_px}");
    }
    assert_eq!((ruler_text(61_250.0, 250.0).as_str(), ruler_text(61_000.0, 1000.0).as_str()), ("1:01.250", "1:01"));
}

struct Shown {
    timeline: HitTimeline,
    look: Look,
    wheel: [WheelAction; 5],
    asked: Vec<Asked>,
}

fn shown(wheel: [WheelAction; 5]) -> Harness<'static, Shown> {
    in_a_window(Shown { timeline: timeline(3), look: Look::default(), wheel, asked: Vec::new() })
}

fn in_a_window(state: Shown) -> Harness<'static, Shown> {
    let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
    let mut harness = Harness::builder().with_size(vec2(760.0, 300.0)).with_context_setup(theme).build_ui_state(
        |ui, state: &mut Shown| {
            let at = Playing { playhead_ms: 0.0, playing: false, duration_ms: SONG, wheel: state.wheel };
            state.asked.extend(draw(ui, "Hard", &state.timeline, &mut state.look, at));
        },
        state,
    );
    harness.run();
    harness
}

fn wheel_at(harness: &mut Harness<'_, Shown>, delta: egui::Vec2, modifiers: egui::Modifiers) {
    use egui_kittest::kittest::Queryable;
    let center = harness.get_by_label("Hits in Hard").rect().center();
    harness.hover_at(center);
    harness.event_modifiers(
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel },
        modifiers,
    );
    harness.run();
}

/// The gestures of the main timeline, for both key presets.
#[test]
fn the_wheel_zooms_and_moves_as_in_the_main_timeline() {
    use egui::Modifiers;
    let up = vec2(0.0, 1.0);
    let mut daw = shown(preset(false));
    let first = daw.state().look;
    wheel_at(&mut daw, up, Modifiers::CTRL);
    let zoomed = daw.state().look;
    assert!(zoomed.ms_per_px < first.ms_per_px, "Ctrl+wheel zooms in");
    wheel_at(&mut daw, -up, Modifiers::SHIFT);
    let moved = daw.state().look;
    assert!(moved.start_ms > zoomed.start_ms && moved.ms_per_px == zoomed.ms_per_px, "Shift+wheel moves");
    wheel_at(&mut daw, vec2(1.0, 0.0), Modifiers::NONE);
    assert!(daw.state().look.start_ms < moved.start_ms, "so does a sideways wheel");
    let look = daw.state().look;
    wheel_at(&mut daw, up, Modifiers::NONE);
    assert_eq!((daw.state().look, daw.state().asked.len()), (look, 0), "a plain wheel scrolls the list");

    let mut osu = shown(preset(true));
    wheel_at(&mut osu, up, Modifiers::ALT);
    assert!(osu.state().look.ms_per_px < first.ms_per_px, "Alt+wheel zooms in");
    wheel_at(&mut osu, up, Modifiers::NONE);
    wheel_at(&mut osu, -up, Modifiers::NONE);
    assert_eq!(osu.state().asked, [Asked::Command("seekBack"), Asked::Command("seekForward")]);

    // A mapper's own choice in the settings counts here too.
    let mut own = preset(false);
    own[WheelKeys::None as usize] = WheelAction::Zoom;
    let mut own = shown(own);
    wheel_at(&mut own, up, Modifiers::NONE);
    assert!(own.state().look.ms_per_px < first.ms_per_px);
}

/// How long a frame takes with 5,000 hits on 8 lines. Run it by hand on a quiet computer:
/// `cargo test --release -p dawsu-native export_hit_timeline_frame_time -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn export_hit_timeline_frame_time() {
    let fates = [Fate::Copied, Fate::Copied, Fate::Copied, Fate::DoesNotFit, Fate::NoObject];
    let lines: Vec<Line> = (0..8).map(|l| line(&(l..5000).step_by(8).map(|i| (i as f64 * 60.0, fates[i % 5])).collect::<Vec<_>>())).collect();
    let state = Shown { timeline: HitTimeline { lines, first_ms: 0.0, last_ms: 300_000.0 }, look: Look::default(), wheel: preset(false), asked: Vec::new() };
    let mut harness = in_a_window(state);
    for zoom in [1.0, 0.1] {
        let reach = Reach::of(&harness.state().timeline, SONG);
        harness.state_mut().look.zoom(0.0, zoom, reach);
        let mut times: Vec<_> = (0..200)
            .map(|_| {
                let start = std::time::Instant::now();
                harness.step();
                start.elapsed()
            })
            .collect();
        times.sort();
        println!("5,000 hits, zoom {zoom}: median {:?}, 95% {:?}", times[100], times[190]);
    }
}

/// A click on a mark goes to its time, a click beside the marks to the time there.
#[test]
fn a_click_goes_to_the_time() {
    use egui_kittest::kittest::Queryable;
    let mut harness = shown(preset(false));
    let area = harness.get_by_label("Hits in Hard").rect();
    let look = harness.state().look;
    let y = line_y(area, LINE_MAX, 1);
    let click = |harness: &mut Harness<'_, Shown>, x: f32| {
        harness.hover_at(pos2(area.left() + x, y));
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: pos2(area.left() + x, y),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        harness.state_mut().asked.pop()
    };
    assert_eq!(click(&mut harness, look.x_of(9000.0) - 3.0), Some(Asked::Seek(9000.0)));
    let Some(Asked::Seek(ms)) = click(&mut harness, look.x_of(5000.0)) else { panic!("no time") };
    assert!((ms - 5000.0).abs() < look.ms_per_px, "{ms}");
}
