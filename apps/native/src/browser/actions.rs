//! What the browser's clicks and keys do: selection, preview, favorites, and putting samples in the
//! map (Assign to the active lane, Import as new lanes). Shared by the docked tab and the window.

use super::Browser;
use super::imports::{self, ImportThen};
use super::state;
use crate::browser_preview::PreviewAction;
use crate::browser_table::TableEvent;
use dawsu_application::media_pool::{AudioFileMetadata, MediaLocation, MediaSampleEntry, resolve_importable_sample, resolve_location_root, resolve_media_path};
use dawsu_application::sample_trim::ImportSource;
use dawsu_application::{Application, view::SceneSnapshot};
use std::path::Path;

/// The rows on show, as `rel_path`s in list order.
pub(crate) fn visible_keys(state: &Browser) -> Vec<String> {
    let (Some(source), Some(cache)) = (state.source.as_ref(), state.query_cache.as_ref()) else { return Vec::new() };
    let entries = source.entries.as_slice();
    cache.result.rows.iter().filter_map(|r| entries.get(r.entry_index).map(|e| e.rel_path.clone())).collect()
}

/// The selected rows that are on show, in list order (the primary one when none is multi-picked).
pub(crate) fn selected_visible(state: &Browser) -> Vec<String> {
    if state.selected_keys.is_empty() && state.selected_key.is_none() {
        return Vec::new();
    }
    let (Some(source), Some(cache)) = (&state.source, &state.query_cache) else { return Vec::new() };
    let entries = source.entries.as_slice();
    let mut keys: std::collections::HashSet<_> = state.selected_keys.iter().collect();
    if let Some(key) = &state.selected_key {
        keys.insert(key);
    }
    cache
        .result
        .rows
        .iter()
        .filter_map(|row| {
            let key = &entries.get(row.entry_index)?.rel_path;
            keys.contains(key).then(|| key.clone())
        })
        .collect()
}

/// Keep hidden selections for when the filter clears, but never audition or assign a hidden primary.
/// `play`: a click may start the sound; rows that only came in never do.
pub(crate) fn sync_primary(app: &mut Application, state: &mut Browser, root: Option<&Path>, mut play: bool) {
    let keys = selected_visible(state);
    state.visible_picks = keys.len();
    state.missing_pick = keys.is_empty()
        && !state.selected_keys.is_empty()
        && state.source.as_ref().is_some_and(|s| !s.entries.as_slice().iter().any(|e| state.selected_keys.contains(&e.rel_path)));
    let keep = state.selected_key.as_ref().is_some_and(|key| keys.contains(key));
    let changed = !keep && (state.selected_key.is_some() || !keys.is_empty());
    if changed {
        state.selected_key = keys.last().cloned();
    }
    state.primary_index = state.selected_key.as_ref().and_then(|k| state.source.as_ref()?.entries.as_slice().iter().position(|e| &e.rel_path == k));
    if !changed {
        // The lane of the picked file can have a new version of its sound: Play means what Assign takes.
        let lane = state.selected_key.as_deref().and_then(|key| state::lane_row(app, state, key));
        if lane.is_none_or(|row| app.media_preview_plays_lane(row)) || app.media_preview_playback().is_some() {
            return;
        }
        play = false;
    }
    app.cancel_media_preview();
    if let Some(entry) = state.primary_index.and_then(|i| state.source.as_ref()?.entries.as_slice().get(i)).cloned() {
        trigger_preview(app, state, root, &entry, play && app.preferences().media_auto_play);
    }
}

fn entry_at(state: &Browser, idx: usize) -> Option<MediaSampleEntry> {
    let entries = state.source.as_ref()?.entries.as_slice();
    state.query_cache.as_ref()?.result.rows.get(idx).and_then(|r| entries.get(r.entry_index)).cloned()
}

fn select_one(state: &mut Browser, key: String) {
    state.selected_keys = vec![key.clone()];
    state.selection_anchor = Some(key.clone());
    state.selected_key = Some(key);
}

/// Applies a table event from either view.
pub(crate) fn handle_table_event(
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    state: &mut Browser,
    root: Option<&Path>,
    root_key: &str,
    ev: TableEvent,
) {
    if !state::rows_current(app, state) {
        return;
    }
    let auto_play = app.preferences().media_auto_play;
    match ev {
        TableEvent::FindUses(idx) => {
            if let Some(entry) = entry_at(state, idx) {
                state.find_uses = Some(import_source(app, &state.location, &entry.rel_path).map(|source| source.path));
            }
            return;
        }
        TableEvent::Pick { idx, ctrl, shift } => {
            state.confirm_delete_mapset = None;
            let Some(entry) = entry_at(state, idx) else { return };
            let key = entry.rel_path.clone();
            if shift {
                let shown = visible_keys(state);
                let anchor = state.selection_anchor.as_deref().or(state.selected_key.as_deref()).and_then(|a| shown.iter().position(|k| k == a)).unwrap_or(idx);
                let (lo, hi) = if anchor <= idx { (anchor, idx) } else { (idx, anchor) };
                state.selected_keys = shown[lo..=hi.min(shown.len().saturating_sub(1))].to_vec();
                state.selected_key = Some(key);
                trigger_preview(app, state, root, &entry, auto_play);
            } else if ctrl {
                if let Some(pos) = state.selected_keys.iter().position(|k| k == &key) {
                    state.selected_keys.remove(pos);
                    if state.selected_key.as_deref() == Some(key.as_str()) {
                        state.selected_key = None;
                        app.cancel_media_preview();
                    }
                } else {
                    if state.selected_keys.is_empty()
                        && let Some(prev) = state.selected_key.clone()
                        && prev != key
                    {
                        state.selected_keys.push(prev);
                    }
                    state.selected_keys.push(key.clone());
                    state.selected_key = Some(key.clone());
                    state.selection_anchor = Some(key);
                    trigger_preview(app, state, root, &entry, auto_play);
                }
            } else {
                select_one(state, key);
                trigger_preview(app, state, root, &entry, auto_play);
            }
        }
        TableEvent::MoveFocus(idx) => {
            state.confirm_delete_mapset = None;
            if let Some(entry) = entry_at(state, idx) {
                select_one(state, entry.rel_path.clone());
                trigger_preview(app, state, root, &entry, auto_play);
            }
        }
        TableEvent::TogglePlay => {
            if app.media_preview_snapshot().is_some_and(|s| Some(&s.key) == state.selected_key.as_ref()) {
                app.toggle_media_preview_playback();
            }
        }
        TableEvent::Assign(idx) => {
            if let Some(entry) = entry_at(state, idx) {
                if state.selected_key.as_deref() != Some(&entry.rel_path) {
                    select_one(state, entry.rel_path.clone());
                    trigger_preview(app, state, root, &entry, false);
                }
                // Enter and double-click follow the primary action of this visit. Activating one row
                // never auto-fits a pack or replaces a lane when the mapper came through Add lane.
                if state.adding_lanes(app) && super::lane_block(app, state).is_none() {
                    import_as_lanes(app, state, &[entry.rel_path]);
                } else {
                    assign_to_active_lane(app, scene, state, &entry.rel_path);
                }
            }
        }
        TableEvent::ToggleFavorite(idx) => {
            let Some(entry) = entry_at(state, idx) else { return };
            let keys = if state.selected_keys.contains(&entry.rel_path) { selected_visible(state) } else { vec![entry.rel_path.clone()] };
            if let Some(tags) = state.services.tags.as_ref() {
                tags.toggle_favorite(root_key, &keys);
            }
        }
        TableEvent::SetTag { idx, tag, on } => {
            let Some(entry) = entry_at(state, idx) else { return };
            let keys = if state.selected_keys.contains(&entry.rel_path) { selected_visible(state) } else { vec![entry.rel_path.clone()] };
            if let Some(tags) = state.services.tags.as_ref() {
                tags.set_tag(root_key, &keys, &tag, on);
            }
        }
        TableEvent::DeleteMapset(idx) => {
            if !matches!(state.location, MediaLocation::Mapset) || app.is_busy() || app.document().is_none() {
                return;
            }
            let Some(entry) = entry_at(state, idx) else { return };
            let keys = if state.selected_keys.contains(&entry.rel_path) {
                selected_visible(state)
            } else {
                select_one(state, entry.rel_path.clone());
                vec![entry.rel_path]
            };
            if !keys.is_empty() {
                state.confirm_delete_mapset = Some(keys);
            }
        }
    }
    sync_primary(app, state, root, true);
}

/// Starts the preview of `entry` (decoded in the background).
pub(crate) fn trigger_preview(app: &mut Application, state: &mut Browser, root: Option<&Path>, entry: &MediaSampleEntry, auto_play: bool) {
    let meta = Some(AudioFileMetadata {
        duration_ms: entry.duration_ms,
        sample_rate: entry.sample_rate,
        channels: entry.channels,
        bit_depth: entry.bit_depth,
        codec: entry.codec,
    });
    if let Some(lane_row) = state::lane_row(app, state, &entry.rel_path) {
        app.request_media_preview_lane(entry.rel_path.clone(), entry.file_name.clone(), lane_row, meta, auto_play);
        return;
    }
    if let Some(root) = root {
        match resolve_media_path(root, &entry.rel_path) {
            Ok(path) => app.request_media_preview_file(entry.rel_path.clone(), entry.file_name.clone(), path, meta, auto_play),
            Err(err) => {
                if !root.join(&entry.rel_path).exists() {
                    let data_root = app.data_root().to_path_buf();
                    let pool = state.services.pool(&data_root);
                    pool.invalidate(root);
                    pool.ensure_scan(root.to_path_buf());
                    app.set_status(format!("{} is no longer on disk — refreshing folder…", entry.file_name));
                } else {
                    app.set_error(Some(err));
                }
            }
        }
    }
}

/// The file to put in the map for `rel_key`: checked against the place, and marked to be cut to its
/// attack when "Start at hit" is on. A Mapset sample is already the map's own file and stays as it is;
/// one that is not saved yet is the sound its lane plays, as in the preview.
pub(crate) fn import_source(app: &Application, location: &MediaLocation, rel_key: &str) -> Result<ImportSource, String> {
    if matches!(location, MediaLocation::Mapset)
        && let Some(path) = app.unsaved_sample(rel_key)
    {
        return Ok(ImportSource { path, trim: false });
    }
    let canonical = resolve_importable_sample(app, location, rel_key)?;
    Ok(dawsu_application::sample_trim::import_source(app, canonical, matches!(location, MediaLocation::Mapset)))
}

/// Puts `rel_key` on the active lane (Enter, double-click, Select, Assign).
pub(crate) fn assign_to_active_lane(app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, rel_key: &str) {
    if let Some(reason) = super::lane_block(app, state) {
        // A double-click or Enter has no greyed-out button to say why nothing happens.
        if reason == super::KEYSOUNDS_BLOCK {
            crate::toasts::show(crate::toasts::Input { title: "Sample not assigned".into(), body: reason.into(), ..Default::default() });
        }
        return;
    }
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let Some(lane) = scene.and_then(|s| s.lanes.get(app.active_lane())).filter(|l| l.can_replace).map(|l| l.source_key.clone()) else {
        return;
    };
    match import_source(app, &state.location.clone(), rel_key) {
        Ok(source) => imports::queue(app, state, map, vec![source], ImportThen::Assign { lane }),
        Err(err) => app.set_error(Some(err)),
    }
}

fn queue_keys(app: &mut Application, state: &mut Browser, keys: &[String], then: ImportThen) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let location = state.location.clone();
    let mut sources = Vec::new();
    let mut first_err = None;
    for key in keys {
        match import_source(app, &location, key) {
            Ok(source) => sources.push(source),
            Err(err) => {
                first_err.get_or_insert(err);
            }
        }
    }
    if sources.is_empty() {
        if let Some(err) = first_err {
            app.set_error(Some(err));
        }
        return;
    }
    let skipped = keys.len() - sources.len();
    imports::queue(app, state, map, sources, then);
    if let Some(err) = first_err {
        app.set_error(Some(format!("Skipped {skipped} of {} samples. {err}", keys.len())));
    }
}

/// Adds `keys` as new lanes (or auto-fits multi-selected keys when `state.auto_fit_pack` is on).
pub(crate) fn import_as_lanes(app: &mut Application, state: &mut Browser, keys: &[String]) {
    let then = if keys.len() == 1 {
        ImportThen::AddLane
    } else if state.auto_fit_pack {
        ImportThen::AutoFitPack
    } else {
        ImportThen::AddLanes { replace: None }
    };
    queue_keys(app, state, keys, then);
}

/// Imports every currently shown row (a filtered pack or folder) as lanes, or auto-fits matching
/// osu! slots in place when `state.auto_fit_pack` is on.
pub(crate) fn import_visible_pack(app: &mut Application, state: &mut Browser) {
    if super::lane_block(app, state).is_some() || !state::rows_current(app, state) {
        return;
    }
    let keys = visible_keys(state);
    if !(1..=128).contains(&keys.len()) {
        return;
    }
    let then = if state.auto_fit_pack { ImportThen::AutoFitPack } else { ImportThen::AddLanes { replace: None } };
    queue_keys(app, state, &keys, then);
}

/// Applies a preview-card action from either view.
pub(crate) fn handle_preview_action(app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, action: PreviewAction) {
    let settings =
        matches!(action, PreviewAction::ToggleAutoPlay | PreviewAction::ToggleTrimToAttack | PreviewAction::ToggleAutoFitPack | PreviewAction::ToggleSimilar);
    if !settings && !state::rows_current(app, state) {
        return;
    }
    match action {
        PreviewAction::TogglePlay => app.toggle_media_preview_playback(),
        PreviewAction::PlayOrRestart => app.play_media_preview(),
        PreviewAction::ToggleAutoPlay => {
            app.update_preferences(|pr| pr.media_auto_play = !pr.media_auto_play);
            app.save_preferences();
        }
        PreviewAction::ToggleTrimToAttack => {
            app.update_preferences(|pr| pr.media_trim_to_attack = !pr.media_trim_to_attack);
            app.save_preferences();
        }
        PreviewAction::ToggleAutoFitPack => {
            state.auto_fit_pack = !state.auto_fit_pack;
        }
        PreviewAction::StartAttack => super::attack::start(app, state),
        PreviewAction::ToggleSimilar => {
            state.attack = None;
            if state.query.similar_to.is_some() && state.selected_key.is_none() {
                state.query.similar_to = None;
            } else if let Some(key) = state.selected_key.clone() {
                state.query.similar_to = if state.query.similar_to.as_deref() == Some(&key) { None } else { Some(key) };
            }
        }
        PreviewAction::EditSample => {
            if let Some(key) = state.selected_key.clone() {
                let res = match state::lane_row(app, state, &key) {
                    Some(row) => app.open_sample_editor_for_lane(row),
                    None => resolve_importable_sample(app, &state.location, &key).and_then(|path| app.open_sample_editor_for_file(&path)),
                };
                if let Err(err) = res {
                    app.set_error(Some(err));
                }
            }
        }
        PreviewAction::Select => {
            if let Some(key) = state.selected_key.clone() {
                assign_to_active_lane(app, scene, state, &key);
            }
        }
        PreviewAction::Import => {
            let keys = selected_visible(state);
            import_as_lanes(app, state, &keys);
        }
        PreviewAction::ToggleFavorite => {
            let keys = selected_visible(state);
            let root_key = state.root_key.clone();
            if let Some(tags) = state.services.tags.as_ref()
                && !keys.is_empty()
            {
                tags.toggle_favorite(&root_key, &keys);
            }
        }
        PreviewAction::DeleteMapset => {
            if matches!(state.location, MediaLocation::Mapset) && !app.is_busy() && app.document().is_some() {
                let selected = selected_visible(state);
                if !selected.is_empty() {
                    state.confirm_delete_mapset = Some(selected);
                }
            }
        }
    }
}

/// Deletes confirmed `keys` from the open mapset folder (Mapset location only), then clears
/// selection and forces an immediate Mapset list refresh.
pub(crate) fn confirm_delete_mapset(app: &mut Application, state: &mut Browser, keys: &[String]) {
    state.confirm_delete_mapset = None;
    if !matches!(state.location, MediaLocation::Mapset) || app.is_busy() || keys.is_empty() || state.editor_mode.is_keysounds() {
        return;
    }
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    match app.delete_mapset_samples(&map, keys) {
        Ok(_) => {
            state.selected_key = None;
            state.selected_keys.clear();
            state.primary_index = None;
            state.missing_pick = false;
            state.visible_picks = 0;
            state.selection_anchor = None;
            if let Some(sim) = state.query.similar_to.as_deref()
                && keys.iter().any(|k| k.eq_ignore_ascii_case(sim))
            {
                state.query.similar_to = None;
            }
            state.source = None;
            state.query_cache = None;
            state.jobs.drop_all();
            app.cancel_media_preview();
            let data_root = app.data_root().to_path_buf();
            if let Ok(root) = resolve_location_root(app, &MediaLocation::Mapset) {
                let pool = state.services.pool(&data_root);
                pool.invalidate(&root);
                pool.ensure_scan(root.clone());
                state.services.fingerprints(&data_root).invalidate(&root);
            }
        }
        Err(err) => app.set_error(Some(err)),
    }
}
