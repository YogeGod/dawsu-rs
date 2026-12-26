use super::{Application, Document, PlatformRequest};
use dawsu_editor::commands::{CommandCatalog, CommandDefinition, CommandRegistry, areas};
use dawsu_editor::editing_commands as kernel;
use dawsu_editor::keys::{Key, KeyCombination as K, Mods};
use dawsu_editor::{tempo::SnapMode, tools::ToolKind};
use dawsu_foundation::SongTime;
use dawsu_hitsounding::Place;
use std::time::{Duration, Instant};

impl Application {
    /// The mode Group editing turns on in, for the toggle command and the Overview's Group switch:
    /// Relative never replaces another row's curve.
    pub const GROUP_EDITING_START: dawsu_hitsounding::volume_group::GroupMode = dawsu_hitsounding::volume_group::GroupMode::Relative;
}

fn can_edit(app: &Application) -> bool {
    app.document().is_some() && !app.jobs.busy && !app.is_stroke_open()
}

fn can_edit_selection(app: &Application) -> bool {
    can_edit(app) && app.document().is_some_and(|d| !d.composer.selected.is_empty())
}

fn select_across_lanes(app: &mut Application, direction: isize) -> Result<(), String> {
    if let Some((path, rows, span)) = app.editor_view.key_lane_view.take()
        && let Some(document) = app.doc_session.document.as_mut()
        && document.path == path
        && span.is_finite()
        && span > 0.0
    {
        if let Some(groups) = app.editor_view.drum_row_groups.as_ref() {
            crate::drum_editing::select_across_drum_groups(&mut document.composer, &rows, groups, direction, span / 2.0);
        } else {
            document.composer.select_across_lanes(&rows, direction, span / 2.0);
        }
    }
    Ok(())
}

fn move_selection_lanes(app: &mut Application, delta: i32) -> Result<(), String> {
    let visible_rows =
        app.editor_view.key_lane_view.take().and_then(|(path, rows, _)| app.doc_session.document.as_ref().is_some_and(|d| d.path == path).then_some(rows));
    if visible_rows.as_ref().is_some_and(Vec::is_empty) {
        return Ok(());
    }
    let d = app.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
    if let Some(groups) = app.editor_view.drum_row_groups.as_ref() {
        let items: Vec<_> = d.composer.selected.items().iter().cloned().collect();
        if items.is_empty() {
            return Ok(());
        }
        let mut ctx = crate::drum_editing::DrumGroupContext::new(groups, &d.composer.lanes, visible_rows.as_deref());
        ctx.defaults = app.editor_view.drum_inputs.as_ref().map(|(_, routes)| routes.defaults.clone());
        let mut target =
            crate::drum_editing::DrumRowTarget { composer: &mut d.composer, file: &d.file, ctx, move_stroke: &mut app.editor_view.drum_move_stroke };
        dawsu_editor::tools::ToolTarget::begin(&mut target, "Move hits between lanes");
        dawsu_editor::tools::ToolTarget::move_by(&mut target, &items, 0.0, delta);
        dawsu_editor::tools::ToolTarget::commit(&mut target);
    } else if let Some(rows) = visible_rows {
        d.composer.move_rows_in_view(&rows, delta);
    } else {
        d.composer.move_rows(delta);
    }
    Ok(())
}

fn selection_start(document: &Document) -> Option<f64> {
    let composer = &document.composer;
    let moments = composer.hitsounds().moments();
    composer
        .selected
        .items()
        .iter()
        .filter_map(|hit| {
            let moment = moments.get(hit.moment)?;
            moment.has_hit(&hit.lane).then(|| moment.time().ms())
        })
        .min_by(f64::total_cmp)
}

/// Sets L and R to the Range tool's range, or else to the span of the selected hits (one hit, or
/// hits at one moment, reach to the next grid line). Returns false, leaving them, with neither or
/// with nothing left to loop before the song's end.
fn locators_to_selection(app: &mut Application) -> bool {
    let Some(document) = app.document() else {
        return false;
    };
    let composer = &document.composer;
    let range = composer.range.map(|range| {
        let (a, b) = (range.from.ms(), range.to.ms());
        (a.min(b), a.max(b))
    });
    // The Range tool's range while that tool is in hand; otherwise the selected hits, and the
    // last range only when no hit is selected (a range is kept after switching tools).
    let span = if app.tool() == ToolKind::Range && range.is_some() {
        range
    } else {
        let moments = composer.hitsounds().moments();
        let times: Vec<f64> = composer
            .selected
            .items()
            .iter()
            .filter_map(|hit| {
                let moment = moments.get(hit.moment)?;
                moment.has_hit(&hit.lane).then(|| moment.time().ms())
            })
            .collect();
        let first = times.iter().copied().min_by(f64::total_cmp);
        let last = times.iter().copied().max_by(f64::total_cmp);
        first.zip(last).or(range)
    };
    let Some((left, mut right)) = span else {
        return false;
    };
    if right <= left {
        right = composer.tempo.grid_step(SongTime::from_ms(left), 1, composer.spacing).ms();
    }
    let duration = app.duration_ms();
    let (left, right) = (left.clamp(0.0, duration), right.clamp(0.0, duration));
    if right <= left {
        // At or past the song's end there is nothing to loop; leave L and R alone.
        return false;
    }
    app.editor_view.locator_left = left;
    app.editor_view.locator_right = right;
    app.cycle_changed();
    true
}

fn align_selection(app: &mut Application, direction: i32) -> Result<(), String> {
    let document = app.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
    let Some(start) = selection_start(document) else {
        return Ok(());
    };
    let composer = &mut document.composer;
    let moments = composer.hitsounds().moments();
    let target = if composer.snap_mode == SnapMode::Objects {
        let object_times = moments.iter().filter(|moment| moment.place() != Place::NoObject).map(|moment| moment.time().ms());
        if direction < 0 {
            object_times.filter(|&time| time < start).max_by(f64::total_cmp)
        } else {
            object_times.filter(|&time| time > start).min_by(f64::total_cmp)
        }
    } else {
        Some(composer.tempo.grid_step(SongTime::from_ms(start), direction, composer.spacing).ms())
    };
    if let Some(target) = target.filter(|&time| time != start) {
        // The first hit determines the shift. A nearby second object must not alter that shift.
        composer.move_selected(target - start, None, 0.0);
    }
    Ok(())
}

fn jump_to_endpoint(app: &mut Application, first: bool) -> Result<(), String> {
    let now = Instant::now();
    let previous = app.playback.last_endpoint_jump.replace((first, now));
    let boundary = if first { 0.0 } else { app.duration_ms() };
    if previous.is_some_and(|(direction, at)| direction == first && now.duration_since(at) <= Duration::from_millis(400)) {
        app.playback.last_endpoint_jump = None;
        app.seek(boundary);
        return Ok(());
    }

    let document = app.document().ok_or("Open a difficulty first")?;
    let times = document
        .composer
        .hitsounds()
        .moments()
        .iter()
        .filter(|moment| moment.place() != Place::NoObject || moment.hits().next().is_some())
        .map(|moment| moment.time().ms());
    let endpoint = if first { times.min_by(f64::total_cmp) } else { times.max_by(f64::total_cmp) };
    app.seek(endpoint.unwrap_or(boundary));
    Ok(())
}

fn request_edit(app: &mut Application, id: &'static str) -> Result<(), String> {
    app.editor_view.edit_dialog = Some(id);
    Ok(())
}

pub fn catalogue() -> CommandCatalog<Application> {
    let mut registry = CommandRegistry::<Application>::new();
    macro_rules! doc {
        ($definition:expr,$d:ident,$body:block) => {
            registry.bind(
                &$definition,
                areas::HS_HIT_EDITING,
                |app: &mut Application| {
                    let $d: &mut Document = app.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
                    $body;
                    Ok(())
                },
                Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
            );
        };
    }
    // A command on the application that cannot fail.
    macro_rules! act {
        ($definition:expr, $area:expr, |$app:ident| $body:expr, $can_run:expr) => {
            registry.bind(
                &$definition,
                $area,
                |$app| {
                    $body;
                    Ok(())
                },
                $can_run,
            );
        };
    }
    registry.bind(&kernel::undo(), areas::HS_HIT_EDITING, Application::undo_with_layout, Some(|app| app.doc_session.document.is_some() && !app.jobs.busy));
    registry.bind(&kernel::redo(), areas::HS_HIT_EDITING, Application::redo_with_layout, Some(|app| app.doc_session.document.is_some() && !app.jobs.busy));
    doc!(kernel::copy(), d, { d.composer.copy() });
    doc!(kernel::cut(), d, {
        d.composer.copy();
        d.composer.remove_selected()
    });
    doc!(kernel::delete(), d, { d.composer.remove_selected() });
    doc!(kernel::select_all(), d, { d.composer.select_all() });
    doc!(kernel::deselect(), d, {
        d.composer.selected.clear();
        d.composer.range = None;
    });
    registry.bind(
        &kernel::paste(),
        areas::HS_HIT_EDITING,
        |app| {
            let at = app.position_ms();
            if let Some(text) = app.doc_session.document.as_mut().and_then(|d| crate::presentation::paste_status(d.composer.paste(at))) {
                app.shell.status = text;
            }
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    doc!(kernel::duplicate(), d, { d.composer.duplicate() });
    registry.bind(
        &CommandDefinition::new("quantize", "Quantize selected hits").keys(&[K::plain(Key::Q)]),
        areas::HS_HIT_EDITING,
        |app| {
            if let Some(doc) = app.doc_session.document.as_mut()
                && !doc.composer.quantize_with_strength(app.editor_view.quantize_strength)
            {
                app.shell.status = "Select off-grid loose hits to quantize".into();
            }
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy && !app.is_stroke_open()),
    );
    registry.bind(
        &CommandDefinition::new("quantizeDialog", "Quantize with a chosen strength"),
        areas::HS_HIT_EDITING,
        |app| request_edit(app, "quantize"),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("repeat", "Repeat selected hits").keys(&[K::new(Key::R, Mods::CTRL)]),
        areas::HS_HIT_EDITING,
        |app| request_edit(app, "repeat"),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("editRange", "Copy, move or delete hits in the marked range"),
        areas::HS_HIT_EDITING,
        |app| request_edit(app, "range"),
        Some(|app| can_edit(app) && app.document().is_some_and(|d| d.composer.range.is_some())),
    );
    registry.bind(
        &CommandDefinition::new("scaleByVolume", "Scale hits in a volume range"),
        areas::HS_HIT_EDITING,
        |app| request_edit(app, "scale"),
        Some(can_edit),
    );
    act!(
        CommandDefinition::new("volumeUp", "Increase volume by 5").keys(&[K::new(Key::Up, Mods::ALT)]),
        areas::HS_HIT_EDITING,
        |app| app.selection_volume(5, true),
        Some(can_edit)
    );
    act!(
        CommandDefinition::new("volumeDown", "Decrease volume by 5").keys(&[K::new(Key::Down, Mods::ALT)]),
        areas::HS_HIT_EDITING,
        |app| app.selection_volume(-5, true),
        Some(can_edit)
    );
    let fine_volume = Mods::ALT.union(Mods::SHIFT);
    act!(
        CommandDefinition::new("volumeUpFine", "Increase selected volume by 1%").keys(&[K::new(Key::Up, fine_volume)]),
        areas::HS_VOLUME,
        |app| app.selection_volume(1, true),
        Some(can_edit_selection)
    );
    act!(
        CommandDefinition::new("volumeDownFine", "Decrease selected volume by 1%").keys(&[K::new(Key::Down, fine_volume)]),
        areas::HS_VOLUME,
        |app| app.selection_volume(-1, true),
        Some(can_edit_selection)
    );
    registry.bind(
        &CommandDefinition::new("jumpToSelection", "Play from the start of the selection").keys(&[K::new(Key::Space, Mods::ALT)]),
        areas::HS_TIMELINE,
        |app| {
            if let Some(start) = app.document().and_then(selection_start) {
                app.seek(start);
                if !app.transport_playing() {
                    app.play_pause();
                }
            }
            Ok(())
        },
        Some(can_edit_selection),
    );
    doc!(CommandDefinition::new("nudgeLeft", "Move hits to the previous grid step").legacy(&["moveLeft"]).keys(&[K::new(Key::Left, Mods::CTRL)]), d, {
        d.composer.nudge(-1)
    });
    doc!(CommandDefinition::new("nudgeRight", "Move hits to the next grid step").legacy(&["moveRight"]).keys(&[K::new(Key::Right, Mods::CTRL)]), d, {
        d.composer.nudge(1)
    });
    let fine_mods = Mods::ALT.union(Mods::SHIFT);
    doc!(CommandDefinition::new("nudgeLeft1ms", "Nudge selected hits left by 1 ms").keys(&[K::new(Key::Left, fine_mods)]), d, { d.composer.nudge_ms(-1.0) });
    doc!(CommandDefinition::new("nudgeRight1ms", "Nudge selected hits right by 1 ms").keys(&[K::new(Key::Right, fine_mods)]), d, { d.composer.nudge_ms(1.0) });
    let align_mods = Mods::CTRL.union(Mods::ALT);
    registry.bind(
        &CommandDefinition::new("gridLeft", "Align selection to the previous grid line").keys(&[K::new(Key::Left, align_mods)]),
        areas::HS_HIT_EDITING,
        |app| align_selection(app, -1),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("gridRight", "Align selection to the next grid line").keys(&[K::new(Key::Right, align_mods)]),
        areas::HS_HIT_EDITING,
        |app| align_selection(app, 1),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("navUp", "Move selected hits to the lane above").legacy(&["laneUp"]).keys(&[K::plain(Key::Up), K::new(Key::Up, align_mods)]),
        areas::HS_HIT_EDITING,
        |app| move_selection_lanes(app, -1),
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("navDown", "Move selected hits to the lane below")
            .legacy(&["laneDown"])
            .keys(&[K::plain(Key::Down), K::new(Key::Down, align_mods)]),
        areas::HS_HIT_EDITING,
        |app| move_selection_lanes(app, 1),
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    doc!(CommandDefinition::new("selectPrevious", "Select the previous hit").keys(&[K::plain(Key::Left)]).osu(&[]), d, {
        d.composer.select_neighbour(-1, false)
    });
    doc!(CommandDefinition::new("selectNext", "Select the next hit").keys(&[K::plain(Key::Right)]).osu(&[]), d, { d.composer.select_neighbour(1, false) });
    doc!(CommandDefinition::new("addPrevious", "Add the previous hit to the selection").keys(&[K::new(Key::Left, Mods::SHIFT)]).osu(&[]), d, {
        d.composer.select_neighbour(-1, true)
    });
    doc!(CommandDefinition::new("addNext", "Add the next hit to the selection").keys(&[K::new(Key::Right, Mods::SHIFT)]).osu(&[]), d, {
        d.composer.select_neighbour(1, true)
    });
    registry.bind(
        &CommandDefinition::new("navAddUp", "Add the nearest hit in the lane above").keys(&[K::new(Key::Up, Mods::SHIFT)]),
        areas::HS_HIT_EDITING,
        |app| select_across_lanes(app, -1),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("navAddDown", "Add the nearest hit in the lane below").keys(&[K::new(Key::Down, Mods::SHIFT)]),
        areas::HS_HIT_EDITING,
        |app| select_across_lanes(app, 1),
        Some(can_edit_selection),
    );
    registry.bind(
        &CommandDefinition::new("addNumberedLayer", "Add a numbered sample layer"),
        areas::HS_LANES,
        Application::add_numbered_layer,
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("rowsOut", "Smaller lanes").keys(&[K::new(Key::Up, Mods::CTRL)]),
        areas::HS_LANES,
        |a| {
            a.editor_view.row_height = (a.editor_view.row_height - 2.0).max(20.0);
            Ok(())
        },
        None,
    );
    registry.bind(
        &CommandDefinition::new("rowsIn", "Larger lanes").keys(&[K::new(Key::Down, Mods::CTRL)]),
        areas::HS_LANES,
        |a| {
            a.editor_view.row_height = (a.editor_view.row_height + 2.0).min(65.0);
            Ok(())
        },
        None,
    );
    registry.bind(
        &kernel::zoom_in(),
        areas::HS_TIMELINE,
        |a| {
            let old_zoom = a.editor_view.zoom;
            // No map, no timeline: a step kept now would zoom the next map's first frame.
            a.editor_view.zoom_steps += i32::from(a.document().is_some());
            a.editor_view.zoom = (a.editor_view.zoom * 1.3).min(3.0);
            if let Some(d) = a.document() {
                let view_start = d.composer.view_start;
                let pos = a.position_ms();
                if pos >= view_start {
                    a.set_view_start((pos - (pos - view_start) * (old_zoom / a.editor_view.zoom)).max(0.0));
                }
            }
            Ok(())
        },
        None,
    );
    registry.bind(
        &kernel::zoom_out(),
        areas::HS_TIMELINE,
        |a| {
            let old_zoom = a.editor_view.zoom;
            a.editor_view.zoom_steps -= i32::from(a.document().is_some());
            a.editor_view.zoom = (a.editor_view.zoom / 1.3).max(crate::MIN_ZOOM);
            if let Some(d) = a.document() {
                let view_start = d.composer.view_start;
                let pos = a.position_ms();
                if pos >= view_start {
                    a.set_view_start((pos - (pos - view_start) * (old_zoom / a.editor_view.zoom)).max(0.0));
                }
            }
            Ok(())
        },
        None,
    );
    act!(kernel::seek_back(), areas::HS_TIMELINE, |app| app.grid_seek(-1), None);
    act!(kernel::seek_forward(), areas::HS_TIMELINE, |app| app.grid_seek(1), None);
    act!(kernel::seek_back_far(), areas::HS_TIMELINE, |app| app.grid_seek_steps(-1, 4), None);
    act!(kernel::seek_forward_far(), areas::HS_TIMELINE, |app| app.grid_seek_steps(1, 4), None);
    let can_bookmark: Option<fn(&Application) -> bool> = Some(|app| app.doc_session.document.is_some() && !app.jobs.busy);
    registry.bind(&kernel::add_bookmark(), areas::HS_TIMELINE, |app| app.add_bookmark(None), can_bookmark);
    registry.bind(&kernel::remove_bookmark(), areas::HS_TIMELINE, |app| app.remove_bookmark(app.position_ms()), can_bookmark);
    act!(kernel::previous_bookmark(), areas::HS_TIMELINE, |app| app.step_bookmark(false), can_bookmark);
    act!(kernel::next_bookmark(), areas::HS_TIMELINE, |app| app.step_bookmark(true), can_bookmark);
    registry.bind_family(
        &kernel::SNAP_TO,
        areas::HS_TIMELINE,
        |app, division| {
            let enabled = app.document().is_some_and(|d| d.composer.snap_enabled);
            app.set_snap(enabled, division);
            Ok(())
        },
        Some(|app, _| app.document().is_some() && !app.jobs.busy),
    );
    doc!(kernel::snap_toggle(), d, { d.composer.snap_enabled = !d.composer.snap_enabled });
    registry.bind(
        &CommandDefinition::new("open", "Open difficulty or mapset").keys(&[K::new(Key::O, Mods::CTRL)]),
        areas::HS_MAP_FILES,
        |app| {
            app.shell.requests.push(PlatformRequest::OpenMap);
            Ok(())
        },
        None,
    );
    registry.bind(
        &CommandDefinition::new("importOsz", "Import an .osz archive"),
        areas::HS_MAP_FILES,
        |app| request_edit(app, "importOsz"),
        Some(|app| !app.jobs.busy && !app.is_stroke_open()),
    );
    registry.bind(
        &CommandDefinition::new("exportOsz", "Export .osz…"),
        areas::HS_MAP_FILES,
        |app| request_edit(app, "exportOsz"),
        Some(|app| app.doc_session.document.is_some() && !app.is_busy()),
    );
    registry.bind(
        &CommandDefinition::new("openHitsoundFolder", "Open the hitsound library folder"),
        areas::HS_MAP_FILES,
        |app| request_edit(app, "openHitsoundFolder"),
        Some(|app| !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("reviewOutput", "Open export settings"),
        areas::HS_MAP_OUTPUT,
        |app| request_edit(app, "reviewOutput"),
        Some(can_edit),
    );
    registry.bind(
        &CommandDefinition::new("filter", "Filter lanes by name").keys(&[K::new(Key::F, Mods::CTRL)]),
        areas::HS_LANES,
        |app| request_edit(app, "filter"),
        Some(can_edit),
    );
    registry.bind(
        &CommandDefinition::new("newDiff", "New hitsound difficulty").keys(&[K::new(Key::N, Mods::CTRL)]),
        areas::HS_MAP_FILES,
        |app| request_edit(app, "newDiff"),
        Some(can_edit),
    );
    registry.bind(
        &CommandDefinition::new("openFolder", "Open the map folder").keys(&[K::new(Key::O, Mods::CTRL | Mods::SHIFT)]),
        areas::HS_MAP_FILES,
        |app| request_edit(app, "openFolder"),
        Some(can_edit),
    );
    registry.bind(
        &CommandDefinition::new("revert", "Revert to the last saved difficulty"),
        areas::HS_MAP_FILES,
        |app| {
            app.doc_session.revert_requested = true;
            app.bump_view_revision();
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy && app.has_unsaved_map()),
    );
    registry.bind(
        &CommandDefinition::new("save", "Save with a backup").keys(&[K::new(Key::S, Mods::CTRL)]),
        areas::HS_MAP_FILES,
        |app| {
            app.save();
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("play", "Play or pause").keys(&[K::plain(Key::Space)]).osu(&[K::plain(Key::Space), K::plain(Key::X), K::plain(Key::C)]),
        areas::HS_PLAYBACK,
        |app| {
            app.play_pause();
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("stop", "Stop playback, or go to start when stopped").keys(&[K::plain(Key::NumPad0)]),
        areas::HS_PLAYBACK,
        |app| {
            if app.transport_playing() {
                app.stop_transport();
            } else {
                app.seek(0.0);
                app.notify_outbound_seek(0.0);
            }
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("start", "Go to start").keys(&[K::plain(Key::Home)]),
        areas::HS_PLAYBACK,
        |app| {
            app.seek(0.0);
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("first", "Jump to the first object or hit (twice: song start)").keys(&[K::plain(Key::Z)]),
        areas::HS_TIMELINE,
        |app| jump_to_endpoint(app, true),
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("last", "Jump to the last object or hit (twice: song end)").keys(&[K::plain(Key::V)]),
        areas::HS_TIMELINE,
        |app| jump_to_endpoint(app, false),
        Some(|app| app.doc_session.document.is_some()),
    );
    act!(
        kernel::cycle(),
        areas::HS_PLAYBACK,
        |app| {
            app.editor_view.cycle = !app.editor_view.cycle;
            app.cycle_changed()
        },
        None
    );
    act!(kernel::jump_left(), areas::HS_TIMELINE, |app| app.seek(app.editor_view.locator_left), None);
    act!(kernel::jump_right(), areas::HS_TIMELINE, |app| app.seek(app.editor_view.locator_right), None);
    act!(
        kernel::set_left(),
        areas::HS_TIMELINE,
        |app| {
            app.editor_view.locator_left = app.position_ms();
            app.cycle_changed()
        },
        None
    );
    act!(
        kernel::set_right(),
        areas::HS_TIMELINE,
        |app| {
            app.editor_view.locator_right = app.position_ms();
            app.cycle_changed()
        },
        None
    );
    act!(kernel::locators_to_selection(), areas::HS_TIMELINE, |app| locators_to_selection(app), Some(|app| app.doc_session.document.is_some()));
    registry.bind(
        &kernel::play_locator_range(),
        areas::HS_PLAYBACK,
        |app| {
            if locators_to_selection(app) {
                app.editor_view.cycle = true;
                app.cycle_changed();
                let start_leader = app.controls_leader_playback() && !app.transport_playing();
                if start_leader
                    || (app.plugins.live_sync.is_transport_synced(&app.shell.preferences)
                        && app.shell.preferences.live_sync_audio_routing == dawsu_live_sync::SyncAudioRouting::VisualOnly)
                {
                    app.seek(app.editor_view.locator_left);
                } else {
                    app.play_from(app.editor_view.locator_left);
                }
                if start_leader {
                    app.notify_outbound_play_toggle(true);
                } else {
                    app.notify_outbound_seek(app.editor_view.locator_left);
                }
            }
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some()),
    );
    registry.bind(
        &CommandDefinition::new("toggleStemMonitor", "Toggle Song / Stem monitor").keys(&[K::plain(Key::T)]),
        areas::HS_PLAYBACK,
        |app| {
            app.toggle_monitor_stem();
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("captureRetrospectiveTaps", "Capture retrospective MIDI / taps").keys(&[K::new(Key::R, Mods::CTRL | Mods::SHIFT)]),
        areas::HS_PLAYBACK,
        |app| {
            let _ = app.capture_retrospective(None, None)?;
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    registry.bind(
        &CommandDefinition::new("help", "Show shortcuts and mouse actions").keys(&[K::plain(Key::F1)]),
        areas::HELP,
        |app| {
            app.shell.help_requested = true;
            Ok(())
        },
        None,
    );
    registry.bind(
        &CommandDefinition::new("generate", "Generate hitsound difficulty"),
        areas::HS_MAP_FILES,
        |app| {
            app.generate_hitsound_diff();
            Ok(())
        },
        Some(|app| app.doc_session.document.is_some() && !app.jobs.busy),
    );
    crate::commands_catalogue::bind_navigation_and_tools(&mut registry);
    registry.bind(
        &kernel::toggle_group_editing(),
        areas::HS_VOLUME,
        |a| {
            let group = a.volume_curves().group();
            a.set_group_editing(group.xor(Some(Application::GROUP_EDITING_START)));
            Ok(())
        },
        None,
    );
    crate::problems::bind_commands(&mut registry);
    CommandCatalog::build(registry).expect("the application's command catalogue must have no clashes or unbound commands")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_view::DrumRowGroups;
    use dawsu_editor::keys::KeyChord;

    #[test]
    fn the_down_key_moves_only_hits_on_lanes_that_are_shown() {
        let scratch = dawsu_test_support::Scratch::new("down-key-hidden-lanes");
        let map = scratch.path("map.osu");
        std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n")
            .unwrap();
        let drums = DrumRowGroups {
            groups: vec![vec![3], vec![1], vec![2]],
            group_of_lane: std::collections::HashMap::from([(3, 0), (1, 1), (2, 2)]),
            ..Default::default()
        };
        // The lanes on the screen, then where the selected hits on lanes 3 and 2 are after Down.
        let cases = [
            ("no lane shown", None, vec![], [vec![3], vec![2]]),
            ("Samples", None, vec![3, 1], [vec![1], vec![2]]),
            ("Drums", Some(drums), vec![3, 1], [vec![1], vec![2]]),
        ];
        let (mut got, mut want) = (Vec::new(), Vec::new());
        for (name, groups, shown, rows) in cases {
            let mut app = Application::headless();
            app.request_open(map.clone());
            let deadline = Instant::now() + Duration::from_secs(60);
            while app.jobs.busy {
                app.poll();
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            app.set_drum_row_groups(groups);
            let doc = app.doc_session.document.as_mut().unwrap();
            let path = doc.path.clone();
            let keys = [(1500.0, 3), (2000.0, 2)].map(|(ms, row)| {
                let lane = doc.composer.lanes[row].clone();
                doc.composer.add(ms, lane, 80, 5.0);
                doc.composer.selected.primary().unwrap().clone()
            });
            doc.composer.selected.replace(keys);
            app.key_with_lane_view(KeyChord::new(Key::Down, Mods::NONE), path, shown, 5000.0);

            let composer = &app.document().unwrap().composer;
            let moments = composer.hitsounds().moments();
            let rows_at = |ms: f64| -> Vec<usize> {
                let hit = |row: &usize| moments.iter().any(|m| (m.time().ms() - ms).abs() < 1.0 && m.has_hit(&composer.lanes[*row]));
                (0..composer.lanes.len()).filter(hit).collect()
            };
            got.push((name, [rows_at(1500.0), rows_at(2000.0)]));
            want.push((name, rows));
        }
        assert_eq!(got, want);
    }
}
