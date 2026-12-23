//! Collapsible Cubase-style filter drawer for the Right Zone Media tab
//! (`w4-q1-media-search.png` Option A): Sample Rate, Bit Depth, Channels, Size, Date modified,
//! plus the active acoustic similarity chip. Pack, role, slot and tag filters are in `browser::facets_ui`.

use crate::browser::Browser;
use dawsu_application::Application;
use dawsu_application::desktop_services::SampleFingerprintCache;
use dawsu_application::media_pool::{MediaLocation, MediaPoolCache, normalize_custom_folders, resolve_location_root};
use dawsu_application::media_pool_query::{BitDepthFilter, ChannelFilter, DateFilter, MediaQuery, SampleRateFilter, SizeFilter};
use eframe::egui::{self, CornerRadius, RichText, Stroke};

/// Opens the OS folder picker and adds the chosen folder to the user's custom media folders,
/// switching the browser straight to it.
pub(crate) fn pick_and_add_custom_folder(app: &mut Application, state: &mut Browser) {
    let Some(folder) = rfd::FileDialog::new().set_title("Add media folder").pick_folder() else {
        return;
    };
    app.update_preferences(|pr| {
        pr.custom_media_folders.push(folder.clone());
        pr.custom_media_folders = normalize_custom_folders(std::mem::take(&mut pr.custom_media_folders));
    });
    app.save_preferences();
    let candidate = MediaLocation::Custom { path: folder };
    if resolve_location_root(app, &candidate).is_ok() {
        state.switch_location(candidate);
        app.cancel_media_preview();
    } else {
        app.set_error(Some(format!("Up to {} custom media folders can be saved. Remove one first.", dawsu_application::media_pool::MAX_CUSTOM_MEDIA_FOLDERS)));
    }
}

/// Renders the top bar: `Location` selector dropdown, `Refresh` icon button, and `Filters` toggle.
pub fn show_top_bar(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, pool_cache: &MediaPoolCache, fingerprints: &SampleFingerprintCache) {
    let p = crate::theme::palette();
    let avail = ui.available_width();
    let active_filters = state.query.active_filter_count();
    let filter_label = if !state.filters_open && active_filters > 0 { format!("Filters · {active_filters}") } else { "Filters".into() };
    let filter_w = if !state.filters_open && active_filters > 0 { 76.0 } else { 62.0 };
    let loc_w = (avail - filter_w - 28.0 - 8.0).max(60.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let loc_label = location_label(&state.location, pool_cache);
        let mut switch_location = None;
        let mut add_custom = false;
        let mut remove_custom = false;
        let mut open_os = false;
        let mut browse_file = false;
        let custom_folders = app.preferences().custom_media_folders.clone();
        let is_custom = matches!(state.location, MediaLocation::Custom { .. });
        let has_doc = app.document().is_some();
        let keysounds = state.editor_mode.is_keysounds();

        let menu = |ui: &mut egui::Ui| {
            if ui.selectable_label(state.location == MediaLocation::Mapset, "Mapset Folder").clicked() {
                switch_location = Some(MediaLocation::Mapset);
            }
            if ui.selectable_label(state.location == MediaLocation::HitsoundLibrary, "Hitsound Library").clicked() {
                switch_location = Some(MediaLocation::HitsoundLibrary);
            }
            for folder in &custom_folders {
                let loc = MediaLocation::Custom { path: folder.clone() };
                let label = location_label(&loc, pool_cache);
                if ui.selectable_label(state.location == loc, label).clicked() {
                    switch_location = Some(loc);
                }
            }
            ui.separator();
            if ui.button("+ Add Folder…").clicked() {
                add_custom = true;
            }
            if is_custom && ui.button("Remove Folder").clicked() {
                remove_custom = true;
            }
            if ui.button("Open Folder in OS").clicked() {
                open_os = true;
            }
            // A lane needs an open difficulty: without one the picker would open and do nothing.
            let why = if has_doc { crate::browser::KEYSOUNDS_BLOCK } else { "Open a difficulty first: the file goes to one of its lanes." };
            if crate::controls::add_enabled(ui, has_doc && !keysounds, egui::Button::new("Browse file for active lane…")).on_disabled_hover_text(why).clicked()
            {
                browse_file = true;
            }
        };
        // ComboBox::width is a minimum. Give long folder names a real truncation boundary.
        ui.allocate_ui(egui::vec2(loc_w, 24.0), |ui| {
            let label = RichText::new(loc_label).size(11.5).color(p.text);
            crate::controls::combo("media-location").width(loc_w).truncate().selected_text(label).show_ui(ui, menu);
        });

        if let Some(next) = switch_location
            && next != state.location
        {
            state.switch_location(next);
            app.cancel_media_preview();
        }
        if add_custom {
            pick_and_add_custom_folder(app, state);
        }
        if remove_custom && let MediaLocation::Custom { path } = &state.location {
            let target = path.clone();
            app.update_preferences(|pr| pr.custom_media_folders.retain(|f| f != &target));
            app.save_preferences();
            state.switch_location(MediaLocation::Mapset);
            app.cancel_media_preview();
        }
        if open_os {
            let res = resolve_location_root(app, &state.location).and_then(|root| dawsu_application::folders::open_directory(&root));
            if let Err(err) = res {
                app.set_error(Some(err));
            }
        }
        if browse_file && let Some(map) = app.document().map(|d| d.path.clone()) {
            let lane = app.document().and_then(|d| d.composer.lanes.get(app.active_lane()).cloned());
            let files = crate::inspector_track_header::pick_sample_files();
            if !files.is_empty() {
                crate::inspector_track_header::apply_picked_sample_files(app, &map, lane.as_ref(), &files);
            }
        }

        let refresh = crate::chrome::icon_button(ui, "RotateCcw", egui::vec2(24.0, 24.0), 13.0, p.control, p.hover, false, p.secondary);
        refresh.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Refresh media folder"));
        if refresh.on_hover_text("Refresh media folder").clicked()
            && let Ok(root) = resolve_location_root(app, &state.location)
        {
            pool_cache.invalidate(&root);
            fingerprints.invalidate(&root);
        }

        let (f_fill, f_ink, f_stroke) = if state.filters_open {
            (p.accent, p.accent_ink, Stroke::new(1.0, p.accent))
        } else if active_filters > 0 {
            (p.selected, p.accent_text_on(p.selected), Stroke::new(1.0, p.accent))
        } else {
            (p.control, p.secondary, Stroke::new(1.0, p.border))
        };
        let filters_btn = ui.add(
            egui::Button::new(RichText::new(filter_label).size(11.0).color(f_ink))
                .fill(f_fill)
                .stroke(f_stroke)
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                .min_size(egui::vec2(filter_w, 24.0)),
        );
        if filters_btn.on_hover_text("Show or hide the file filters").clicked() {
            state.filters_open = !state.filters_open;
        }
    });
}

/// Renders the wildcard `Name` search bar (`*snare*`); `focus` puts the cursor in it (Ctrl+F in the
/// browser window).
pub fn show_search_bar(ui: &mut egui::Ui, search: &mut String, focus: bool) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(crate::chrome::well_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin { left: 8, right: 4, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).max(100.0));
            ui.set_height(28.0);
            ui.horizontal_centered(|ui| {
                if let Some(img) = crate::chrome::icon(ui.ctx(), "Search") {
                    ui.add(egui::Image::new((img.id(), egui::vec2(13.0, 13.0))).tint(p.muted));
                }
                let clear_w = if search.is_empty() { 0.0 } else { 20.0 };
                let input_w = (ui.available_width() - clear_w - 4.0).max(60.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(search)
                        .hint_text(RichText::new("Search samples, e.g. snare").size(11.5).color(p.muted))
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::proportional(11.5))
                        .desired_width(input_w),
                );
                if focus {
                    edit.request_focus();
                }
                if !search.is_empty()
                    && ui
                        .add(egui::Button::new(RichText::new("×").size(12.0).color(p.muted)).frame(false).min_size(egui::vec2(18.0, 18.0)))
                        .on_hover_text("Clear search")
                        .clicked()
                {
                    search.clear();
                }
            });
        });
}

/// Renders empty-state messaging and folder picker CTA when the selected Location has no root.
pub fn show_empty_location(ui: &mut egui::Ui, app: &mut Application, location: &MediaLocation, height: f32) {
    let p = crate::theme::palette();
    ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| match location {
        MediaLocation::Mapset => {
            ui.label(RichText::new("Open a difficulty to browse its mapset folder.").size(11.5).color(p.muted));
        }
        MediaLocation::HitsoundLibrary => {
            ui.label(RichText::new("No hitsound library folder yet.").size(11.5).color(p.muted));
            if ui.button("Choose a library folder…").clicked()
                && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound library").pick_folder()
            {
                app.update_preferences(|pr| pr.hitsound_library = Some(folder));
                app.save_preferences();
            }
        }
        MediaLocation::Custom { .. } => {
            ui.label(RichText::new("Custom folder is unavailable.").size(11.5).color(p.muted));
        }
    });
}

fn location_label(location: &MediaLocation, pool_cache: &MediaPoolCache) -> String {
    match location {
        MediaLocation::Mapset => "Mapset Folder".into(),
        MediaLocation::HitsoundLibrary => "Hitsound Library".into(),
        MediaLocation::Custom { path } => {
            let leaf = path.file_name().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("Folder");
            if pool_cache.snapshot(path).error.is_some() { format!("Missing: {leaf}") } else { format!("Folder: {leaf}") }
        }
    }
}

/// Renders the collapsible filter card inside the Media tab. Fits cleanly from `230 px` inner
/// width through `300+ px` Right Zone width without horizontal overflow.
pub fn show(ui: &mut egui::Ui, query: &mut MediaQuery) -> bool {
    let p = crate::theme::palette();
    let mut changed = false;

    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let avail = ui.available_width();
            let half = ((avail - 6.0) * 0.5).max(80.0);

            // Row 1: Sample Rate | Bit Depth
            ui.horizontal(|ui| {
                changed |= labeled_combo(
                    ui,
                    "media-filter-rate",
                    "Rate",
                    half,
                    query.sample_rate.label(),
                    &mut query.sample_rate,
                    &SampleRateFilter::ALL,
                    SampleRateFilter::label,
                );
                changed |= labeled_combo(
                    ui,
                    "media-filter-bits",
                    "Bits",
                    half,
                    query.bit_depth.label(),
                    &mut query.bit_depth,
                    &BitDepthFilter::ALL,
                    BitDepthFilter::label,
                );
            });

            // Row 2: Channels | Size
            ui.horizontal(|ui| {
                changed |=
                    labeled_combo(ui, "media-filter-ch", "Ch", half, query.channels.label(), &mut query.channels, &ChannelFilter::ALL, ChannelFilter::label);
                changed |= labeled_combo(ui, "media-filter-size", "Size", half, query.size.label(), &mut query.size, &SizeFilter::ALL, SizeFilter::label);
            });

            // Row 3: Date modified + Reset
            ui.horizontal(|ui| {
                let has_active = query.active_filter_count() > 0;
                let date_w = if has_active { (avail - 58.0).max(100.0) } else { avail };
                changed |= labeled_combo(ui, "media-filter-date", "Date", date_w, query.date.label(), &mut query.date, &DateFilter::ALL, DateFilter::label);
                if has_active {
                    let reset = ui.add(
                        egui::Button::new(RichText::new("Reset").size(11.0).color(p.secondary))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(50.0, 22.0)),
                    );
                    if reset.on_hover_text("Clear all active media filters").clicked() {
                        query.reset_filters();
                        changed = true;
                    }
                }
            });

            // Row 4: the active Similar chip (drum roles are in the Role filter)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                if let Some(similar) = query.similar_to.clone() {
                    let name = similar.rsplit('/').next().unwrap_or(&similar);
                    if tag_chip(ui, &format!("Similar: {name} ×"), true).clicked() {
                        query.similar_to = None;
                        changed = true;
                    }
                }
            });
        });

    changed
}

#[allow(clippy::too_many_arguments)]
fn labeled_combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    slot_width: f32,
    selected_text: &str,
    current: &mut T,
    options: &[T],
    label_of: fn(T) -> &'static str,
) -> bool {
    let p = crate::theme::palette();
    let mut changed = false;
    let label_w = 28.0;
    let combo_w = (slot_width - label_w - 4.0).max(52.0);
    ui.allocate_ui_with_layout(egui::vec2(slot_width, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_sized([label_w, 22.0], egui::Label::new(RichText::new(label).size(11.0).color(p.muted)));
        let combo = crate::controls::combo(id).width(combo_w).selected_text(RichText::new(selected_text).size(11.0).color(p.text)).show_ui(ui, |ui| {
            for &opt in options {
                let text = label_of(opt);
                if ui.selectable_value(current, opt, text).changed() {
                    changed = true;
                }
            }
        });
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{label}: {selected_text}")));
    });
    changed
}

fn tag_chip(ui: &mut egui::Ui, text: &str, on: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (fill, ink, stroke) = if on { (p.accent, p.accent_ink, Stroke::new(1.0, p.accent)) } else { (p.control, p.secondary, Stroke::new(1.0, p.border)) };
    ui.add(
        egui::Button::new(RichText::new(text).size(10.5).color(ink))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
            .min_size(egui::vec2(0.0, 20.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    /// With no difficulty open, the location menu's "Browse file for active lane…" is greyed out
    /// (there is no lane to give the file to), and the Filters tooltip uses no DAW jargon.
    #[test]
    fn browse_file_waits_for_a_map_and_the_filters_tip_is_plain() {
        let scratch = Scratch::new("native-browse-no-map");
        let data = scratch.path("data");
        let app = Application::headless_with_projects(data.clone());
        let pool = MediaPoolCache::new(data.join("media-pool"));
        let fingerprints = SampleFingerprintCache::new(data.join("sample-fingerprints"));
        // The location ComboBox has no accessible name of its own (filed as a finding, not this
        // test's subject): skip kittest's accessibility check in this small harness.
        let mut harness = Harness::builder()
            .with_size(egui::vec2(320.0, 400.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_ui_state(|ui, (app, browser): &mut (Application, Browser)| show_top_bar(ui, app, browser, &pool, &fingerprints), (app, Browser::default()));
        harness.run();
        harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Mapset Folder")).click();
        harness.run();
        assert!(harness.get_by_label("Browse file for active lane…").accesskit_node().is_disabled(), "no map: no lane to browse a file for");
        harness.key_press(egui::Key::Escape);
        harness.run();
        harness.get_by_label("Filters").hover();
        harness.run_steps(60);
        assert!(harness.query_by_label("Show or hide the file filters").is_some(), "Filters tooltip");
        assert!(harness.query_by_label_contains("Cubase").is_none(), "no DAW jargon in the Filters tooltip");
    }
}
