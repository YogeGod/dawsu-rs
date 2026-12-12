//! What the browser's clicks and keys do: selection, preview, favorites, and putting samples in the
//! map (Assign to the active lane, Import as new lanes). Shared by the docked tab and the window.

use super::Browser;
use crate::browser_preview::PreviewAction;
use crate::browser_table::TableEvent;
use dawsu_application::media_pool::{AudioFileMetadata, MediaLocation, MediaSampleEntry, resolve_importable_sample, resolve_media_path};
use dawsu_application::sample_trim::ImportSource;
use super::imports::{self, ImportThen};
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
    let shown = visible_keys(state);
    if !state.selected_keys.is_empty() {
        return shown.into_iter().filter(|k| state.selected_keys.contains(k)).collect();
    }
    state.selected_key.iter().filter(|k| shown.contains(k)).cloned().collect()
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
    let auto_play = app.preferences().media_auto_play;
    match ev {
        TableEvent::Pick { idx, ctrl, shift } => {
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
                        state.selected_key = state.selected_keys.last().cloned();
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
            if let Some(entry) = entry_at(state, idx) {
                select_one(state, entry.rel_path.clone());
                trigger_preview(app, state, root, &entry, auto_play);
            }
        }
        TableEvent::TogglePlay => app.toggle_media_preview_playback(),
        TableEvent::Assign(idx) => {
            if let Some(entry) = entry_at(state, idx) {
                select_one(state, entry.rel_path.clone());
                assign_to_active_lane(app, scene, state, &entry.rel_path);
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
    }
}

/// Starts the preview of `entry` (decoded in the background).
pub(crate) fn trigger_preview(app: &mut Application, state: &Browser, root: Option<&Path>, entry: &MediaSampleEntry, auto_play: bool) {
    let meta = Some(AudioFileMetadata {
        duration_ms: entry.duration_ms,
        sample_rate: entry.sample_rate,
        channels: entry.channels,
        bit_depth: entry.bit_depth,
        codec: entry.codec,
    });
    if let Some(&lane_row) = state.source.as_ref().and_then(|s| s.lane_rows.get(&entry.rel_path)) {
        app.request_media_preview_lane(entry.rel_path.clone(), entry.file_name.clone(), lane_row, meta, auto_play);
        return;
    }
    if let Some(root) = root {
        match resolve_media_path(root, &entry.rel_path) {
            Ok(path) => app.request_media_preview_file(entry.rel_path.clone(), entry.file_name.clone(), path, meta, auto_play),
            Err(err) => app.set_error(Some(err)),
        }
    }
}

/// The file to put in the map for `rel_key`: checked against the place, and marked to be cut to its
/// attack when "Start at hit" is on. A Mapset sample is already the map's own file and stays as it is.
pub(crate) fn import_source(app: &Application, location: &MediaLocation, rel_key: &str) -> Result<ImportSource, String> {
    let canonical = resolve_importable_sample(app, location, rel_key)?;
    Ok(dawsu_application::sample_trim::import_source(app, canonical, matches!(location, MediaLocation::Mapset)))
}

/// Puts `rel_key` on the active lane (Enter, double-click, Select, Assign).
pub(crate) fn assign_to_active_lane(app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, rel_key: &str) {
    if app.is_busy() {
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

/// Adds `keys` as new lanes (Import).
pub(crate) fn import_as_lanes(app: &mut Application, state: &mut Browser, keys: &[String]) {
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
    let then = if keys.len() == 1 { ImportThen::AddLane } else { ImportThen::AddLanes { replace: None } };
    imports::queue(app, state, map, sources, then);
}

/// Applies a preview-card action from either view.
pub(crate) fn handle_preview_action(app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, action: PreviewAction) {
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
        PreviewAction::ToggleSimilar => {
            if let Some(key) = state.selected_key.clone() {
                state.query.similar_to = if state.query.similar_to.as_deref() == Some(&key) { None } else { Some(key) };
            }
        }
        PreviewAction::EditSample => {
            if let Some(key) = state.selected_key.clone() {
                let lane_row = state.source.as_ref().and_then(|s| s.lane_rows.get(&key).copied());
                let res = match lane_row {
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
    }
}
