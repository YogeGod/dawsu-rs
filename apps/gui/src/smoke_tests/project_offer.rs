use super::*;

const CREATE: &str = "Create project…";
const SKIP: &str = "Continue without project";

fn open_and_check(h: &mut Harness<'_, Native>, path: PathBuf) {
    open_copied_map_to_overview(h, path);
    step_until(h, project_file::WAIT, |n| !n.start.checking_project_offer());
    h.run_steps(2);
}

fn interactive(scratch: &Scratch) -> Harness<'static, Native> {
    let app = Application::headless_persistent(scratch.path("data"));
    interactive_with(app)
}

fn interactive_with(app: Application) -> Harness<'static, Native> {
    let mut h = build_harness_for(app, DEFAULT_SIZE);
    let native = h.state_mut();
    native.start.enable_project_offers(&native.app);
    h
}

#[test]
fn offer_once_across_difficulties_and_restart() {
    let scratch = Scratch::new("offer-once");
    let (a, b) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, a.clone());
    h.get_by_label(CREATE);
    h.get_by_label(SKIP).click();
    h.run_steps(3);
    assert!(h.state().app.project_file().is_none());
    assert!(h.query_by_label(SKIP).is_none());
    open_and_check(&mut h, b.clone());
    assert!(h.query_by_label(SKIP).is_none());
    drop(h);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, a);
    assert!(h.query_by_label(SKIP).is_none());
}

#[test]
fn once_per_mapset_even_after_the_folder_leaves_recent() {
    let scratch = Scratch::new("offer-clear-recent");
    let (a, b) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, a);
    h.get_by_label(SKIP).click();
    h.run_steps(3);
    h.state_mut().app.update_preferences(|prefs| prefs.recent.clear());
    h.state_mut().app.save_preferences();
    drop(h);
    let mut h = interactive(&scratch);
    assert!(h.state().app.preferences().recent.is_empty());
    open_and_check(&mut h, b);
    assert!(h.query_by_label(SKIP).is_none());
}

#[test]
fn quitting_immediately_finishes_marking_all_recent_folders() {
    let scratch = Scratch::new("offer-startup-exit");
    let mut app = Application::headless_persistent(scratch.path("data"));
    app.update_preferences(|p| p.recent = (0..20).map(|i| scratch.path(&format!("mapset-{i}/Hard.osu"))).collect());
    let mut start = crate::start::Start::default();
    start.enable_project_offers(&app);
    drop(start);
    let markers = fs::read_dir(app.data_root().join("project-offers")).unwrap();
    assert_eq!(markers.count(), 20);
}

#[test]
fn existing_recent_mapsets_stay_known_after_upgrade_and_eviction() {
    let scratch = Scratch::new("offer-upgrade");
    let (a, b) = copy_synthetic_multi_diff(&scratch);
    let mut app = Application::headless_persistent(scratch.path("data"));
    app.update_preferences(|prefs| prefs.recent = vec![a.canonicalize().unwrap()]);
    let mut h = interactive_with(app);
    open_and_check(&mut h, a);
    assert!(h.query_by_label(SKIP).is_none());
    h.state_mut().app.update_preferences(|prefs| prefs.recent.clear());
    h.state_mut().app.save_preferences();
    drop(h);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, b);
    assert!(h.query_by_label(SKIP).is_none());
}

#[test]
fn create_uses_the_project_picker_and_does_not_offer_again_in_the_project() {
    let scratch = Scratch::new("offer-create");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, hard);
    let target = scratch.path("Journey.dawsuhs");
    crate::to_osu::PICK_FOR_TEST.with(|pick| *pick.borrow_mut() = Some(target.clone()));
    h.get_by_label(CREATE).click();
    h.run_steps(3);
    step_until(&mut h, project_file::WAIT, |n| n.app.project_file().is_some() && !n.app.is_busy());
    assert!(target.is_file());
    assert!(h.query_by_label(SKIP).is_none());
}

#[test]
fn escape_and_picker_cancel_leave_the_original_open() {
    let scratch = Scratch::new("offer-cancel");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, hard.clone());
    h.get_by_label(SKIP);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label(SKIP).is_none());
    assert!(h.state().app.project_file().is_none());

    let other = scratch.path("other");
    fs::create_dir(&other).unwrap();
    let map = other.join(hard.file_name().unwrap());
    fs::copy(hard, &map).unwrap();
    open_and_check(&mut h, map.clone());
    h.get_by_label(CREATE).click();
    h.run_steps(3);
    assert!(h.query_by_label(SKIP).is_none());
    assert!(h.state().app.project_file().is_none());
    assert_eq!(h.state().app.document().unwrap().path, map.canonicalize().unwrap());
}

#[test]
fn practice_never_offers_a_project() {
    let scratch = Scratch::new("offer-practice");
    let mut h = interactive(&scratch);
    h.state_mut().app.request_open_practice_mapset();
    step_until(&mut h, project_file::WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    h.run_steps(3);
    assert!(h.query_by_label(SKIP).is_none());
}

#[test]
fn first_launch_takes_priority() {
    let scratch = Scratch::new("offer-welcome");
    let (_, hard) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive_with(Application::headless_first_launch(scratch.path("data")));
    open_copied_map_to_overview(&mut h, hard);
    assert!(h.query_by_label(SKIP).is_none());
    h.get_by_label("Continue").click();
    step_until(&mut h, project_file::WAIT, |n| !n.start.checking_project_offer());
    h.run_steps(4);
    h.get_by_label(SKIP);
}

#[test]
fn project_offer_shows_which_button_has_keyboard_focus() {
    let scratch = Scratch::new("offer-keyboard");
    let (a, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = interactive(&scratch);
    open_and_check(&mut h, a);
    for label in [CREATE, SKIP] {
        h.get_by_label(label).focus();
        h.run_steps(3);
        let rect = h.get_by_label(label).rect();
        assert!(
            super::color_schemes::shapes(&h).any(|s| matches!(s,
                egui::Shape::Path(p) if p.stroke.width > 0.
                    && matches!(&p.stroke.color, egui::epaint::ColorMode::Solid(color) if *color == theme::palette().focus_text())
                    && egui::Rect::from_points(&p.points).contains_rect(rect)
            )),
            "focus border on {label}"
        );
        project_file::shoot(&mut h, if label == CREATE { "focus-create" } else { "focus-continue" });
    }
}
